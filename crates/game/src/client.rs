//! A game client, as NosVibeBOT knows it: found, being injected, or connected.

use serde::{Deserialize, Serialize};

use crate::{GameState, packets::PacketRule};

/// Where a game client stands relative to this NosVibeBOT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum ClientStatus {
    /// Detected, no DLL session.
    Ready,
    /// The DLL is being loaded; waiting for it to connect back.
    Injecting,
    /// The injected DLL holds a live session with this NosVibeBOT.
    Connected,
}

/// Whether a game client is the official NosTale: its files have the hashes of Gameforge's
/// patchlist. NosVibeBOT reads only those by itself; another (a private server's client, say,
/// which may guard its memory) only once the player connects it at their own risk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Integrity {
    /// The files are those of the official patchlist.
    Official,
    /// The files differ from it: another client, or one not updated.
    Modified,
    /// Not known: the patchlist could not be had yet, or the files not read.
    #[default]
    Unchecked,
}

/// A running game client on the NosVibeBOT's machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    /// Stable for the lifetime of the game process; opaque to the UI.
    pub id: String,
    pub pid: u32,
    /// Caption of the game window.
    pub title: String,
    pub status: ClientStatus,
    /// Why the last injection attempt failed, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub error: Option<String>,
    /// The character and map; present while a character is in the game. It is known for
    /// clients that are not connected too, though only refreshed every few seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub game: Option<GameState>,
    /// Whether the bot of the client's character is running; see `StartBot`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot_running: bool,
    /// The packets this NosVibeBOT currently drops for the client; see `BlockPackets`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_packets: Vec<PacketRule>,
    /// Which version of the game the client runs, and the layout NosVibeBOT reads it with.
    #[serde(default)]
    pub layout: ClientLayout,
    /// Whether it is the official game client, which NosVibeBOT reads by itself.
    #[serde(default)]
    pub integrity: Integrity,
}

/// The layout a client is read with: the one there is for its version of the game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ClientLayout {
    /// File version of the client's executable, e.g. "0.9.3.3261"; absent if it cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub game_version: Option<String>,
    /// The version the layout in use was made for; absent if there is no layout at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub layout_version: Option<String>,
    /// The layout was made for exactly the client's version.
    #[serde(default)]
    pub exact: bool,
    /// Why the DLL refused the layout (the checks that failed), or that it keeps another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub problem: Option<String>,
}
