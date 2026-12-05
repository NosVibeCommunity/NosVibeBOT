//! The version of a game executable, from its version resource.

use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};

use windows::{
    Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
    core::{PCWSTR, w},
};

/// The file version of the executable at `path`, e.g. "0.9.3.3261"; `None` if it has none.
pub fn file_version(path: &Path) -> Option<String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let path = PCWSTR(wide.as_ptr());
    // SAFETY: `path` is null-terminated and outlives both calls; `data` is sized as the
    // first call says, and `info` points into `data`, which outlives its use.
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let mut info: *mut c_void = std::ptr::null_mut();
        let mut length = 0u32;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut info, &mut length).as_bool() || info.is_null() {
            return None;
        }
        let info = &*info.cast::<VS_FIXEDFILEINFO>();
        let (ms, ls) = (info.dwFileVersionMS, info.dwFileVersionLS);
        Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
    }
}
