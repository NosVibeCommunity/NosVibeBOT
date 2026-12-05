//! Reading a game client from the outside, without the DLL, and checking layouts against
//! game executables.
//!
//! The reading itself is the DLL's own code, linked into this app as a static library (see
//! build.rs and apps/dll/src/peek/peek.hpp), so that it reads with the same layout the DLL
//! is given (see [`crate::layouts`]).

use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};

use nosvibebot_game::GameState;
use serde_json::Value;

use super::process::Process;

/// More than a character and a map ever take as JSON.
const BUFFER_BYTES: usize = 16 * 1024;
/// More than the checks of a whole layout take.
const REPORT_BYTES: usize = 1024 * 1024;

unsafe extern "C" {
    fn nosvibebot_peek(
        process: *mut c_void,
        executable: *const u16,
        layout: *const u8,
        layout_size: usize,
        buffer: *mut u8,
        capacity: usize,
    ) -> usize;
    fn nosvibebot_peek_language(
        process: *mut c_void,
        executable: *const u16,
        layout: *const u8,
        layout_size: usize,
        buffer: *mut u8,
        capacity: usize,
    ) -> usize;
    fn nosvibebot_check_layout(executable: *const u16, layout: *const u8, layout_size: usize, buffer: *mut u8, capacity: usize) -> usize;
    fn nosvibebot_probe(executable: *const u16, request: *const u8, request_size: usize, buffer: *mut u8, capacity: usize) -> usize;
    fn nosvibebot_layout_template(buffer: *mut u8, capacity: usize) -> usize;
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// Calls one of the functions above with a buffer of `capacity` bytes and returns what it wrote.
fn written(capacity: usize, call: impl FnOnce(*mut u8, usize) -> usize) -> Vec<u8> {
    let mut buffer = vec![0u8; capacity];
    let length = call(buffer.as_mut_ptr(), buffer.len()).min(buffer.len());
    buffer.truncate(length);
    buffer
}

/// The character and map of the client running as `process` (which must allow reading its
/// memory) from the file `executable`, read with `layout` (a layout JSON). `None` while no
/// character is in the game, or if the layout does not match this build of the client.
pub fn game_state(process: &Process, executable: &Path, layout: &str) -> Option<GameState> {
    let path = wide(executable);
    // SAFETY: `path` is null-terminated, `layout` and the buffer are valid for the sizes
    // given, and the handle stays open for the duration of the call.
    let json = written(BUFFER_BYTES, |buffer, capacity| unsafe {
        nosvibebot_peek(process.handle().0, path.as_ptr(), layout.as_ptr(), layout.len(), buffer, capacity)
    });
    serde_json::from_slice(&json).ok()
}

/// The code of the language the client runs in, which names its language files
/// (`NSlangData_<code>.NOS`). `None` if it cannot be read.
pub fn language(process: &Process, executable: &Path, layout: &str) -> Option<String> {
    let path = wide(executable);
    // SAFETY: as in game_state().
    let code = written(8, |buffer, capacity| unsafe {
        nosvibebot_peek_language(process.handle().0, path.as_ptr(), layout.as_ptr(), layout.len(), buffer, capacity)
    });
    let code = String::from_utf8(code).ok()?;
    (!code.is_empty()).then_some(code)
}

/// Checks a layout against the executable at `executable`: `{ ok, checks }` or `{ error }`.
/// Blocking: scans the whole file.
pub fn check_layout(executable: &Path, layout: &str) -> Value {
    let path = wide(executable);
    // SAFETY: `path` is null-terminated; `layout` and the buffer are valid for the sizes given.
    let json = written(REPORT_BYTES, |buffer, capacity| unsafe {
        nosvibebot_check_layout(path.as_ptr(), layout.as_ptr(), layout.len(), buffer, capacity)
    });
    parse_report(&json)
}

/// Looks a pattern or a class up in the executable at `executable`; see peek.hpp. Blocking.
pub fn probe(executable: &Path, request: &str) -> Value {
    let path = wide(executable);
    // SAFETY: as in check_layout().
    let json = written(REPORT_BYTES, |buffer, capacity| unsafe {
        nosvibebot_probe(path.as_ptr(), request.as_ptr(), request.len(), buffer, capacity)
    });
    parse_report(&json)
}

/// A layout with every entry this version of NosVibeBOT needs, and no values.
pub fn layout_template() -> Value {
    // SAFETY: the buffer is valid for its size.
    let json = written(REPORT_BYTES, |buffer, capacity| unsafe { nosvibebot_layout_template(buffer, capacity) });
    parse_report(&json)
}

fn parse_report(json: &[u8]) -> Value {
    serde_json::from_slice(json).unwrap_or_else(|_| serde_json::json!({ "error": "the check produced no report" }))
}
