//! NosVibeBOT itself: which one this is, where it keeps things, and what the player set.

use std::{collections::BTreeMap, path::PathBuf};

use anyhow::Context;
use nosvibebot_runtime::{
    config::{self, UpdateChannel},
    views::{DiscordView, SettingsView, UpdatesView},
};
use serde::Serialize;

use super::{Answer, Shared, on_tokio, said};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    version: &'static str,
    /// Where NosVibeBOT keeps everything it knows.
    data_folder: PathBuf,
}

#[tauri::command]
pub async fn about() -> Answer<About> {
    Ok(About { version: nosvibebot_runtime::VERSION, data_folder: said(config::data_dir())? })
}

/// Shows a folder of NosVibeBOT in the file explorer: `data` (everything) or `layouts`.
#[tauri::command]
pub async fn open_folder(runtime: Shared<'_>, folder: String) -> Answer<()> {
    let path = match folder.as_str() {
        "data" => said(config::data_dir())?,
        "layouts" => runtime.layouts.folder().to_owned(),
        other => return Err(format!("NosVibeBOT has no folder called '{other}'")),
    };
    said(std::process::Command::new("explorer.exe").arg(&path).spawn().map(drop).with_context(|| format!("cannot open {}", path.display())))
}

/// NosVibeBOT's Discord server, with how many are there.
#[tauri::command]
pub async fn discord(runtime: Shared<'_>) -> Answer<DiscordView> {
    Ok(runtime.discord().await)
}

/// Opens the invite to NosVibeBOT's Discord server in the browser. Only that address: the
/// page cannot have anything else opened.
#[tauri::command]
pub async fn open_discord(runtime: Shared<'_>) -> Answer<()> {
    let url = runtime.discord().await.url;
    said(std::process::Command::new("explorer.exe").arg(&url).spawn().map(drop).with_context(|| format!("cannot open {url}")))
}

#[tauri::command]
pub async fn settings(runtime: Shared<'_>) -> Answer<SettingsView> {
    Ok(runtime.settings())
}

/// Sets the folder of the game's data files, or forgets it without `path`. Answers with
/// the settings as they are then: they say why a folder cannot be used.
#[tauri::command]
pub fn set_game_data(runtime: Shared<'_>, path: Option<String>) -> Answer<SettingsView> {
    Ok(runtime.set_game_data(path))
}

/// Whether closing the window hides it in the notification area instead of quitting.
#[tauri::command]
pub fn set_minimize_to_tray(runtime: Shared<'_>, on: bool) -> Answer<SettingsView> {
    runtime.set_minimize_to_tray(on)
}

/// Whether the game and NosVibeBOT show made-up names for all characters.
#[tauri::command]
pub fn set_anonymous_names(runtime: Shared<'_>, on: bool) -> Answer<SettingsView> {
    runtime.set_anonymous_names(on)
}

/// Makes up other names for everyone whose name was not chosen.
#[tauri::command]
pub fn shuffle_names(runtime: Shared<'_>) -> Answer<SettingsView> {
    runtime.shuffle_names()
}

/// The names the player chose for characters, by character id.
#[tauri::command]
pub fn choose_names(runtime: Shared<'_>, chosen: BTreeMap<u32, String>) -> Answer<SettingsView> {
    runtime.choose_names(chosen)
}

/// Sets the channel NosVibeBOT updates from, and looks there for a newer version at once
/// (the `updates` topic tells how that goes).
#[tauri::command]
pub fn set_update_channel(runtime: Shared<'_>, channel: UpdateChannel) -> Answer<SettingsView> {
    on_tokio(|| runtime.set_update_channel(channel))
}

/// Looks for a newer version of NosVibeBOT now, and downloads it. Answers at once, with how
/// things stand: the `updates` topic tells the rest.
#[tauri::command]
pub async fn check_for_updates(runtime: Shared<'_>) -> Answer<UpdatesView> {
    let checked = runtime.inner().clone();
    tokio::spawn(async move { checked.check_for_updates().await });
    Ok(runtime.updates())
}

/// Installs the update that is downloaded: NosVibeBOT exits, and Velopack starts it again
/// in the new version.
#[tauri::command]
pub fn apply_update(runtime: Shared<'_>, app: tauri::AppHandle) -> Answer<()> {
    on_tokio(|| runtime.apply_update())?;
    app.exit(0);
    Ok(())
}
