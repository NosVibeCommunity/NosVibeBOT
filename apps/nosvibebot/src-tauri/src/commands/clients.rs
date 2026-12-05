//! The game clients on this machine. Which there are is told to whoever subscribed to them.

use super::{Answer, Shared, said};

/// Loads the DLL into a game client and waits for it to connect. If that fails after it
/// started, the client list says why (`ClientInfo::error`). A client that is not the official
/// one is injected only `at_own_risk`, which the player confirmed.
#[tauri::command]
pub async fn inject(runtime: Shared<'_>, client_id: String, at_own_risk: Option<bool>) -> Answer<()> {
    said(runtime.inject(&client_id, at_own_risk.unwrap_or(false)).await)
}
