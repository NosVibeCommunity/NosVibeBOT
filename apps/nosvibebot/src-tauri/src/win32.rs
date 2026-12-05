//! What the shell asks of Windows itself: whether it runs elevated, a console, a message box.

use anyhow::{Context, Result, bail};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken},
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL},
        },
    },
    core::{HSTRING, w},
};

/// Gives this process a console, if it has none: the one it was started from, or else one
/// of its own. A release build is a window program, which Windows gives no console; one
/// that runs without its window has nowhere else to say anything.
pub fn ensure_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetConsoleWindow};
    // SAFETY: these take no pointers; failing leaves the process as it was.
    unsafe {
        if GetConsoleWindow().is_invalid() && AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            let _ = AllocConsole();
        }
    }
}

/// Tells the player what went wrong, in a box of Windows: for when there is no window of
/// NosVibeBOT to say it in. Returns once the box is closed.
pub fn alert(text: &str) {
    // SAFETY: the strings live until the call returns.
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("NosVibeBOT"), MB_OK | MB_ICONERROR);
    }
}

/// Whether no other NosVibeBOT runs in this session of Windows. The first one holds a mutex
/// named for it from here until it exits; the others find it there.
pub fn first_instance() -> bool {
    // SAFETY: the name is a static string. The handle is never closed: the process holds
    // the mutex for as long as it runs, and Windows lets go of it as the process ends.
    let created = unsafe { CreateMutexW(None, false, w!(r"Local\NosVibeBOT.running")) };
    // SAFETY: takes nothing; answers for the call just made.
    created.is_ok() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

/// Whether the Microsoft Edge WebView2 Runtime is installed: the window is one of its
/// webviews. Windows 11 has it, and Windows Update brings it to Windows 10; a PC without it
/// installs it from Microsoft (`WEBVIEW2_DOWNLOAD`). Read where Microsoft says to read it:
/// the version EdgeUpdate keeps, for all users or for this one.
pub fn has_webview2() -> bool {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    const CLIENT: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let places: [(HKEY, String); 3] = [
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\WOW6432Node\{CLIENT}")),
        (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\{CLIENT}")),
        (HKEY_CURRENT_USER, format!(r"Software\{CLIENT}")),
    ];
    places.iter().any(|(root, key)| {
        let mut version = [0u16; 64];
        let mut size = size_of_val(&version) as u32;
        // SAFETY: the strings live until the call returns, and `size` is the size of `version` in bytes.
        let read = unsafe {
            RegGetValueW(
                *root,
                &HSTRING::from(key.as_str()),
                w!("pv"),
                RRF_RT_REG_SZ,
                None,
                Some(version.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if read.is_err() {
            return false;
        }
        // `size` counts the closing NUL, in bytes.
        let chars = (size as usize / 2).saturating_sub(1).min(version.len());
        let version = String::from_utf16_lossy(&version[..chars]);
        !version.is_empty() && version != "0.0.0.0"
    })
}

/// Where Microsoft's installer of the WebView2 Runtime is.
pub const WEBVIEW2_DOWNLOAD: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Whether this process runs as administrator.
pub fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle of this process is always valid, and `token` is a valid
    // place for the handle Windows answers with.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: `elevation` is as large as the size given, and `size` a valid place for the answer.
    let read = unsafe {
        GetTokenInformation(token, TokenElevation, Some((&raw mut elevation).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut size)
    };
    // SAFETY: the handle was opened above and is closed once, here.
    unsafe {
        let _ = CloseHandle(token);
    }
    read.is_ok() && elevation.TokenIsElevated != 0
}

/// Starts this program again as administrator, with the same arguments: Windows asks the
/// player (UAC), as it would for a program whose manifest required it. The window's
/// toolkit brings a manifest of its own, so NosVibeBOT's cannot say it.
pub fn relaunch_elevated() -> Result<()> {
    let exe = std::env::current_exe().context("cannot tell where NosVibeBOT is")?;
    let args: Vec<String> = std::env::args().skip(1).map(|arg| quote(&arg)).collect();
    let (exe, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args.join(" ")));
    // SAFETY: the strings live until the call returns.
    let started = unsafe { ShellExecuteW(None, w!("runas"), &exe, &args, None, SW_SHOWNORMAL) };
    // Anything above 32 is success; that is how this function has answered since Windows 3.
    if started.0 as usize <= 32 {
        bail!("NosVibeBOT needs to run as administrator to connect to the game, and Windows did not allow it");
    }
    Ok(())
}

/// An argument as the command line of a Windows program carries it.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                // Backslashes before a quote count double, and the quote needs one of its own.
                quoted.extend(std::iter::repeat_n('\\', backslashes + 1));
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        quoted.push(c);
    }
    // So do those before the quote that closes the argument.
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn arguments_survive_the_command_line() {
        assert_eq!(quote("--headless"), "--headless");
        assert_eq!(quote(""), "\"\"");
        assert_eq!(quote(r"C:\Program Files\x.dll"), r#""C:\Program Files\x.dll""#);
        assert_eq!(quote(r"C:\dir with space\"), r#""C:\dir with space\\""#);
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
    }
}
