//! The plugins compiled into NosVibeBOT: turning them on and off, and what their own UIs
//! ask of them. Which there are, and what each is doing, is told to whoever subscribed.

use anyhow::Context;
use serde_json::Value;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use super::{Answer, Shared, on_tokio, said};

pub(super) const MOBBING_STATS: &str = "mobbing-stats";
pub(super) const MOBBING_CONTRIBUTION: &str = "mobbing-contribution";

pub(super) fn is_mobbing_window(label: &str) -> bool {
    matches!(label, MOBBING_STATS | MOBBING_CONTRIBUTION)
}

/// Turns a plugin on or off, now and for the next time NosVibeBOT starts.
#[tauri::command]
pub fn set_plugin_enabled(runtime: Shared<'_>, id: String, enabled: bool) -> Answer<()> {
    on_tokio(|| said(runtime.set_plugin_enabled(&id, enabled)))
}

/// Asks a plugin something for its UI: about a character in the game on a client, or
/// about nothing in particular. Fails if another character plays on that client by now.
/// What it takes and answers is between the plugin and its UI.
#[tauri::command]
pub async fn plugin_call(
    window: WebviewWindow,
    runtime: Shared<'_>,
    id: String,
    client_id: Option<String>,
    character_id: Option<u32>,
    method: String,
    params: Value,
) -> Answer<Value> {
    if is_mobbing_window(window.label()) && id != "mobbing" {
        return Err("This window can only access Mobbing.".into());
    }
    let about = match (&client_id, character_id) {
        (Some(client_id), Some(character_id)) => Some((client_id.as_str(), character_id)),
        (None, None) => None,
        _ => return Err("a call about a character names its game client and the character".into()),
    };
    said(runtime.call_plugin(&id, about, &method, params).await)
}

#[tauri::command]
pub async fn open_mobbing_window(app: AppHandle, client_id: String, title: String, contribution: bool) -> Answer<()> {
    let label = if contribution { MOBBING_CONTRIBUTION } else { MOBBING_STATS };
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.unminimize();
        return said(window.set_focus().context("cannot show the Mobbing window"));
    }
    if client_id.len() > 64 || !client_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
        return Err("Invalid game client identifier.".into());
    }
    let url = WebviewUrl::App(format!("index.html?mobbingClient={client_id}&contribution={contribution}").into());
    let (width, height) = if contribution { (820.0, 550.0) } else { (1080.0, 650.0) };
    said(
        WebviewWindowBuilder::new(&app, label, url)
            .title(title)
            .inner_size(width, height)
            .min_inner_size(520.0, 380.0)
            .build()
            .context("cannot open the Mobbing window"),
    )?;
    Ok(())
}

#[tauri::command]
pub fn pin_mobbing_window(window: WebviewWindow, pinned: bool) -> Answer<()> {
    if !is_mobbing_window(window.label()) {
        return Err("This command is only for Mobbing windows.".into());
    }
    said(window.set_always_on_top(pinned).context("cannot change the Mobbing window pin"))
}
