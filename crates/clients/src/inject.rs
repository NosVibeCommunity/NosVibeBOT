//! Loads the DLL into a game client with a `LoadLibraryW` remote thread.
//!
//! NosVibeBOT and the game are usually different architectures (x64 vs x86), so the address of
//! `LoadLibraryW` cannot be taken from this process. It is resolved from the export table of
//! the `kernel32.dll` mapped *in the target*, which works for any combination and is why no
//! separate helper executable is needed.

use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use windows::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{
        Diagnostics::Debug::WriteProcessMemory,
        Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx},
        SystemInformation::IMAGE_FILE_MACHINE_I386,
        Threading::{
            CreateRemoteThread, GetExitCodeThread, LPTHREAD_START_ROUTINE, PROCESS_ACCESS_RIGHTS, PROCESS_CREATE_THREAD,
            PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE, WaitForSingleObject,
        },
    },
};

use super::{GameClient, process::Process};
use crate::payload;
use nosvibebot_link::win32::OwnedHandle;

const LOAD_TIMEOUT: Duration = Duration::from_secs(15);

/// What the target's loader did with a DLL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadOutcome {
    /// `LoadLibraryW` returned this module base.
    Loaded(usize),
    /// `LoadLibraryW` returned null and left this Win32 error behind.
    Refused(u32),
    /// The thread never returned. `reached_load` says whether it got as far as calling
    /// `LoadLibraryW`, which tells a thread killed on sight from one killed inside the load.
    Killed { reached_load: bool },
}

/// Loads `dll` into `client`. Returns once `LoadLibraryW` has succeeded inside the game;
/// the DLL then connects back on its own. Blocking — call it off the async runtime.
pub fn inject(client: &GameClient, dll: &Path) -> Result<()> {
    let process = open(client)?;
    if already_loaded(&process, dll)? {
        // DllMain will not run again, but the copy already there reconnects on its own.
        return Ok(());
    }
    let load_library = load_library_address(&process)?;
    if plain_load(&process, dll, load_library)?.is_some() {
        return Ok(());
    }
    // A zero exit code only says that LoadLibraryW returned null. Ask again through the
    // reporting stub, which can say why — and which also succeeds if the first attempt was
    // merely unlucky.
    match reported_load(&process, dll, load_library)? {
        LoadOutcome::Loaded(_) => Ok(()),
        LoadOutcome::Refused(error) => bail!("the game process could not load the DLL ({})", describe(error)),
        LoadOutcome::Killed { reached_load: true } => {
            bail!("the game process began loading the DLL, but the thread was terminated inside the load")
        }
        LoadOutcome::Killed { reached_load: false } => {
            bail!("the game process terminated the thread before it could load the DLL")
        }
    }
}

/// Whether `dll` is already loaded in `process`. Fails if another build of the DLL is: it
/// stays loaded with its packet hooks in place (they cannot be removed safely), and a second
/// copy would find the hooked routines no longer match the layout.
fn already_loaded(process: &Process, dll: &Path) -> Result<bool> {
    let wanted = dll.file_name().and_then(|name| name.to_str()).context("the DLL path has no file name")?;
    let mut same = false;
    for (module, _) in process.modules()? {
        let lower = module.to_ascii_lowercase();
        if !(lower.starts_with("nosvibebot-") && lower.ends_with(".dll")) {
            continue;
        }
        if module.eq_ignore_ascii_case(wanted) {
            same = true;
        } else {
            bail!(
                "this game client still has an older build of the NosVibeBOT DLL loaded ({module}); restart the game \
                 client to load this one"
            );
        }
    }
    Ok(same)
}

/// Opens a game client with the rights injection needs.
pub fn open(client: &GameClient) -> Result<Process> {
    let process = Process::open(client.pid, access()).context("cannot open the game process")?;
    ensure!(process.is_running() && process.created()? == client.created, "the game client was closed");
    ensure!(
        process.machine()? == payload::machine()?,
        "this NosVibeBOT embeds a {} DLL, which does not match the game process",
        payload::ARCH
    );
    Ok(process)
}

