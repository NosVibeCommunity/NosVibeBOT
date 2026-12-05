//! The bots: one per game client, playing the config of the character logged in there.
//! Which configs that character plays, and what they say, is the library's
//! (nosvibebot_configs::library): the bots follow what it holds.
//!
//! * [`rules`] decides what may be attacked and when a rule applies.
//! * `runner` plays a config on a client.
//!
//! A macro (the `nosvibebot-macros` crate) may take the bot of its client over: the bot then does what the
//! macro says ([`Directive`]: what it helps with, such as using items, and fighting where the
//! character is until nothing is left), with the configs the macro chose, until the macro
//! lets go. A point of a route may run a macro.

#![forbid(unsafe_code)]

pub mod rules;
mod runner;
#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use anyhow::{Result, bail};
use nosvibebot_configs::{
    bot::{BotConfig, BotStatus},
    config::{Config, Loadout, PacketsConfig},
    macros::BotHelp,
};
use nosvibebot_gamefiles::GameFiles;
pub use runner::{MacroStarter, PacketBlocker};

/// What the bot asks of whoever runs it.
pub struct Hooks {
    /// Starts the macros of route points.
    pub macros: MacroStarter,
    /// Has the client drop packets the bot answers in the game's place.
    pub blocker: PacketBlocker,
}
use tokio::{sync::watch, task::JoinHandle};

use nosvibebot_configs::library::Library;
use nosvibebot_link::GameLink;

/// The bots of the clients on this machine, by client id.
pub struct Bots {
    library: Arc<Library>,
    bots: Mutex<HashMap<String, Bot>>,
    /// What the macros make of the bot of each client, by client id.
    holds: Mutex<HashMap<String, Holds>>,
}

/// What a macro that has the bot has it do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Directive {
    /// What the bot does for the macro all along; with `route`, what it does without one.
    pub help: BotHelp,
    /// Fighting where the character is, within this many cells (the combat radius without
    /// one), and picking up what is dropped, until nothing is left: over `help` meanwhile.
    pub fight: Option<Option<u8>>,
}

impl Directive {
    pub fn help(help: BotHelp) -> Self {
        Self { help, fight: None }
    }

    /// Whether the bot plays as it does without a macro.
    pub fn plays_route(&self) -> bool {
        self.help.route && self.fight.is_none()
    }
}

/// What macros make of the bot of one client.
#[derive(Debug, Default)]
pub(crate) struct Control {
    /// The runs of macros that have the bot, with their names; the bot is theirs while any.
    pub holders: Vec<(String, String)>,
    pub directive: Directive,
    /// What the bot plays while it is held, instead of the character's configs.
    pub config: Option<BotConfig>,
    /// Under `Fight`: nothing was left to fight or pick up for a moment.
    pub settled: bool,
}

pub(crate) type Holds = Arc<Mutex<Control>>;

struct Bot {
    character_id: u32,
    /// Which configs the character plays.
    loadout: Loadout,
    /// Those configs, as the library holds them.
    configs: Vec<Config>,
    /// What they add up to. The runner follows this.
    config: watch::Sender<BotConfig>,
    /// What they say about packets, if the loadout has a config that says anything.
    packets: Option<PacketsConfig>,
    status: Arc<Mutex<BotStatus>>,
    runner: Option<JoinHandle<()>>,
}

/// What a UI is told about a bot.
pub struct Described {
    pub loadout: Loadout,
    pub configs: Vec<Config>,
    pub status: BotStatus,
    /// What the loadout says about packets, if it says anything.
    pub packets: Option<PacketsConfig>,
}

impl Bot {
    /// The bot of a character, with what the library holds for it.
    fn load(character_id: u32, library: &Library) -> Self {
        let (config, _) = watch::channel(BotConfig::default());
        let loadout = library.loadout(character_id);
        let mut bot = Self { character_id, loadout, configs: Vec::new(), config, packets: None, status: Arc::default(), runner: None };
        bot.reload(library);
        bot
    }

    /// Takes the configs of the loadout from the library again and has the runner follow
    /// them. A config the library does not hold counts as not chosen.
    fn reload(&mut self, library: &Library) {
        self.configs = self.loadout.ids().filter_map(|id| library.config(id)).collect();
        let (bot, packets) = self.loadout.assemble(|id| self.configs.iter().find(|config| config.id == id));
        self.config.send_if_modified(|current| {
            let changed = *current != bot;
            *current = bot;
            changed
        });
        self.packets = self.uses_packets().then_some(packets);
    }

    fn uses_packets(&self) -> bool {
        self.loadout.packets.as_deref().is_some_and(|id| self.configs.iter().any(|config| config.id == id))
    }

