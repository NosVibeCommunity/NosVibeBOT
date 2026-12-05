//! What the runtime answers and announces: the shapes of what a UI asks for with a command
//! (apps/nosvibebot/src-tauri/src/commands) and of what it is sent for a subscription.
//! The UI's TypeScript types are made from these (`pnpm gen:types`).

use nosvibebot_configs::{
    bot::BotStatus,
    config::Loadout,
    macros::{ArmedMacro, MacroLogLine, MacroRun},
};
use nosvibebot_game::{ClientInfo, Companion, Entity, EntityChanges, Skill, packets::Packet};
use nosvibebot_plugin_api::Manifest;
use serde::{Deserialize, Serialize};

use crate::config::UpdateChannel;

/// What can be subscribed to. A subscription is sent how things are when it starts, then
/// every change, until it is ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "topic", rename_all = "snake_case")]
pub enum Topic {
    /// The game clients on this machine: all of them, whenever anything about one changes.
    Clients,
    /// What stands on the map of a client: all of it, then what changes, a few times a
    /// second. The map is watched for as long as somebody is subscribed.
    #[serde(rename_all = "camelCase")]
    Entities { client_id: String },
    /// The packets of a client, in the order they pass. They are captured for as long as
    /// somebody is subscribed.
    #[serde(rename_all = "camelCase")]
    Packets { client_id: String },
    /// What the bot of a client is doing.
    #[serde(rename_all = "camelCase")]
    Bot { client_id: String },
    /// The macros of a client: those armed on it, their runs and their log.
    #[serde(rename_all = "camelCase")]
    Macros { client_id: String },
    /// The player's configs and sets: told whenever one was made, changed or deleted.
    Library,
    /// The plugins: all of them, whenever one is turned on or off, or fails.
    Plugins,
    /// The tools of the tool API: those the player allowed, and those that ask to be.
    /// A tool can only ask while somebody is subscribed: there is nobody to answer otherwise.
    Tools,
    /// The updates of NosVibeBOT: whether there is a newer version, and how far it got.
    Updates,
    /// What a plugin tells its UI: about a client, or (without one) about nothing in
    /// particular. The plugin knows whether somebody is subscribed.
    #[serde(rename_all = "camelCase")]
    Plugin {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        client_id: Option<String>,
    },
}

impl Topic {
    /// The client it is about, if it is about one.
    pub fn client(&self) -> Option<&str> {
        match self {
            Self::Clients | Self::Library | Self::Plugins | Self::Tools | Self::Updates => None,
            Self::Entities { client_id } | Self::Packets { client_id } | Self::Bot { client_id } | Self::Macros { client_id } => {
                Some(client_id)
            }
            Self::Plugin { client_id, .. } => client_id.as_deref(),
        }
    }
}

/// What a subscription is sent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Update {
    Clients {
        clients: Vec<ClientInfo>,
    },
    /// Everything that stands on the map.
    Entities {
        entities: Vec<Entity>,
    },
    /// What changed on the map since the last `Entities` or `EntityChanges`.
    EntityChanges {
        #[serde(flatten)]
        changes: EntityChanges,
    },
    /// `dropped` counts packets before these that were lost on the way.
    Packets {
        packets: Vec<Packet>,
        dropped: u32,
    },
    Bot {
        status: BotStatus,
    },
    /// Sent whenever a macro is armed or disarmed, or a run starts, moves on to another
    /// step or ends. `logs` is the log so far, and comes only with the first one.
    Macros {
        armed: Vec<ArmedMacro>,
        runs: Vec<MacroRun>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        logs: Vec<MacroLogLine>,
    },
    /// New lines in the log of the macros.
    MacroLog {
        lines: Vec<MacroLogLine>,
    },
    /// The library changed: what is shown of it is to be read again.
    Library,
    Plugins {
        plugins: Vec<PluginView>,
    },
    Tools {
        tools: Vec<ToolView>,
        requests: Vec<ToolRequest>,
    },
    Updates {
        updates: UpdatesView,
    },
    /// Something a plugin tells its UI; what it is, is between the two of them.
    Plugin {
        plugin: String,
        /// Which of the things the plugin told (about that client) it is, counted from the
        /// first: how a subscription sees that one did not reach it. Not told to the UI.
        #[serde(skip)]
        #[cfg_attr(feature = "ts", ts(skip))]
        seq: u64,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        event: serde_json::Value,
    },
    /// A plugin told its UI more than the subscription took: this many things were lost.
    /// With 0, the subscription fell behind and cannot say yet whether anything of the
    /// plugin's was among what it lost: a UI that can read again what it shows does so.
    Missed {
        count: u32,
    },
}

/// A plugin compiled into NosVibeBOT, and what it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PluginView {
    pub manifest: Manifest,
    /// Whether the player has it on.
    pub enabled: bool,
    /// Whether it runs: it is on and did not fail.
    pub running: bool,
    /// Why it stopped by itself, until it is turned on again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
}

