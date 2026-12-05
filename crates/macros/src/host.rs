//! What the macro engine needs from the rest of the app, as traits, so that it can be tested
//! against a game of its own making.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use nosvibebot_bot::Directive;
use nosvibebot_configs::{
    bot::{BotConfig, BotStatus},
    config::Config,
    macros::{ArmedMacro, MacroLogLine, MacroRun},
};
use nosvibebot_game::{ClientInfo, packets::PacketRule};
use nosvibebot_gamefiles::MapGrid;
use nosvibebot_link::GameLink;

/// Everything about the macros of one client, for whoever asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacrosView {
    /// The macros whose trigger is armed.
    pub armed: Vec<ArmedMacro>,
    /// The runs: the running ones, and the last ones that ended.
    pub runs: Vec<MacroRun>,
    /// The latest lines of their log.
    pub logs: Vec<MacroLogLine>,
}

/// Something the macros of a client have to tell, as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroEvent {
    /// A macro was armed or disarmed, or a run started, moved on to another step or ended.
    Changed { client_id: String, armed: Vec<ArmedMacro>, runs: Vec<MacroRun> },
    /// New lines in the log.
    Log { client_id: String, lines: Vec<MacroLogLine> },
}

/// The app around the macros: the clients, their bots and whoever is told about them.
pub trait Host: Send + Sync + 'static {
    /// The DLL of a client, while it is connected.
    fn link(&self, client_id: &str) -> Option<Arc<dyn GameLink>>;
    /// The connected clients, for the macros that control other characters.
    fn clients(&self) -> Vec<ClientInfo>;
    /// The macro configs the character of a client has at hand.
    fn macros_of(&self, client_id: &str) -> Vec<Config>;
    /// What the bot of a client plays now (what a macro that has it chose, or the
    /// character's own): its combat and skills are what `kill` fights with.
    fn bot_config(&self, client_id: &str) -> BotConfig;
    /// What the character of a client plays by itself.
    fn own_bot_config(&self, client_id: &str) -> BotConfig;
    /// A config of the player, as the library holds it.
    fn stored_config(&self, id: &str) -> Option<Config>;
    fn bot_status(&self, client_id: &str) -> BotStatus;
    fn start_bot(&self, client_id: &str) -> anyhow::Result<()>;
    fn stop_bot(&self, client_id: &str) -> BoxFuture<'static, anyhow::Result<bool>>;
    /// Has the bot of a client wait until `release_bot` with the same `holder`.
    fn hold_bot(&self, client_id: &str, holder: &str, name: &str);
    fn release_bot(&self, client_id: &str, holder: &str);
    /// What a held bot does.
    fn direct_bot(&self, client_id: &str, directive: Directive);
    /// What a held bot plays; `None` for the character's own configs.
    fn override_bot(&self, client_id: &str, config: Option<BotConfig>);
    /// Whether a bot told to fight has nothing left to fight or pick up.
    fn bot_settled(&self, client_id: &str) -> bool;
    /// The cell grid of a map, from the game files of the client's installation.
    fn grid(&self, client_id: &str, map_id: u32) -> BoxFuture<'static, Option<Arc<MapGrid>>>;
    /// Has the DLL of a client capture its packets for the macros, or stop.
    fn capture_packets(&self, client_id: &str, wanted: bool);
    /// Has the DLL of a client drop the packets these rules name, for the macros, on top of
    /// what the player drops; an empty list drops nothing more.
    fn block_packets(&self, client_id: &str, rules: Vec<PacketRule>) -> BoxFuture<'static, anyhow::Result<()>>;
    /// What pressing the only button of an NPC dialog of the game sends (such as
    /// `n_run 6 0`), from the game files of the client's installation; `None` when the
    /// dialog has a choice to make, or the game files cannot tell.
    fn dialog_answer(&self, client_id: &str, dialog: u32) -> BoxFuture<'static, Option<String>>;
    /// Takes what the macros have to tell, for whoever shows it.
    fn report(&self, event: MacroEvent);
}