/// Opens any process with the rights injection needs; used by `--inject-test`.
#[cfg(feature = "dev-tools")]
pub fn open_target(pid: u32) -> Result<Process> {
    Process::open(pid, access()).context("cannot open the process")
}

fn access() -> PROCESS_ACCESS_RIGHTS {
    PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_SYNCHRONIZE
}

/// Address of `LoadLibraryW` in the `kernel32.dll` mapped in `process`.
pub fn load_library_address(process: &Process) -> Result<usize> {
    let kernel32 = process.module_base("kernel32.dll")?.context("the game process has not loaded kernel32 yet")?;
    remote_export(process, kernel32, "LoadLibraryW")
}

/// The image signature policy the target was created with, as
/// `PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY.Flags`. Zero means no per-process restriction.
#[cfg(feature = "dev-tools")]
pub fn signature_policy(process: &Process) -> Result<u32> {
    use windows::Win32::System::{
        SystemServices::PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY,
        Threading::{GetProcessMitigationPolicy, ProcessSignaturePolicy},
    };

    let mut policy = PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY::default();
    // SAFETY: `policy` is the structure this policy fills, and its size is passed with it.
    unsafe {
        GetProcessMitigationPolicy(
            process.handle(),
            ProcessSignaturePolicy,
            (&raw mut policy).cast(),
            size_of::<PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY>(),
        )
    }?;
    // SAFETY: the call filled the union, and `Flags` is the whole of it.
    Ok(unsafe { policy.Anonymous.Flags })
}

/// The original injection: `LoadLibraryW` itself is the remote thread's start routine.
/// `Ok(None)` means the loader returned null, which on its own says nothing about why.
fn plain_load(process: &Process, dll: &Path, load_library: usize) -> Result<Option<usize>> {
    let argument = RemoteBuffer::with_contents(process, &path_bytes(dll))?;

    // SAFETY: `load_library` is the address of LoadLibraryW in the target, whose signature
    // (one pointer argument, pointer-sized return) is compatible with a thread start routine.
    let thread = unsafe {
        let start: LPTHREAD_START_ROUTINE = std::mem::transmute(load_library);
        CreateRemoteThread(process.handle(), None, 0, start, Some(argument.address), 0, None)
    }
    .context("cannot start a thread in the game process")?;
    // SAFETY: the thread was just made, and this is the only owner of its handle.
    let thread = unsafe { OwnedHandle::new(thread) };

    // SAFETY: plain FFI call on a live thread handle.
    if unsafe { WaitForSingleObject(thread.get(), LOAD_TIMEOUT.as_millis() as u32) } != WAIT_OBJECT_0 {
        // The loader may still be reading the path; leave it in the target rather than free it.
        argument.leak();
        bail!("the game process did not finish loading the DLL in time");
    }
    let mut module = 0;
    // SAFETY: `module` is a valid out-pointer and the thread has exited.
    unsafe { GetExitCodeThread(thread.get(), &mut module) }?;
    // The exit code is LoadLibraryW's return value (truncated to 32 bits): null on failure.
    Ok((module != 0).then_some(module as usize))
}

/// Offsets inside the one block `reported_load` allocates in the target.
const STATUS_OFFSET: usize = 0x00;
const STUB_OFFSET: usize = 0x10;
const PATH_OFFSET: usize = 0x100;

