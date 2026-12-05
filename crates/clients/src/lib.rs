//! Game clients running on this machine: finding them, reading them from the outside and
//! loading the DLL into them.
//!
//! * the root finds the clients ([`scan`]) and injects the DLL ([`inject`]).
//! * [`layouts`] holds what is known about each version of the game, from files.
//! * [`payload`] is the DLL itself, built from apps/dll and embedded.
//! * [`peer`] tells which program is at the other end of a local connection.
//! * [`official`] tells the official game client from another, by Gameforge's patchlist.
//!
//! This is the one crate that runs CMake and that touches other processes: nearly all the
//! `unsafe` of NosVibeBOT is here.

mod discovery;
mod inject;
#[cfg(feature = "dev-tools")]
pub mod inject_test;
pub mod layouts;
pub mod official;
pub mod payload;
mod peek;
pub mod peer;
mod process;
mod version;
pub mod web;

use std::path::PathBuf;

use anyhow::{Context, Result};
use nosvibebot_game::GameState;
use windows::Win32::System::Threading::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};

pub use discovery::scan;
pub use inject::inject;
pub use peek::{check_layout, layout_template, probe};
use process::Process;
pub use version::file_version;

/// Full path of the executable the process `pid` runs.
pub fn executable_of(pid: u32) -> Result<PathBuf> {
    Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?.image_path()
}

/// A running game client, identified by its main window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameClient {
    pub pid: u32,
    /// Process creation time (a raw `FILETIME`), or 0 when the process cannot be inspected.
    /// Together with the pid it tells a client apart from a later process reusing the pid.
    pub created: u64,
    /// Caption of the game window.
    pub title: String,
}

impl GameClient {
    /// The `NostaleData` folder of the installation this client runs from.
    pub fn data_dir(&self) -> Result<PathBuf> {
        let executable = self.executable()?;
        let folder = executable.parent().context("the game executable has no folder")?;
        Ok(folder.join("NostaleData"))
    }

    /// Full path of the game executable this client runs.
    pub fn executable(&self) -> Result<PathBuf> {
        executable_of(self.pid)
    }

    /// The character and map of this client, read from the outside with `layout` (a layout
    /// JSON): it works without the DLL, so it tells which client is which before any is
    /// injected. `None` while no character is in the game, or if the client cannot be read.
    pub fn peek(&self, layout: &str) -> Option<GameState> {
        let process = Process::open(self.pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ).ok()?;
        peek::game_state(&process, &process.image_path().ok()?, layout)
    }

    /// The code of the language the client runs in ("UK", "DE", ...), read from the outside.
    pub fn language(&self, layout: &str) -> Option<String> {
        let process = Process::open(self.pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ).ok()?;
        peek::language(&process, &process.image_path().ok()?, layout)
    }

    /// Identifier handed to the UI; stable for the lifetime of the process.
    pub fn id(&self) -> String {
        format!("{}-{}", self.pid, self.created)
    }
}
