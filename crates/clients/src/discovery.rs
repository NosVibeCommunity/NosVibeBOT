//! Finds game clients by the window class of their main window.

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Threading::PROCESS_QUERY_LIMITED_INFORMATION,
        UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId},
    },
    core::BOOL,
};

use super::{GameClient, process::Process};

/// Win32 class of the game's main window. The caption and the executable name vary
/// between launchers and servers, so neither is used to recognise a client.
const WINDOW_CLASS: &str = "TNosTaleMainF";

/// Every running game client, ordered by pid.
pub fn scan() -> Result<Vec<GameClient>> {
    let mut clients: Vec<GameClient> = Vec::new();
    // SAFETY: EnumWindows calls `visit` synchronously, while `clients` is alive and not otherwise borrowed.
    unsafe { EnumWindows(Some(visit), LPARAM(&raw mut clients as isize)) }.context("cannot enumerate windows")?;
    clients.sort_by_key(|client| client.pid);
    clients.dedup_by_key(|client| client.pid);
    Ok(clients)
}

unsafe extern "system" fn visit(window: HWND, context: LPARAM) -> BOOL {
    // SAFETY: `context` is the `&mut Vec<GameClient>` that `scan` passed to EnumWindows.
    let clients = unsafe { &mut *(context.0 as *mut Vec<GameClient>) };

    let mut class = [0u16; 64];
    // SAFETY (all three calls): the buffers are valid locals and `window` comes straight from EnumWindows.
    let len = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
    if String::from_utf16_lossy(&class[..len]) == WINDOW_CLASS {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        let mut title = [0u16; 256];
        let len = unsafe { GetWindowTextW(window, &mut title) }.max(0) as usize;
        if pid != 0 {
            clients.push(GameClient { pid, created: created(pid), title: String::from_utf16_lossy(&title[..len]) });
        }
    }
    true.into() // keep enumerating
}

/// 0 when the process cannot be opened (e.g. it runs elevated and NosVibeBOT does not).
fn created(pid: u32) -> u64 {
    Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION).and_then(|process| process.created()).unwrap_or(0)
}