    fn describe(&self) -> Described {
        let status = self.status.lock().unwrap().clone();
        Described { loadout: self.loadout.clone(), configs: self.configs.clone(), status, packets: self.packets.clone() }
    }

    fn running(&self) -> bool {
        self.status.lock().unwrap().running
    }

    /// Ends the runner, if there is one. Returns whether it was running.
    fn halt(&mut self) -> bool {
        if let Some(runner) = self.runner.take() {
            runner.abort();
        }
        std::mem::take(&mut *self.status.lock().unwrap()).running
    }
}

impl Bots {
    pub fn new(library: Arc<Library>) -> Self {
        Self { library, bots: Mutex::default(), holds: Mutex::default() }
    }

    /// What the bot of a client plays and what it is doing.
    pub fn describe(&self, client_id: &str, character_id: u32) -> Described {
        let mut bots = self.bots.lock().unwrap();
        let bot = bot_of(&mut bots, &self.library, client_id, character_id);
        bot.reload(&self.library);
        bot.describe()
    }

    /// What the loadout of the character last seen on a client says about packets right
    /// now, if it says anything.
    pub fn packets(&self, client_id: &str) -> Option<PacketsConfig> {
        self.character_packets(client_id).and_then(|(_, packets)| packets)
    }

    /// The character last seen on a client, with what its loadout says about packets
    /// right now: both of the same moment.
    pub fn character_packets(&self, client_id: &str) -> Option<(u32, Option<PacketsConfig>)> {
        self.bots.lock().unwrap().get(client_id).map(|bot| (bot.character_id, bot.packets.clone()))
    }

    /// Makes sure the bot of a client is the one of this character.
    pub fn ensure(&self, client_id: &str, character_id: u32) {
        bot_of(&mut self.bots.lock().unwrap(), &self.library, client_id, character_id);
    }

    /// Gives the character of a client a loadout, here and for a running bot. It names
    /// configs of the library by their ids. The character plays the loadout even if it
    /// could not be kept on disk, which is then said next to what the bot plays.
    pub fn equip(&self, client_id: &str, character_id: u32, loadout: Loadout) -> (Described, anyhow::Result<()>) {
        let mut bots = self.bots.lock().unwrap();
        let bot = bot_of(&mut bots, &self.library, client_id, character_id);
        let kept = self.library.equip(character_id, loadout.clone());
        bot.loadout = loadout;
        bot.reload(&self.library);
        (bot.describe(), kept)
    }

    /// Has the bots follow configs the library took as they are now. Returns the clients
    /// whose bots play one of them: what those say about packets ([`Bots::packets`]) may
    /// have changed.
    pub fn update(&self, configs: &[Config]) -> Vec<String> {
        self.reload_users(|id| configs.iter().any(|config| config.id == id))
    }

    /// Has the bots let go of configs the library no longer has. Returns what `update` returns.
    pub fn forget(&self, ids: &[String]) -> Vec<String> {
        self.reload_users(|id| ids.iter().any(|gone| gone == id))
    }

    fn reload_users(&self, changed: impl Fn(&str) -> bool) -> Vec<String> {
        let mut bots = self.bots.lock().unwrap();
        let users = bots.iter_mut().filter(|(_, bot)| bot.loadout.ids().any(&changed));
        users
            .map(|(client_id, bot)| {
                bot.reload(&self.library);
                client_id.clone()
            })
            .collect()
    }

    /// Starts the bot of a client. `report` is told whenever what it is doing changes:
    /// first that it starts, the last time when it stopped by itself.
    pub fn start(
        &self,
        client_id: &str,
        character_id: u32,
        link: Arc<dyn GameLink>,
        files: Option<Arc<GameFiles>>,
        hooks: Hooks,
        report: impl Fn(BotStatus) + Send + Sync + 'static,
    ) -> Result<()> {
        let holds = self.holds_of(client_id);
        let mut bots = self.bots.lock().unwrap();
        let bot = bot_of(&mut bots, &self.library, client_id, character_id);
        if bot.running() {
            bail!("the bot is already running");
        }

        // Told before the bot can tell anything itself: what it says first comes after.
        let starting = BotStatus { running: true, activity: "Starting".into(), error: None };
        *bot.status.lock().unwrap() = starting.clone();
        report(starting);

        let status = bot.status.clone();
        let update = move |new: BotStatus| {
            *status.lock().unwrap() = new.clone();
            report(new);
        };

        let config = bot.config.subscribe();
        bot.runner = Some(tokio::spawn(async move {
            let doing = |activity: &str| update(BotStatus { running: true, activity: activity.to_owned(), error: None });
            let outcome = runner::run(link, files, config, holds, hooks.macros, hooks.blocker, doing).await;
            update(BotStatus { running: false, activity: String::new(), error: outcome.err().map(|e| format!("{e:#}")) });
        }));
        Ok(())
    }

