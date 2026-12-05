//! The plugins compiled into NosVibeBOT: turning them on and off, and what their own UIs
//! ask of them. Which there are, and what each is doing, is told to whoever subscribed.

use serde_json::Value;

use super::{Answer, Shared, on_tokio, said};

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
    runtime: Shared<'_>,
    id: String,
    client_id: Option<String>,
    character_id: Option<u32>,
    method: String,
    params: Value,
) -> Answer<Value> {
    let about = match (&client_id, character_id) {
        (Some(client_id), Some(character_id)) => Some((client_id.as_str(), character_id)),
        (None, None) => None,
        _ => return Err("a call about a character names its game client and the character".into()),
    };
    said(runtime.call_plugin(&id, about, &method, params).await)
}
