//! Asking a web server for something, with the HTTP of Windows (WinHTTP): its certificates
//! and its proxy, and nothing to ship for it. Blocking.
#![allow(unsafe_code)]

use std::ffi::c_void;

use anyhow::{Result, bail};
use windows::{
    Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
        WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetTimeouts,
    },
    core::{HSTRING, PCWSTR, w},
};

/// The most an answer may be.
const MAX_BYTES: usize = 16 * 1024 * 1024;
const TIMEOUT_MS: i32 = 15_000;

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed once.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn handle(raw: *mut c_void, what: &str) -> Result<Handle> {
    if raw.is_null() {
        bail!("{what}: {}", windows::core::Error::from_thread());
    }
    Ok(Handle(raw))
}

/// The body of `GET https://<host><path>`, as text.
pub fn get(host: &str, path: &str) -> Result<String> {
    let (host, path) = (HSTRING::from(host), HSTRING::from(path));
    // SAFETY: every pointer handed over is to a string or a buffer that outlives the call,
    // and every handle is used only while open.
    unsafe {
        let session =
            handle(WinHttpOpen(w!("NosVibeBOT"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "open")?;
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)?;
        let connection = handle(WinHttpConnect(session.0, &host, 443, 0), "connect")?;
        let request = handle(
            WinHttpOpenRequest(connection.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE),
            "request",
        )?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;

        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        if status != 200 {
            bail!("the server answered {status}");
        }

        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read)?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
            if body.len() > MAX_BYTES {
                bail!("the answer is too large");
            }
        }
        Ok(String::from_utf8(body)?)
    }
}