    /// Stops the bot of a client. Returns whether it was running.
    pub fn stop(&self, client_id: &str) -> bool {
        self.bots.lock().unwrap().get_mut(client_id).is_some_and(Bot::halt)
    }

    pub fn is_running(&self, client_id: &str) -> bool {
        self.bots.lock().unwrap().get(client_id).is_some_and(Bot::running)
    }

    /// What the bot of a client is doing.
    pub fn status(&self, client_id: &str) -> BotStatus {
        self.bots.lock().unwrap().get(client_id).map(|bot| bot.status.lock().unwrap().clone()).unwrap_or_default()
    }

    /// What the bot of a client plays, if it was looked at since the client connected: what
    /// a macro that has it chose, or the character's own.
    pub fn config(&self, client_id: &str) -> Option<BotConfig> {
        let held = self.holds_of(client_id).lock().unwrap().config.clone();
        held.or_else(|| self.bots.lock().unwrap().get(client_id).map(|bot| bot.config.borrow().clone()))
    }

    /// What the character of a client plays by itself, ignoring macros.
    pub fn own_config(&self, client_id: &str) -> Option<BotConfig> {
        self.bots.lock().unwrap().get(client_id).map(|bot| bot.config.borrow().clone())
    }

    /// A config of the player, as the library holds it.
    pub fn stored_config(&self, id: &str) -> Option<Config> {
        self.library.config(id)
    }

    /// The macros the character last seen on a client has at hand, in the loadout's order.
    pub fn macros(&self, client_id: &str) -> Vec<Config> {
        let bots = self.bots.lock().unwrap();
        let Some(bot) = bots.get(client_id) else { return Vec::new() };
        bot.loadout.macros.iter().filter_map(|id| bot.configs.iter().find(|config| config.id == *id).cloned()).collect()
    }

    fn holds_of(&self, client_id: &str) -> Holds {
        self.holds.lock().unwrap().entry(client_id.to_owned()).or_default().clone()
    }

    /// Has the bot of a client do what a macro says (now, or once it runs) until `release`
    /// with the same holder. It stands by until it is told otherwise.
    pub fn hold(&self, client_id: &str, holder: &str, name: &str) {
        let holds = self.holds_of(client_id);
        let mut control = holds.lock().unwrap();
        if !control.holders.iter().any(|(known, _)| known == holder) {
            control.holders.push((holder.to_owned(), name.to_owned()));
        }
    }

    pub fn release(&self, client_id: &str, holder: &str) {
        let holds = self.holds_of(client_id);
        let mut control = holds.lock().unwrap();
        control.holders.retain(|(known, _)| known != holder);
        if control.holders.is_empty() {
            *control = Control::default();
        }
    }

    /// What a held bot does from now on.
    pub fn direct(&self, client_id: &str, directive: Directive) {
        let holds = self.holds_of(client_id);
        let mut control = holds.lock().unwrap();
        control.directive = directive;
        control.settled = false;
    }

    /// What a held bot plays; `None` for the character's own configs.
    pub fn override_config(&self, client_id: &str, config: Option<BotConfig>) {
        self.holds_of(client_id).lock().unwrap().config = config;
    }

    /// Whether a bot told to fight has nothing left to fight or pick up.
    pub fn settled(&self, client_id: &str) -> bool {
        self.holds_of(client_id).lock().unwrap().settled
    }

    /// Forgets the bots of clients that are gone.
    pub fn retain(&self, alive: impl Fn(&str) -> bool) {
        self.holds.lock().unwrap().retain(|client_id, _| alive(client_id));
        self.bots.lock().unwrap().retain(|client_id, bot| {
            let keep = alive(client_id);
            if !keep {
                bot.halt();
            }
            keep
        });
    }
}

/// The bot of a client, for the character that is logged in there now, playing what the
/// library holds for that character.
fn bot_of<'a>(bots: &'a mut HashMap<String, Bot>, library: &Library, client_id: &str, character_id: u32) -> &'a mut Bot {
    if bots.get(client_id).is_none_or(|bot| bot.character_id != character_id) {
        // Another character logged in: its predecessor's bot must not play on.
        if let Some(mut previous) = bots.insert(client_id.to_owned(), Bot::load(character_id, library)) {
            previous.halt();
        }
    }
    let bot = bots.get_mut(client_id).expect("was just inserted");
    follow(bot, library);
    bot
}

/// Has a bot play the loadout the library holds for its character and the configs as they
/// are there.
fn follow(bot: &mut Bot, library: &Library) {
    bot.loadout = library.loadout(bot.character_id);
    bot.reload(library);
}
