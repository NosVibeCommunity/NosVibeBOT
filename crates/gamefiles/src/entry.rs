//! What is asked of the game's data files, and what is answered: an image by what it
//! shows, a kind of monster, item or skill by its number and name.

use serde::{Deserialize, Serialize};

/// An image from the game's data files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImageRef {
    /// An icon of the game's icon archive, such as a character portrait.
    Icon { id: u32 },
    /// The layout of a map, one pixel per cell: walkable cells are opaque, the rest transparent.
    Map { id: u32 },
}

/// What a `SearchCatalog` looks through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CatalogKind {
    Monster,
    Item,
    Skill,
}

/// A kind of monster or item the game knows, from its data files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub vnum: u32,
    /// In the language the client runs in.
    pub name: String,
    /// Its icon in the game's icon archive (a monster's face); 0 if it has none.
    pub icon: u16,
    /// Monsters only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub level: Option<u16>,
    /// Monsters only: the game marks it as a boss.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_boss: bool,
}
