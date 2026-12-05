//! Safe wrappers over the Win32 process APIs shared by discovery and injection.

use std::{collections::HashMap, ffi::c_void, mem::size_of, path::PathBuf};

use anyhow::{Context, Result, bail};
use windows::{
    Win32::{
        Foundation::{ERROR_BAD_LENGTH, FILETIME, HANDLE, WAIT_TIMEOUT},
        System::{
            Diagnostics::{
                Debug::ReadProcessMemory,
                ToolHelp::{
                    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, PROCESSENTRY32W, Process32FirstW,
                    Process32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
                },
            },
            SystemInformation::IMAGE_FILE_MACHINE_UNKNOWN,
            Threading::{
                GetProcessTimes, IsWow64Process2, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, QueryFullProcessImageNameW,
                WaitForSingleObject,
            },
        },
    },
    core::PWSTR,
};

use nosvibebot_link::win32::OwnedHandle;

pub struct Process {
    pid: u32,
    handle: OwnedHandle,
}

/// The parent of every process that runs, by process id, as Windows lists them now.
pub fn parents() -> Result<HashMap<u32, u32>> {
    // SAFETY: plain FFI call; the returned handle is owned by `OwnedHandle`.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.context("cannot list the processes")?;
    // SAFETY: the snapshot was just made, and this is its only owner.
    let snapshot = unsafe { OwnedHandle::new(snapshot) };
    let mut parents = HashMap::new();
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY (both calls): `entry` is a valid, correctly sized out-structure.
    let mut more = unsafe { Process32FirstW(snapshot.get(), &mut entry) }.is_ok();
    while more {
        parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
        more = unsafe { Process32NextW(snapshot.get(), &mut entry) }.is_ok();
    }
    Ok(parents)
}

impl Process {
    pub fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<Self> {
        // SAFETY: plain FFI call; the returned handle is owned by `OwnedHandle`.
        let handle = unsafe { OpenProcess(access, false, pid) }?;
        // SAFETY: the handle was just opened, and this is its only owner.
        Ok(Self { pid, handle: unsafe { OwnedHandle::new(handle) } })
    }

    pub fn handle(&self) -> HANDLE {
        self.handle.get()
    }

    /// Creation time as a raw `FILETIME`.
    pub fn created(&self) -> Result<u64> {
        let mut created = FILETIME::default();
        let mut unused = [FILETIME::default(); 3];
        // SAFETY: all four out-pointers are valid locals.
        unsafe { GetProcessTimes(self.handle(), &mut created, &mut unused[0], &mut unused[1], &mut unused[2]) }?;
        Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    /// Full path of the executable the process runs.
    pub fn image_path(&self) -> Result<PathBuf> {
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        // SAFETY: `buffer` is valid for `len` characters; the call sets `len` to what it wrote.
        unsafe { QueryFullProcessImageNameW(self.handle(), PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len) }
            .context("cannot find out where the game is installed")?;
        Ok(String::from_utf16_lossy(&buffer[..len as usize]).into())
    }

    /// Needs `PROCESS_SYNCHRONIZE`.
    pub fn is_running(&self) -> bool {
        // SAFETY: plain FFI call on a live handle.
        unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_TIMEOUT }
    }

    /// `IMAGE_FILE_MACHINE_*` the process runs as (not the machine of the OS).
    pub fn machine(&self) -> Result<u16> {
        let mut process = IMAGE_FILE_MACHINE_UNKNOWN;
        let mut native = IMAGE_FILE_MACHINE_UNKNOWN;
        // SAFETY: both out-pointers are valid locals.
        unsafe { IsWow64Process2(self.handle(), &mut process, Some(&mut native)) }?;
        // "Unknown" means the process is not emulated, i.e. it runs as the native machine.
        Ok(if process == IMAGE_FILE_MACHINE_UNKNOWN { native.0 } else { process.0 })
    }

    /// Base address of a loaded module, by file name (case-insensitive).
    pub fn module_base(&self, name: &str) -> Result<Option<usize>> {
        Ok(self.modules()?.into_iter().find(|(module, _)| module.eq_ignore_ascii_case(name)).map(|(_, base)| base))
    }

    /// File name and base address of every module the process has loaded.
    pub fn modules(&self) -> Result<Vec<(String, usize)>> {
        let snapshot = self.module_snapshot()?;
        let mut modules = Vec::new();
        let mut entry = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        // SAFETY (both calls): `entry` is a valid, correctly sized out-structure.
        let mut more = unsafe { Module32FirstW(snapshot.get(), &mut entry) }.is_ok();
        while more {
            let len = entry.szModule.iter().position(|c| *c == 0).unwrap_or(entry.szModule.len());
            modules.push((String::from_utf16_lossy(&entry.szModule[..len]), entry.modBaseAddr as usize));
            more = unsafe { Module32NextW(snapshot.get(), &mut entry) }.is_ok();
        }
        Ok(modules)
    }

    fn module_snapshot(&self) -> Result<OwnedHandle> {
        // ERROR_BAD_LENGTH means the module list changed mid-snapshot; the docs say to retry.
        for _ in 0..4 {
            // SAFETY: plain FFI call; the returned handle is owned by `OwnedHandle`.
            match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid) } {
                // SAFETY: the snapshot was just made, and this is its only owner.
                Ok(handle) => return Ok(unsafe { OwnedHandle::new(handle) }),
                Err(e) if e.code() == ERROR_BAD_LENGTH.to_hresult() => continue,
                Err(e) => return Err(e).context("cannot list the modules of the game process"),
            }
        }
        bail!("the game process is still loading its modules; try again");
    }

    /// Fills `buffer` from the process's memory. Needs `PROCESS_VM_READ`.
    pub fn read(&self, address: usize, buffer: &mut [u8]) -> Result<()> {
        // SAFETY: `buffer` is valid for `buffer.len()` bytes; the kernel validates the remote range.
        unsafe { ReadProcessMemory(self.handle(), address as *const c_void, buffer.as_mut_ptr().cast(), buffer.len(), None) }?;
        Ok(())
    }

    pub fn read_u16(&self, address: usize) -> Result<u16> {
        let mut bytes = [0; 2];
        self.read(address, &mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    pub fn read_u32(&self, address: usize) -> Result<u32> {
        let mut bytes = [0; 4];
        self.read(address, &mut bytes)?;
        Ok(u32::from_le_bytes(bytes))
    }
}
