use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub fn data_dir() -> Result<PathBuf> {
    // NOSVIBEBOT_DATA_DIR lets several instances (or tests) keep data of their own.
    let dir = match std::env::var_os("NOSVIBEBOT_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::data_dir().context("no user data directory")?.join("NosVibeBOT"),
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// What the player set for this NosVibeBOT, kept in `settings.json` in the data directory.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// The `NostaleData` folder icons, maps and the catalog are read from while no game
    /// client runs (or one runs from elsewhere).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_data: Option<PathBuf>,
    /// What the player chose about each plugin, by its id. One that is not here is as
    /// its manifest says (`default_enabled`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, PluginSettings>,
    /// Whether closing the window hides it in the notification area, where the bots play
    /// on; otherwise it quits NosVibeBOT.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub minimize_to_tray: bool,
    /// The names the characters are shown under in place of their real ones.
    #[serde(skip_serializing_if = "NameSettings::is_default")]
    pub names: NameSettings,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NameSettings {
    /// Whether the game and NosVibeBOT show other names for all characters.
    pub enabled: bool,
    /// What the names are made up from; another seed, other names.
    pub seed: u32,
    /// The names the player chose for characters (their own, as a rule), by character id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub chosen: BTreeMap<u32, String>,
}

impl NameSettings {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PluginSettings {
    pub enabled: bool,
}

impl Settings {
    /// The settings kept in a data directory; the defaults if none were kept there.
    pub fn load(data: &Path) -> Self {
        fs::read(data.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, data: &Path) -> Result<()> {
        fs::write(data.join("settings.json"), serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

/// Whether a folder holds the game's data files NosVibeBOT reads; why not if it does not.
pub fn check_game_data(folder: &std::path::Path) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(format!("{} is not a folder on this PC", folder.display()));
    }
    for file in ["NSipData.NOS", "NSgtdData.NOS", "NStcData.NOS"] {
        if !folder.join(file).is_file() {
            return Err(format!("{} has no {file}: choose the NostaleData folder of the game", folder.display()));
        }
    }
    Ok(())
}
