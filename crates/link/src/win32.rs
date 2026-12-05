//! The one Win32 helper everything that holds a kernel handle shares.

use windows::Win32::Foundation::{CloseHandle, HANDLE};

/// A kernel handle that is closed when dropped.
pub struct OwnedHandle(HANDLE);

impl OwnedHandle {
    /// Takes over a handle.
    ///
    /// # Safety
    /// The handle is open and nothing else closes it.
    pub unsafe fn new(handle: HANDLE) -> Self {
        Self(handle)
    }

    /// The handle, for calls that only use it.
    pub fn get(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: this type owns the handle exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
