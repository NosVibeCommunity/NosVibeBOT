//! The player's configs and sets. The runtime holds them; the UI reads them here, says
//! what changed, and hears of changes through the `library` subscription.

use anyhow::Result;
use nosvibebot_configs::{config::Config, library::ConfigSet};
use nosvibebot_runtime::Runtime;
use serde::Serialize;
use serde_json::Value;

use super::{Answer, Shared, on_tokio, said};

#[derive(Serialize)]
pub struct Collection {
    /// Each config as its file holds it, with `updatedAt`: when that file was written.
    configs: Vec<Value>,
    sets: Vec<ConfigSet>,
}

/// The player's configs and sets.
#[tauri::command]
pub async fn library(runtime: Shared<'_>) -> Answer<Collection> {
    let configs = runtime.library().configs().iter().map(|config| owned(&runtime, config)).collect::<Result<_>>();
    said(configs).map(|configs| Collection { configs, sets: runtime.library().sets() })
}

/// A config as the UI keeps it: as its file holds it, with when that was written.
fn owned(runtime: &Runtime, config: &Config) -> Result<Value> {
    let mut value = serde_json::to_value(config)?;
    if let Value::Object(fields) = &mut value {
        fields.insert("updatedAt".into(), runtime.library().written(&config.id).into());
    }
    Ok(value)
}

/// Takes configs as they are now: they were made, or changed. Whatever plays them follows.
/// Answers with them as NosVibeBOT holds them, which is with everything they left unsaid
/// filled in. Fails if one could not be saved.
#[tauri::command]
pub fn put_configs(runtime: Shared<'_>, configs: Vec<Config>) -> Answer<Vec<Value>> {
    on_tokio(|| {
        said(runtime.put_configs(&configs))?;
        said(configs.iter().map(|config| owned(&runtime, config)).collect())
    })
}

/// Deletes configs: nothing plays them any more. Fails if a file could not be deleted.
#[tauri::command]
pub fn forget_configs(runtime: Shared<'_>, ids: Vec<String>) -> Answer<()> {
    on_tokio(|| said(runtime.forget_configs(&ids)))
}

/// Keeps a set: a new one, or one that changed.
#[tauri::command]
pub fn put_set(runtime: Shared<'_>, set: ConfigSet) -> Answer<()> {
    said(runtime.put_set(set))
}

#[tauri::command]
pub fn remove_set(runtime: Shared<'_>, id: String) -> Answer<()> {
    said(runtime.remove_set(&id))
}
