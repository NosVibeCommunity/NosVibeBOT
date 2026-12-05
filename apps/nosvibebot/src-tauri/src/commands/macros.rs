//! The macros of a game client. They are named by their id in the library: the UI saves
//! what it edited before it asks for one to be run or armed.

use nosvibebot_configs::macros::MacroMember;

use super::{Answer, Shared, on_tokio, said};

/// Starts a macro on a client; `members` says which client plays each of its characters.
/// Answers with the id of the run.
#[tauri::command]
pub fn run_macro(runtime: Shared<'_>, client_id: String, macro_id: String, members: Vec<MacroMember>) -> Answer<String> {
    on_tokio(|| said(runtime.run_macro(&client_id, &macro_id, members)))
}

/// Stops one run of a macro on a client, or every run on it without `run_id`.
#[tauri::command]
pub fn stop_macro(runtime: Shared<'_>, client_id: String, run_id: Option<String>) -> Answer<usize> {
    on_tokio(|| Ok(runtime.stop_macro(&client_id, run_id.as_deref())))
}

/// Arms the trigger of a macro on a client.
#[tauri::command]
pub fn arm_macro(runtime: Shared<'_>, client_id: String, macro_id: String, members: Vec<MacroMember>) -> Answer<()> {
    on_tokio(|| said(runtime.arm_macro(&client_id, &macro_id, members)))
}

#[tauri::command]
pub fn disarm_macro(runtime: Shared<'_>, client_id: String, macro_id: String) -> Answer<()> {
    on_tokio(|| said(runtime.disarm_macro(&client_id, &macro_id)))
}
