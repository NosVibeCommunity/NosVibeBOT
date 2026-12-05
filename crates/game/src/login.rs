//! What a game client shows outside the world — the server and character selection — and
//! the character's friends.
//!
//! The UI's TypeScript types are made from these (`pnpm gen:types`).
//! apps/dll/DATA.md documents every field and where the game keeps it.

use serde::{Deserialize, Serialize};

use crate::PlayerClass;

/// Which screen a client shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    /// None of the others: the intro, a connection being made, or a fade between two screens.
    Loading,
    ServerSelection,
    CharacterSelection,
    InGame,
    /// A screen this version does not know yet.
    #[serde(other)]
    Unknown,
}

/// A server of the server selection, with its channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: u16,
    pub name: String,
    /// In the order the login server listed them.
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: u16,
    /// How full it is, as the login server reports it; 0 is empty.
    pub load: i16,
    /// The game's grouping of `load` for its colours: 0 below 4, 1 below 12, 2 below 19,
    /// 3 (full) from 19 on.
    pub load_level: u8,
}

/// A created character of the account, on the character selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CharacterSlot {
    /// 0..3.
    pub slot: u8,
    pub name: String,
    pub class: PlayerClass,
    pub level: u8,
    pub hero_level: u8,
    /// The server wants a new name before the character can play; it cannot be selected.
    pub must_rename: bool,
}

/// A character on the friend list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    /// Character id.
    pub id: u32,
    pub name: String,
    pub online: bool,
    /// The kind of relation, as the server numbers it.
    pub relation: i32,
}