/// A tool the player allowed to use the tool API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ToolView {
    pub id: String,
    /// What the tool calls itself.
    pub name: String,
    /// The program it was when the player allowed it, as Windows named it.
    pub path: String,
    /// What it may do, by the names of docs/TOOL_API.md.
    pub permissions: Vec<String>,
    /// Whether it is connected right now.
    pub connected: bool,
    /// The connection whose page it shows inside the window right now, if it shows one
    /// (docs/EMBEDDING.md): a new connection is a new page.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub page: Option<u64>,
}

/// A tool that asks the player to be allowed. What it says about itself is the tool's
/// word; `path` and `pid` are what Windows says about the process that asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ToolRequest {
    /// What `Runtime::answer_tool` takes.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub request: u64,
    pub id: String,
    pub name: String,
    pub version: String,
    /// The program that asks. For a script, that is its interpreter.
    pub path: String,
    pub pid: u32,
    /// What it wants to do, by the names of docs/TOOL_API.md.
    pub permissions: Vec<String>,
    /// Why it asks again, if a tool of this id was allowed before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub again: Option<String>,
}

/// How a game client answers a ping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ClientPing {
    /// Round trip between the app and the DLL over the local pipe.
    pub pipe_micros: u64,
    /// How long the DLL has been running inside the game process.
    pub uptime_ms: u64,
}

/// The skills of a character, with those of the pets and the partner that follow it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SkillsView {
    pub skills: Vec<Skill>,
    pub companions: Vec<Companion>,
}

/// The bot of a client's character: the configs it plays and what it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BotView {
    pub loadout: Loadout,
    pub status: BotStatus,
}

/// The macros of a client: those armed on it, the runs (running ones and the last ones
/// that ended) and the latest lines of their log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MacrosView {
    pub armed: Vec<ArmedMacro>,
    pub runs: Vec<MacroRun>,
    pub logs: Vec<MacroLogLine>,
}

/// The executable a layout is checked against: the one a running client was started from,
/// or a file on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayoutTarget {
    #[serde(rename_all = "camelCase")]
    Client {
        client_id: String,
    },
    File {
        path: String,
    },
}

/// One check of a layout against an executable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LayoutCheck {
    /// "global", "function", "class", "field", "constant" or "layout".
    pub kind: String,
    /// The entry, as the layout names it.
    pub name: String,
    pub ok: bool,
    /// Where it was found, or what is wrong with it.
    pub detail: String,
}

/// A layout checked against an executable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LayoutReport {
    /// The file that was checked, and its version.
    pub executable: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub game_version: Option<String>,
    /// Every check passed.
    pub ok: bool,
    pub checks: Vec<LayoutCheck>,
}

/// What looking a pattern or a class up in an executable gave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct LayoutProbed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub game_version: Option<String>,
    /// As apps/dll/src/peek/peek.hpp gives it.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub result: serde_json::Value,
}

/// NosVibeBOT's Discord server: where to join it, and how many are there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DiscordView {
    pub url: String,
    /// How many members it has; absent if Discord could not be asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub members: Option<u32>,
    /// How many of them are online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub online: Option<u32>,
}

/// The settings of NosVibeBOT.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    /// The folder of the game's data files the player set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub game_data: Option<String>,
    /// The folder of a game client running now, which is used while none is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub detected_game_data: Option<String>,
    /// Why the folder that was set cannot be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
    /// Whether closing the window hides it in the notification area instead of quitting.
    #[serde(default)]
    pub minimize_to_tray: bool,
    /// Whether the game and NosVibeBOT show made-up names for all characters.
    #[serde(default)]
    pub anonymous_names: bool,
    /// The names the player chose for characters, by character id.
    #[serde(default)]
    pub chosen_names: std::collections::BTreeMap<u32, String>,
    /// Which releases NosVibeBOT updates itself to; absent until the player has chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub update_channel: Option<UpdateChannel>,
}

/// What NosVibeBOT knows of its updates (`Topic::Updates`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UpdatesView {
    /// The version that runs.
    pub version: String,
    /// The channel updates come from; absent until the player has chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub channel: Option<UpdateChannel>,
    /// Whether this NosVibeBOT was installed by its setup, and so can update itself. A build
    /// of the repository (`cargo run`, `pnpm build`) cannot.
    pub installed: bool,
    pub state: UpdateState,
    /// The version that ran before this one, if NosVibeBOT was updated since it last ran:
    /// the DLL in game clients injected before is still the older one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub updated_from: Option<String>,
}

/// Where the updater is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum UpdateState {
    /// Nothing to do: no newer version, or not asked yet.
    Idle,
    /// Asking the releases of the channel for a newer version.
    Checking,
    /// Downloading `version`, `percent` of it so far.
    Downloading { version: String, percent: u8 },
    /// `version` is downloaded and is installed by a restart: the next start of NosVibeBOT,
    /// or `apply_update` now. A `downgrade` (an older version, after a change of channel) is
    /// only installed by `apply_update`.
    Ready { version: String, downgrade: bool },
    /// The last check or download failed, and why. The next check tries again.
    Failed { reason: String },
}
