//! The runtime as the macros see it: their [`Host`].

use std::sync::Arc;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use nosvibebot_bot::Directive;
use nosvibebot_configs::{
    bot::{BotConfig, BotStatus},
    config::Config,
    macros::MacroMember,
};
use nosvibebot_game::{ClientInfo, packets::PacketRule};
use nosvibebot_gamefiles::MapGrid;
use nosvibebot_link::{GameLink, Owner};
use nosvibebot_macros::{Host, MacroEvent};
use tokio::time::{MissedTickBehavior, interval};

use super::{MACRO_REPORT_INTERVAL, Runtime};
use crate::views::{MacrosView, Update};

/// The macros, as the sessions know them.
const MACROS: Owner = Owner::new("macros");

impl Runtime {
    /// The runtime, as the macros see it.
    pub(super) fn host(self: &Arc<Self>) -> Arc<dyn Host> {
        Arc::new(RuntimeHost(self.clone()))
    }

    /// Announces what the macros do, a few times a second at most.
    pub(crate) async fn report_macros(self: Arc<Self>) {
        let host = RuntimeHost(self.clone());
        let mut tick = interval(MACRO_REPORT_INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            self.macros.flush(&host);
        }
    }

    /// The macros of a client: what is armed, what runs, what ran lately and their log.
    pub fn macros(&self, client_id: &str) -> MacrosView {
        let view = self.macros.describe(client_id);
        MacrosView { armed: view.armed, runs: view.runs, logs: view.logs }
    }

    /// Starts a macro of the library on a client. Each character of the macro is played by
    /// the client `members` gives it (a macro of one character without members: by
    /// `client_id`); the run belongs to `client_id`. Answers with the id of the run.
    pub fn run_macro(self: &Arc<Self>, client_id: &str, macro_id: &str, members: Vec<MacroMember>) -> Result<String> {
        let config = self.library.config(macro_id).context("the macro is no longer among the player's configs")?;
        let (run_id, _) = self.macros.start(&self.host(), client_id, config, members, "by hand")?;
        Ok(run_id)
    }

    /// Stops one run of a macro on a client, or every run on it. Answers how many it stopped.
    pub fn stop_macro(&self, client_id: &str, run_id: Option<&str>) -> usize {
        self.macros.stop(client_id, run_id)
    }

    /// Arms the trigger of a macro of the library on a client. Nothing is armed whenever
    /// NosVibeBOT starts: nothing runs by itself until a player says so. An armed macro
    /// follows the new versions of its config.
    pub fn arm_macro(self: &Arc<Self>, client_id: &str, macro_id: &str, members: Vec<MacroMember>) -> Result<()> {
        let config = self.library.config(macro_id).context("the macro is no longer among the player's configs")?;
        self.macros.arm(&self.host(), client_id, macro_id, Some(config), members)
    }

    /// Disarms the trigger of a macro on a client.
    pub fn disarm_macro(self: &Arc<Self>, client_id: &str, macro_id: &str) -> Result<()> {
        self.macros.arm(&self.host(), client_id, macro_id, None, Vec::new())
    }
}

/// What the macros need of the runtime.
struct RuntimeHost(Arc<Runtime>);

impl Host for RuntimeHost {
    fn link(&self, client_id: &str) -> Option<Arc<dyn GameLink>> {
        self.0.session(client_id).ok().map(|session| session as Arc<dyn GameLink>)
    }

    fn clients(&self) -> Vec<ClientInfo> {
        self.0.clients()
    }

    fn macros_of(&self, client_id: &str) -> Vec<Config> {
        self.0.look_at_bot(client_id);
        self.0.bots.macros(client_id)
    }

    fn bot_config(&self, client_id: &str) -> BotConfig {
        self.0.look_at_bot(client_id);
        self.0.bots.config(client_id).unwrap_or_default()
    }

    fn own_bot_config(&self, client_id: &str) -> BotConfig {
        self.0.look_at_bot(client_id);
        self.0.bots.own_config(client_id).unwrap_or_default()
    }

    fn stored_config(&self, id: &str) -> Option<Config> {
        self.0.bots.stored_config(id)
    }

    fn bot_status(&self, client_id: &str) -> BotStatus {
        self.0.bots.status(client_id)
    }

    fn direct_bot(&self, client_id: &str, directive: Directive) {
        self.0.bots.direct(client_id, directive);
    }

    fn override_bot(&self, client_id: &str, config: Option<BotConfig>) {
        self.0.bots.override_config(client_id, config);
    }

    fn bot_settled(&self, client_id: &str) -> bool {
        self.0.bots.settled(client_id)
    }

    fn start_bot(&self, client_id: &str) -> Result<()> {
        self.0.start_bot(client_id)
    }

    fn stop_bot(&self, client_id: &str) -> BoxFuture<'static, Result<bool>> {
        let (runtime, client_id) = (self.0.clone(), client_id.to_owned());
        Box::pin(async move { runtime.stop_bot(&client_id).await })
    }

    fn hold_bot(&self, client_id: &str, holder: &str, name: &str) {
        self.0.bots.hold(client_id, holder, name);
    }

    fn release_bot(&self, client_id: &str, holder: &str) {
        self.0.bots.release(client_id, holder);
    }

    fn grid(&self, client_id: &str, map_id: u32) -> BoxFuture<'static, Option<Arc<MapGrid>>> {
        let files = self.0.game_dir(client_id).ok().map(|data_dir| self.0.images.files(data_dir));
        Box::pin(async move {
            let files = files?;
            match tokio::task::spawn_blocking(move || files.grid(map_id)).await {
                Ok(Ok(grid)) => grid.map(Arc::new),
                _ => None,
            }
        })
    }

    fn capture_packets(&self, client_id: &str, wanted: bool) {
        let Ok(session) = self.0.session(client_id) else { return };
        tokio::spawn(async move {
            if let Err(e) = session.capture_packets(&MACROS, wanted).await {
                tracing::warn!("game client {}: cannot change the packet capture for macros: {e}", session.pid());
            }
        });
    }

    fn block_packets(&self, client_id: &str, rules: Vec<PacketRule>) -> BoxFuture<'static, Result<()>> {
        let session = self.0.session(client_id);
        Box::pin(async move { Ok(session?.block_packets(&MACROS, rules).await?) })
    }

    fn dialog_answer(&self, client_id: &str, dialog: u32) -> BoxFuture<'static, Option<String>> {
        let files = self.0.game_dir(client_id).ok().map(|data_dir| self.0.images.files(data_dir));
        Box::pin(async move {
            let files = files?;
            match tokio::task::spawn_blocking(move || files.dialogs()).await {
                Ok(Ok(dialogs)) => dialogs.answer(dialog).map(str::to_owned),
                Ok(Err(e)) => {
                    tracing::warn!("cannot read the NPC dialogs of the game files: {e}");
                    None
                }
                Err(_) => None,
            }
        })
    }

    fn report(&self, event: MacroEvent) {
        match event {
            MacroEvent::Changed { client_id, armed, runs } => {
                self.0.announce(Some(&client_id), Update::Macros { armed, runs, logs: Vec::new() });
            }
            MacroEvent::Log { client_id, lines } => self.0.announce(Some(&client_id), Update::MacroLog { lines }),
        }
    }
}