/// Loads `dll` through a stub that calls `LoadLibraryW` and, on failure, returns the Win32
/// error left in the thread's TEB, tagged with the high bit so it cannot be mistaken for a
/// module base. The stub also records how far it got, which tells a terminated thread apart
/// from a refused load.
pub fn reported_load(process: &Process, dll: &Path, load_library: usize) -> Result<LoadOutcome> {
    ensure!(process.machine()? == IMAGE_FILE_MACHINE_I386.0, "the reporting stub is 32-bit and this process is not");

    let path = path_bytes(dll);
    let size = PATH_OFFSET + path.len();
    // SAFETY: plain FFI call; a null return is handled below.
    let base = unsafe { VirtualAllocEx(process.handle(), None, size, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    ensure!(!base.is_null(), "cannot allocate memory in the game process");
    let base = base as usize;

    let code = stub(base + STATUS_OFFSET, load_library);
    let mut block = vec![0u8; size];
    block[STUB_OFFSET..STUB_OFFSET + code.len()].copy_from_slice(&code);
    block[PATH_OFFSET..].copy_from_slice(&path);
    // SAFETY: `block` is valid for `size` bytes and the remote range was just allocated.
    let written = unsafe { WriteProcessMemory(process.handle(), base as *const c_void, block.as_ptr().cast(), size, None) };
    if let Err(e) = written {
        // SAFETY: the allocation is ours and nothing in the target has used it.
        unsafe {
            let _ = VirtualFreeEx(process.handle(), base as *mut c_void, 0, MEM_RELEASE);
        }
        return Err(e).context("cannot write to the game process");
    }

    // SAFETY: the stub is at `base + STUB_OFFSET` and takes the path pointer as its argument.
    let thread = unsafe {
        let start: LPTHREAD_START_ROUTINE = std::mem::transmute(base + STUB_OFFSET);
        CreateRemoteThread(process.handle(), None, 0, start, Some((base + PATH_OFFSET) as *const c_void), 0, None)
    }
    .context("cannot start a thread in the game process")?;
    // SAFETY: the thread was just made, and this is the only owner of its handle.
    let thread = unsafe { OwnedHandle::new(thread) };

    // SAFETY: plain FFI call on a live thread handle.
    if unsafe { WaitForSingleObject(thread.get(), LOAD_TIMEOUT.as_millis() as u32) } != WAIT_OBJECT_0 {
        // The thread may still run and write to this block; leave it in the target.
        bail!("the game process did not finish loading the DLL in time");
    }
    let mut code = 0;
    // SAFETY: `code` is a valid out-pointer and the thread has exited.
    unsafe { GetExitCodeThread(thread.get(), &mut code) }?;
    let status = process.read_u32(base + STATUS_OFFSET).unwrap_or(0);
    // SAFETY: the thread has exited and nothing in the target uses this block any more.
    unsafe {
        let _ = VirtualFreeEx(process.handle(), base as *mut c_void, 0, MEM_RELEASE);
    }

    Ok(match (status, code) {
        (2, 0) => LoadOutcome::Refused(0),
        (2, value) if value & 0x8000_0000 != 0 => LoadOutcome::Refused(value & 0x7fff_ffff),
        (2, value) => LoadOutcome::Loaded(value as usize),
        (1, _) => LoadOutcome::Killed { reached_load: true },
        _ => LoadOutcome::Killed { reached_load: false },
    })
}

/// x86 code for the reporting stub. Entry: `[esp+4]` is the path. Returns the module base,
/// or the thread's last error with the high bit set. Writes 1 to `status` before the call
/// and 2 after it, so a thread killed mid-load can be recognised.
fn stub(status: usize, load_library: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(50);
    code.push(0xBA); // mov edx, status
    code.extend_from_slice(&(status as u32).to_le_bytes());
    code.extend_from_slice(&[0xC7, 0x02, 0x01, 0x00, 0x00, 0x00]); // mov dword [edx], 1
    code.extend_from_slice(&[0x8B, 0x44, 0x24, 0x04]); // mov eax, [esp+4]
    code.push(0x50); // push eax
    code.push(0xB8); // mov eax, load_library
    code.extend_from_slice(&(load_library as u32).to_le_bytes());
    code.extend_from_slice(&[0xFF, 0xD0]); // call eax
    code.extend_from_slice(&[0x85, 0xC0]); // test eax, eax
    code.extend_from_slice(&[0x75, 0x0B]); // jne past the error branch
    code.extend_from_slice(&[0x64, 0xA1, 0x34, 0x00, 0x00, 0x00]); // mov eax, fs:[0x34] (LastErrorValue)
    code.extend_from_slice(&[0x0D, 0x00, 0x00, 0x00, 0x80]); // or eax, 0x80000000
    code.push(0xBA); // mov edx, status
    code.extend_from_slice(&(status as u32).to_le_bytes());
    code.extend_from_slice(&[0xC7, 0x02, 0x02, 0x00, 0x00, 0x00]); // mov dword [edx], 2
    code.push(0xC3); // ret
    code
}

/// The Win32 error in words, with the codes a refused DLL usually leaves behind spelled out.
pub fn describe(error: u32) -> String {
    match error {
        0 => "error 0: the loader gave no reason".into(),
        5 => "error 5: access denied".into(),
        126 => "error 126: a dependency of the DLL was not found".into(),
        127 => "error 127: a procedure the DLL imports was not found".into(),
        193 => "error 193: the file is not a valid image for this process".into(),
        216 => "error 216: the DLL's architecture does not match the process".into(),
        577 => "error 577: Code Integrity refused the image, so this process only loads signed DLLs".into(),
        1114 => "error 1114: the DLL's DllMain failed".into(),
        other => format!("error {other}: {}", std::io::Error::from_raw_os_error(other as i32)),
    }
}

fn path_bytes(dll: &Path) -> Vec<u8> {
    dll.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Address of a function exported by the module mapped at `base` in `process`.
fn remote_export(process: &Process, base: usize, name: &str) -> Result<usize> {
    let at = |rva: u32| base + rva as usize;

    let pe = at(process.read_u32(base + 0x3c)?);
    ensure!(process.read_u32(pe)? == u32::from_le_bytes(*b"PE\0\0"), "unexpected module image in the game process");
    let optional_header = pe + 24;
    // The data directories sit at a different offset in PE32 and PE32+ images.
    let export_entry = optional_header
        + match process.read_u16(optional_header)? {
            0x10b => 96,
            0x20b => 112,
            magic => bail!("unsupported PE format {magic:#x} in the game process"),
        };
    let (table_rva, table_size) = (process.read_u32(export_entry)?, process.read_u32(export_entry + 4)?);
    ensure!(table_rva != 0, "the module has no export table");

    // Field offsets of IMAGE_EXPORT_DIRECTORY.
    let table = at(table_rva);
    let name_count = process.read_u32(table + 24)? as usize;
    let functions = at(process.read_u32(table + 28)?);
    let ordinals = at(process.read_u32(table + 36)?);
    let mut names = vec![0u8; name_count * 4];
    process.read(at(process.read_u32(table + 32)?), &mut names)?;

    let wanted: Vec<u8> = name.bytes().chain([0]).collect();
    let mut candidate = vec![0u8; wanted.len()];
    for (index, name_rva) in names.as_chunks::<4>().0.iter().enumerate() {
        let name_rva = u32::from_le_bytes(*name_rva);
        if process.read(at(name_rva), &mut candidate).is_err() || candidate != wanted {
            continue;
        }
        let ordinal = process.read_u16(ordinals + index * 2)? as usize;
        let function = process.read_u32(functions + ordinal * 4)?;
        // An address inside the export table is a forwarder string, not code.
        ensure!(!(table_rva..table_rva + table_size).contains(&function), "{name} is forwarded to another module");
        return Ok(at(function));
    }
    bail!("{name} is not exported by the module");
}

/// Memory allocated in another process, released on drop.
struct RemoteBuffer<'a> {
    process: &'a Process,
    address: *const c_void,
}

impl<'a> RemoteBuffer<'a> {
    fn with_contents(process: &'a Process, contents: &[u8]) -> Result<Self> {
        // SAFETY: plain FFI call; a null return is handled below.
        let address = unsafe { VirtualAllocEx(process.handle(), None, contents.len(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        ensure!(!address.is_null(), "cannot allocate memory in the game process");
        let buffer = Self { process, address };
        // SAFETY: `contents` is valid for its length and the remote range was just allocated.
        unsafe { WriteProcessMemory(process.handle(), address, contents.as_ptr().cast(), contents.len(), None) }
            .context("cannot write to the game process")?;
        Ok(buffer)
    }

    /// Gives up ownership without freeing; the memory lives until the target exits.
    fn leak(self) {
        std::mem::forget(self);
    }
}

impl Drop for RemoteBuffer<'_> {
    fn drop(&mut self) {
        // SAFETY: the allocation is owned by this buffer and no remote code uses it any more.
        unsafe {
            let _ = VirtualFreeEx(self.process.handle(), self.address as *mut c_void, 0, MEM_RELEASE);
        }
    }
}
