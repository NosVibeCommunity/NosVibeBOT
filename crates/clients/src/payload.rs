//! The injectable DLL, built from apps/dll by build.rs and embedded in this binary.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};

const BYTES: &[u8] = include_bytes!(env!("NOSVIBEBOT_DLL_PATH"));

/// Architecture the DLL was built for (`Win32` or `x64`); it must match the game process.
pub const ARCH: &str = env!("NOSVIBEBOT_DLL_ARCH");

pub fn size() -> usize {
    BYTES.len()
}

/// `IMAGE_FILE_HEADER.Machine` of the embedded DLL.
pub fn machine() -> Result<u16> {
    let field = |offset: usize, len: usize| BYTES.get(offset..offset + len).context("embedded DLL is truncated");
    let pe = u32::from_le_bytes(field(0x3c, 4)?.try_into()?) as usize;
    if field(0, 2)? != b"MZ" || field(pe, 4)? != b"PE\0\0" {
        bail!("embedded DLL is not a PE image");
    }
    Ok(u16::from_le_bytes(field(pe + 4, 2)?.try_into()?))
}

/// Writes the embedded DLL into `folder` (LoadLibrary needs a file) and returns its path.
///
/// The file name carries a content hash, so a new build never has to overwrite a DLL
/// that is still loaded by a running game client.
pub fn extract(folder: &Path) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(format!("nosvibebot-{:016x}.dll", fnv1a(BYTES)));
    if fs::read(&path).ok().as_deref() != Some(BYTES) {
        // Write-then-rename: a concurrent reader never sees a half-written DLL.
        let partial = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&partial, BYTES)?;
        fs::rename(&partial, &path).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(path)
}

/// 64-bit FNV-1a. Only names the extracted file; it is not a security boundary.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
}
