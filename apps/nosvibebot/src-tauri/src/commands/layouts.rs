//! The layouts of the game client: their files, and the tools of the layout editor.

use std::path::PathBuf;

use nosvibebot_clients::layouts::LayoutFile;
use nosvibebot_runtime::views::{LayoutProbed, LayoutReport, LayoutTarget};
use serde::Serialize;
use serde_json::Value;

use super::{Answer, Shared, said};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutFiles {
    /// The folder the files are in, for the player to find them.
    folder: PathBuf,
    layouts: Vec<LayoutFile>,
}

/// The layout files in the folder NosVibeBOT reads them from, one per version of the game.
#[tauri::command]
pub async fn layouts(runtime: Shared<'_>) -> Answer<LayoutFiles> {
    Ok(LayoutFiles { folder: runtime.layouts.folder().to_owned(), layouts: said(runtime.layouts.files())? })
}

/// The layout for a version of the game, as its file holds it.
#[tauri::command]
pub async fn layout(runtime: Shared<'_>, version: String) -> Answer<Value> {
    said(runtime.layouts.file(&version))
}

/// Writes the layout for a version of the game. Game clients of that version that are
/// found from now on get it; NosVibeBOT notices by itself that the file changed.
#[tauri::command]
pub fn save_layout(runtime: Shared<'_>, version: String, data: Value) -> Answer<()> {
    said(runtime.layouts.save(&version, &data))
}

/// Deletes the layout for a version of the game. One NosVibeBOT was built with is put
/// back the next time NosVibeBOT starts.
#[tauri::command]
pub fn remove_layout(runtime: Shared<'_>, version: String) -> Answer<()> {
    said(runtime.layouts.remove(&version))
}

/// Checks a layout against an executable. Fails if nothing could be checked.
#[tauri::command]
pub async fn check_layout(runtime: Shared<'_>, target: LayoutTarget, layout: Value) -> Answer<LayoutReport> {
    said(runtime.check_layout(target, layout).await)
}

/// Looks a pattern or a class name up in an executable, to help write a layout.
#[tauri::command]
pub async fn probe_layout(runtime: Shared<'_>, target: LayoutTarget, probe: Value) -> Answer<LayoutProbed> {
    said(runtime.probe_layout(target, probe).await)
}

/// A layout with every entry this NosVibeBOT needs and no values.
#[tauri::command]
pub async fn layout_template() -> Answer<Value> {
    Ok(nosvibebot_clients::layout_template())
}
