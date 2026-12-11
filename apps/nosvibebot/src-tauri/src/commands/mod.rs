//! What the UI asks of the app: one command per request, each answered with a result or
//! with why it failed. What changes by itself reaches the UI through [`subscriptions`].
//!
//! The commands that change something are not `async`, unlike the ones that only read or
//! that wait for the game: such commands run one after the other on the main thread, so
//! everything happens in the order the UI asked for it. (An older save of a config must
//! not overtake a newer one.) None of them takes long: what does, the runtime does in
//! tasks of its own, which it starts on the tokio runtime [`on_tokio`] runs the command on.
//!
//! The ones that change something and wait for the game doing it (`equip`,
//! `change_session_packets`, `stop_bot`) cannot be among them. Their order is the UI's to keep: it
//! asks the next thing of a client when the one before was answered
//! (features/party/notices.ts).

mod app;
mod character;
mod clients;
mod layouts;
mod library;
mod macros;
mod plugins;
pub mod subscriptions;
mod tools;

use std::sync::Arc;

use nosvibebot_runtime::Runtime;
use tauri::{State, ipc::Invoke};

type Shared<'a> = State<'a, Arc<Runtime>>;

/// What a command answers with: the UI shows the text of a failure as it is.
type Answer<T> = Result<T, String>;

fn said<T>(result: anyhow::Result<T>) -> Answer<T> {
    result.map_err(|e| format!("{e:#}"))
}

/// Runs what a command that is not `async` does on the tokio runtime, where the runtime
/// can start its tasks.
pub fn on_tokio<T>(work: impl FnOnce() -> T) -> T {
    let handle = tauri::async_runtime::handle();
    let _entered = handle.inner().enter();
    work()
}

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        clients::inject,
        character::inventory,
        character::skills,
        character::session_packets,
        character::change_session_packets,
        character::send_packet,
        character::search_catalog,
        character::route_ways,
        character::bot,
        character::loadout,
        character::equip,
        character::start_bot,
        character::stop_bot,
        macros::run_macro,
        macros::stop_macro,
        macros::arm_macro,
        macros::disarm_macro,
        library::library,
        library::put_configs,
        library::forget_configs,
        library::put_set,
        library::remove_set,
        layouts::layouts,
        layouts::layout,
        layouts::save_layout,
        layouts::remove_layout,
        layouts::check_layout,
        layouts::probe_layout,
        layouts::layout_template,
        app::about,
        app::open_folder,
        app::settings,
        app::set_game_data,
        app::discord,
        app::open_discord,
        app::set_minimize_to_tray,
        app::set_anonymous_names,
        app::shuffle_names,
        app::choose_names,
        app::set_update_channel,
        app::check_for_updates,
        app::apply_update,
        plugins::set_plugin_enabled,
        plugins::plugin_call,
        plugins::open_mobbing_window,
        plugins::pin_mobbing_window,
        tools::answer_tool,
        tools::forget_tool,
        tools::tool_page,
        tools::open_tool_window,
        subscriptions::subscribe,
        subscriptions::unsubscribe
    ]
}

#[cfg(test)]
mod tests {
    /// The names inside `generate_handler![...]` above, without their modules.
    fn handled() -> Vec<String> {
        let source = include_str!("mod.rs");
        let list = source.split("tauri::generate_handler![").nth(1).and_then(|rest| rest.split(']').next()).unwrap();
        list.split(',').map(|path| path.trim().rsplit("::").next().unwrap().to_owned()).collect()
    }

    /// A command missing from build.rs has no permission, and one missing from the
    /// capability is refused: either way the UI's call fails without a word.
    #[test]
    fn every_command_is_allowed_to_the_window() {
        let handled = handled();
        let listed =
            include_str!("../../build.rs").split("const COMMANDS: &[&str] = &[").nth(1).and_then(|rest| rest.split(']').next()).unwrap();
        let built: Vec<String> =
            listed.split(',').map(|name| name.trim().trim_matches('"').to_owned()).filter(|name| !name.is_empty()).collect();
        assert_eq!(built, handled, "build.rs lists the commands of commands/mod.rs, in the same order");
        let capabilities = [include_str!("../../capabilities/default.json"), include_str!("../../capabilities/mobbing-stats.json")];
        let capabilities: Vec<serde_json::Value> = capabilities.into_iter().map(|text| serde_json::from_str(text).unwrap()).collect();
        let allowed: Vec<&str> =
            capabilities.iter().flat_map(|capability| capability["permissions"].as_array().unwrap()).filter_map(|p| p.as_str()).collect();
        for command in &handled {
            let permission = format!("allow-{}", command.replace('_', "-"));
            assert!(allowed.contains(&permission.as_str()), "no capability allows `{command}`");
        }
    }

    /// What keeps the page of a tool from the app (docs/EMBEDDING.md, "Why a frame cannot
    /// reach NosVibeBOT"). On Windows the webview runs Tauri's scripts in every frame, the
    /// key of its IPC included: only the origin of the frame keeps it out. So the app's
    /// commands answer the window `main` and its own pages, and no other address; and
    /// a frame is only ever of http://127.0.0.1, never of a `*.localhost` name, which
    /// is where the window's own pages come from.
    #[test]
    fn a_frame_cannot_be_one_of_the_windows_own_pages() {
        let capabilities = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities")).unwrap();
        for file in capabilities {
            let path = file.unwrap().path();
            let capability: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert!(capability.get("remote").is_none(), "{} lets addresses other than the app's own call commands", path.display());
            let windows = if capability["identifier"] == "mobbing-stats" {
                serde_json::json!([super::plugins::MOBBING_STATS, super::plugins::MOBBING_CONTRIBUTION])
            } else {
                serde_json::json!(["main"])
            };
            assert_eq!(capability["windows"], windows, "{}", path.display());
            assert!(capability.get("webviews").is_none(), "{}", path.display());
        }
        let config: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let csp = config["app"]["security"]["csp"].as_str().unwrap();
        let directive = |name: &str| csp.split(';').map(str::trim).find(|d| d.split_whitespace().next() == Some(name)).map(str::to_owned);
        assert_eq!(directive("frame-src").as_deref(), Some("frame-src http://127.0.0.1:*"));
        assert_eq!(directive("frame-ancestors").as_deref(), Some("frame-ancestors 'none'"));
        assert!(directive("child-src").is_none() && !directive("default-src").unwrap().contains("127.0.0.1"));
        assert!(config["app"]["security"].get("dangerousDisableAssetCspModification").is_none());
        assert!(config["app"]["security"].get("pattern").is_none());
    }
}
