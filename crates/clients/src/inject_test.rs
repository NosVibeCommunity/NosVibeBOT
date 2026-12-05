//! `NosVibeBOT.exe --inject-test <pid> <dll>`: one injection attempt with a full report.
//!
//! Dev-only. It makes the same `LoadLibraryW` call as a normal injection, but through a stub
//! that reports the Win32 error the loader leaves behind, and then repeats the attempt with a
//! system DLL as a control. Comparing the two separates "this process refuses every foreign
//! module" from "this process refuses this file".

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};

use super::{
    inject::{self, LoadOutcome},
    process::Process,
};

/// Runs the report and prints it. An error means the attempt could not be made at all.
pub fn run(pid: u32, dll: &Path) -> Result<()> {
    let process = inject::open_target(pid)?;
    println!("target   pid {pid}");
    println!("         image   {}", process.image_path().unwrap_or_default().display());
    println!("         machine {}", machine_name(process.machine()?));
    match inject::signature_policy(&process) {
        Ok(flags) => println!("         images  {}", signature_policy_text(flags)),
        Err(e) => println!("         images  unknown ({e})"),
    }
    println!("dll      {}", dll.display());
    println!("         machine {}, {} bytes", machine_name(file_machine(dll)?), std::fs::metadata(dll).map(|m| m.len()).unwrap_or(0));
    println!();

    let load_library = inject::load_library_address(&process)?;
    let first = inject::reported_load(&process, dll, load_library)?;
    print_outcome("this dll", dll, first);
    if matches!(first, LoadOutcome::Loaded(_)) {
        println!("\nthe DLL loads into this process, so a failed injection was not a load failure.");
        return Ok(());
    }

    let Some(control) = control_dll(&process) else {
        println!("\nno system DLL is available as a control.");
        return Ok(());
    };
    let second = inject::reported_load(&process, &control, load_library)?;
    print_outcome("control", &control, second);
    println!();
    match second {
        LoadOutcome::Loaded(_) => match first {
            LoadOutcome::Refused(577) => println!(
                "verdict: this process only lets signed images load, so Code Integrity refuses the unsigned DLL \
                 before the game's own code ever sees it."
            ),
            _ => println!(
                "verdict: this DLL is refused but a system DLL loads, so the refusal is specific to this file \
                 (its path, its name or its signature)."
            ),
        },
        _ => println!(
            "verdict: every foreign module is refused, including a system DLL, so the process's loader is \
             blocked before the file matters."
        ),
    }
    Ok(())
}

fn print_outcome(label: &str, path: &Path, outcome: LoadOutcome) {
    println!("{label:<8} {}", path.display());
    match outcome {
        LoadOutcome::Loaded(module) => println!("         loaded at {module:#x}"),
        LoadOutcome::Refused(error) => println!("         refused, {}", inject::describe(error)),
        LoadOutcome::Killed { reached_load: true } => {
            println!("         the thread was terminated inside LoadLibraryW")
        }
        LoadOutcome::Killed { reached_load: false } => {
            println!("         the thread was terminated before it called LoadLibraryW")
        }
    }
}

/// A 32-bit system DLL the target has not loaded yet, for the control attempt.
fn control_dll(process: &Process) -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("SystemRoot")?);
    let dir = [root.join("SysWOW64"), root.join("System32")].into_iter().find(|dir| dir.is_dir())?;
    ["winscard.dll", "msvfw32.dll", "odbccp32.dll"].into_iter().find_map(|name| {
        if process.module_base(name).ok().flatten().is_some() {
            return None;
        }
        let path = dir.join(name);
        path.is_file().then_some(path)
    })
}

fn file_machine(path: &Path) -> Result<u16> {
    let mut header = vec![0u8; 0x1000];
    let mut file = std::fs::File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let len = file.read(&mut header)?;
    let bytes = &header[..len];
    let field = |at: usize, len: usize| bytes.get(at..at + len).context("the DLL is truncated");
    ensure!(field(0, 2)? == b"MZ", "{} is not a PE image", path.display());
    let pe = u32::from_le_bytes(field(0x3c, 4)?.try_into()?) as usize;
    ensure!(field(pe, 4)? == b"PE\0\0", "{} is not a PE image", path.display());
    Ok(u16::from_le_bytes(field(pe + 4, 2)?.try_into()?))
}

fn machine_name(machine: u16) -> String {
    match machine {
        0x014c => "x86".into(),
        0x8664 => "x64".into(),
        0xaa64 => "arm64".into(),
        other => format!("unknown ({other:#06x})"),
    }
}

/// `PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY.Flags` in words.
fn signature_policy_text(flags: u32) -> String {
    let mut parts = Vec::new();
    if flags & 0x1 != 0 {
        parts.push("Microsoft-signed images only");
    }
    if flags & 0x2 != 0 {
        parts.push("Store-signed images only");
    }
    if flags & 0x4 != 0 {
        parts.push("enforced only for images that opt in");
    }
    if flags & 0x8 != 0 {
        parts.push("auditing Microsoft-signed only");
    }
    if flags & 0x10 != 0 {
        parts.push("auditing Store-signed only");
    }
    if parts.is_empty() { "no signature restriction".into() } else { parts.join(", ") }
}
