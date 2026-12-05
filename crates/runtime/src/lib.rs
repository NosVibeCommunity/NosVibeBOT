//! The runtime of NosVibeBOT: everything it does, without a window. The app
//! (apps/nosvibebot/src-tauri) puts a window around it. All of it runs on the player's machine
//! and keeps what it knows there: nothing asks a server.
//!
//! It puts the other crates together: the game clients of `nosvibebot-clients`, their sessions
//! (`nosvibebot-link`), the player's configs (`nosvibebot-configs`), the bot (`nosvibebot-bot`) and
//! the macros (`nosvibebot-macros`).
//!
//! * [`Runtime`] connects them all. Whoever uses it (the window, through the commands of
//!   the app) asks with its methods and hears what changes with `Runtime::subscribe`;
//!   [`views`] are the shapes of both.
//! * `tools` serves the tool API: a local websocket through which the user's own programs
//!   use all of it.
//! * `images` reads icons, maps and names from the game's data files.
//! * The plugins of `plugins/` are compiled in; `runtime/plugins.rs` runs them.
//! * [`config`] is where NosVibeBOT keeps its data, and what the player set.
//! * [`log`] keeps what all of them have to say.

// One call asks Windows for the local time (log.rs); nothing else may be unsafe.
#![deny(unsafe_code)]

pub mod config;
mod images;
pub mod log;
mod runtime;
#[cfg(test)]
mod testing;
mod tools;
pub mod views;

use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::sync::mpsc;

use nosvibebot_clients::layouts::Layouts;
use nosvibebot_configs::library::Library;
use nosvibebot_link::{Listener, SessionHub};
pub use runtime::{Interest, Runtime, Subscription, Wanted, install_downloaded};

/// The version of NosVibeBOT, as the window and the tools are told.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Sets NosVibeBOT up, and answers with its runtime and with its work: a future that runs until
/// something it cannot run without fails. Call it on the tokio runtime the work is to run on.
///
/// `log` is what [`log::init`] gave: the plugins that show the log read it there.
pub fn start(log: Arc<log::Log>) -> Result<(Arc<Runtime>, impl Future<Output = Result<()>> + Send + 'static)> {
    let data = config::data_dir()?;
    let listener = Listener::bind().context("cannot open the pipe for game clients (is NosVibeBOT running already?)")?;
    let layouts = Arc::new(Layouts::open(data.join("layouts")));
    let library = Arc::new(Library::open(data.clone()));
    let (events, events_rx) = mpsc::unbounded_channel();
    let sessions = Arc::new(SessionHub::new(events, layouts.clone()));
    let runtime = Arc::new(Runtime::new(sessions.clone(), layouts, library, data, log, nosvibebot_plugin_registry::all()));
    runtime.start_plugins();
    runtime.tell_names();
    runtime.remember_version();

    let work = {
        let runtime = runtime.clone();
        async move {
            tokio::select! {
                result = sessions.serve(listener) => result.context("the pipe for game clients failed"),
                _ = runtime.clone().run(events_rx) => unreachable!("the runtime runs until the app exits"),
                _ = runtime.clone().report_macros() => unreachable!("the macros are reported until the app exits"),
                () = runtime.clone().keep_official() => unreachable!("the patchlist is kept until the app exits"),
                () = runtime.clone().keep_updated() => unreachable!("updates are looked for until the app exits"),
                result = tools::serve(runtime.clone()) => result.context("the tool API failed"),
            }
        }
    };
    Ok((runtime, work))
}
