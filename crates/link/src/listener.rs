//! The named pipe that injected DLLs connect to.

use std::{ffi::c_void, io, os::windows::io::AsRawHandle};

use anyhow::{Context, Result};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows::{
    Win32::{
        Foundation::{HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        System::{
            Pipes::GetNamedPipeClientProcessId,
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{HSTRING, PWSTR},
};

use super::wire::PIPE_NAME;
use crate::win32::OwnedHandle;

pub struct Listener {
    security: PipeSecurity,
    /// The instance waiting for the next DLL. One must always exist, or connecting DLLs
    /// would see the pipe as missing.
    next: NamedPipeServer,
}

impl Listener {
    /// Fails if another NosVibeBOT already serves the pipe.
    pub fn bind() -> Result<Self> {
        let security = PipeSecurity::for_current_user()?;
        let next = security.create_instance(true).context("another NosVibeBOT is already running on this machine")?;
        Ok(Self { security, next })
    }

    /// Waits for the next DLL; returns its connection and the process id it runs in.
    pub async fn accept(&mut self) -> io::Result<(NamedPipeServer, u32)> {
        loop {
            let connected = self.next.connect().await;
            let pipe = std::mem::replace(&mut self.next, self.security.create_instance(false)?);
            // A client that vanished mid-connect only costs that one instance.
            if let (Ok(()), Ok(pid)) = (connected, client_pid(&pipe)) {
                return Ok((pipe, pid));
            }
        }
    }
}

fn client_pid(pipe: &NamedPipeServer) -> windows::core::Result<u32> {
    let mut pid = 0;
    // SAFETY: the handle is a live pipe owned by `pipe`; `pid` is a valid out-pointer.
    unsafe { GetNamedPipeClientProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }?;
    Ok(pid)
}

/// Access rules for the pipe: the current user, administrators and SYSTEM — nobody else.
///
/// The default rules would not do: when NosVibeBOT runs elevated they exclude the user's
/// own non-elevated processes, i.e. the game.
struct PipeSecurity {
    descriptor: PSECURITY_DESCRIPTOR,
}

// SAFETY: the descriptor is an immutable heap allocation owned by this value.
unsafe impl Send for PipeSecurity {}

impl PipeSecurity {
    fn for_current_user() -> Result<Self> {
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{})", current_user_sid()?));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `sddl` is a valid string and `descriptor` a valid out-pointer.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None) }
            .context("cannot build the pipe's access rules")?;
        Ok(Self { descriptor })
    }

    fn create_instance(&self, first: bool) -> io::Result<NamedPipeServer> {
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: `attributes` is a valid SECURITY_ATTRIBUTES for the duration of the call.
        unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .create_with_security_attributes_raw(PIPE_NAME, (&raw mut attributes).cast::<c_void>())
        }
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by the system with LocalAlloc and is owned here.
        unsafe {
            LocalFree(Some(HLOCAL(self.descriptor.0)));
        }
    }
}

fn current_user_sid() -> Result<String> {
    // SAFETY: straightforward FFI; every out-pointer is a valid local and each buffer is
    // sized by the call that precedes its use.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::new(token);

        let mut size = 0;
        let _ = GetTokenInformation(token.get(), TokenUser, None, 0, &mut size); // fails by design: reports the size
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)]; // u64 keeps TOKEN_USER aligned
        GetTokenInformation(token.get(), TokenUser, Some(buffer.as_mut_ptr().cast()), size, &mut size)?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();

        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid?)
    }
}
