//! NosVibeBOT — the app: a window that shows the UI (apps/nosvibebot/src) around the runtime
//! (crates/runtime). The two talk without a network: what the UI asks arrives as
//! [`commands`], what changes goes back through the channels of its subscriptions, and
//! the images of the game are served to it by [`images`].

// A release build is a window and nothing else; a debug build keeps its console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod images;
mod tray;
mod win32;

use std::sync::Arc;

use anyhow::{Context, Result};
use commands::subscriptions::Subscriptions;
use nosvibebot_clients::payload;
use nosvibebot_runtime::Runtime;
use tauri::{Manager, WindowEvent, webview::PageLoadEvent};

/// The window of NosVibeBOT, by its label in tauri.conf.json.
const WINDOW: &str = "main";

fn main() -> Result<()> {
    // Velopack first: its setup and updater start NosVibeBOT to tell it that it was
    // installed, updated or is being removed, and this answers them and exits, without
    // asking to be administrator. An update downloaded before is not installed here, by
    // whichever NosVibeBOT starts, but below, by the first one that runs.
    velopack::VelopackApp::build().set_auto_apply_on_startup(false).run();

    let args: Vec<String> = std::env::args().collect();
    // Injecting into a game client that itself runs as administrator is impossible
    // otherwise, so NosVibeBOT always runs as one: Windows asks on launch.
    if !win32::is_elevated() {
        return win32::relaunch_elevated();
    }
    // `NosVibeBOT --inject-test <pid> <dll>` reports what the target's loader does with a DLL,
    // and compares that with a system DLL. Only in a build with the `dev-tools` feature.
    #[cfg(feature = "dev-tools")]
    if args.get(1).map(String::as_str) == Some("--inject-test") {
        let [_, _, pid, dll] = args.as_slice() else {
            anyhow::bail!("usage: NosVibeBOT --inject-test <pid> <dll>");
        };
        return nosvibebot_clients::inject_test::run(pid.parse().context("the pid is not a number")?, std::path::Path::new(dll));
    }
    // `NosVibeBOT --headless` runs without the window: for those who only use the tool API.
    let headless = args.iter().any(|arg| arg == "--headless");
    if headless {
        win32::ensure_console();
    }

    let log = nosvibebot_runtime::log::init();
    tracing::info!("NosVibeBOT v{}", nosvibebot_runtime::VERSION);
    // An update downloaded while NosVibeBOT ran before is installed as it starts again:
    // Velopack does it once this process has exited, and starts the new version. Not while
    // another NosVibeBOT runs: its files would be replaced under it. One that starts while
    // the first is being replaced exits, and the new version opens by itself.
    if nosvibebot_runtime::update_on_start(win32::first_instance()) {
        return Ok(());
    }
    tracing::info!("embedded dll: {} bytes ({})", payload::size(), payload::ARCH);

    // The window owns the main thread; everything else runs on the runtime's threads,
    // what the window asks included.
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().context("cannot start the runtime")?;
    tauri::async_runtime::set(runtime.handle().clone());
    if headless {
        let _runtime = runtime.enter();
        let (_runtime, work) = nosvibebot_runtime::start(log)?;
        return runtime.block_on(work);
    }

    // Without WebView2 there is no window, and the toolkit's own error says little.
    if !win32::has_webview2() {
        let missing = format!(
            "NosVibeBOT needs the Microsoft Edge WebView2 Runtime, which this PC does not have.\n\n\
             Install it from {} and start NosVibeBOT again.",
            win32::WEBVIEW2_DOWNLOAD
        );
        tracing::error!("{missing}");
        win32::alert(&missing);
        runtime.shutdown_background();
        return Ok(());
    }

    let result = window(&runtime, log);
    if let Err(e) = &result {
        tracing::error!("{e:#}");
        win32::alert(&format!("{e:#}"));
    }
    // Tasks that wait on the game are not waited for.
    runtime.shutdown_background();
    result
}

/// Shows the window and runs NosVibeBOT behind it, until it is quit.
fn window(runtime: &tokio::runtime::Runtime, log: Arc<nosvibebot_runtime::log::Log>) -> Result<()> {
    let handle = runtime.handle().clone();
    let app = tauri::Builder::default()
        // Started a second time, NosVibeBOT shows the window of the first.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _folder| show(app)))
        .invoke_handler(commands::handler())
        .manage(Subscriptions::default())
        .register_asynchronous_uri_scheme_protocol(images::SCHEME, images::serve)
        // A page that starts to load is a new one: what the one before it subscribed to
        // has nobody to go to any more.
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Started {
                webview.state::<Subscriptions>().end_all_of(webview.label());
            }
        })
        .setup(move |app| {
            let (runtime, work) = {
                let _runtime = handle.enter();
                nosvibebot_runtime::start(log)?
            };

            // The work ends only by failing; NosVibeBOT cannot go on without it.
            let app_handle = app.handle().clone();
            handle.spawn(async move {
                if let Err(e) = work.await {
                    tracing::error!("NosVibeBOT crashed: {e:#}");
                    win32::alert(&format!("NosVibeBOT has to close: {e:#}"));
                }
                app_handle.exit(1);
            });

            app.manage(runtime);
            tray::show(app.handle())?;
            Ok(())
        })
        // Closing the window quits NosVibeBOT, unless the player wants it in the notification
        // area: then it hides, the bots play on, and the icon there is where NosVibeBOT is quit.
        // What the window showed is not followed for it meanwhile.
        .on_window_event(|window, event| match event {
            // The window of a tool's page (commands/tools.rs) just closes.
            WindowEvent::CloseRequested { api, .. } if window.label() == WINDOW => {
                let to_tray = window.try_state::<Arc<Runtime>>().is_some_and(|runtime| runtime.minimize_to_tray());
                if to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    window.state::<Subscriptions>().rest(window.label());
                } else {
                    window.app_handle().exit(0);
                }
            }
            WindowEvent::Destroyed => window.state::<Subscriptions>().end_all_of(window.label()),
            _ => {}
        })
        .build(tauri::generate_context!())
        .context("cannot open the window")?;
    app.run(|_, _| {});
    Ok(())
}

/// Brings the window of NosVibeBOT to the front, wherever it is.
pub fn show(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        // What it shows is told how things are now.
        if let Some(runtime) = app.try_state::<Arc<Runtime>>() {
            commands::on_tokio(|| app.state::<Subscriptions>().wake(&runtime, WINDOW));
        }
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
