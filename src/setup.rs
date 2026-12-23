//! What people see: the hello on first start, a way to turn it off, and clear
//! messages when it can't work.
use crate::{levels, panel};
use std::os::windows::process::CommandExt;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("BetterMixer");

/// The sound tests run without the mixer, and must not change this PC's setup.
fn testing() -> bool {
    std::env::var_os("BETTERMIXER_TEST").is_some()
}

fn say(text: &str, kind: MESSAGEBOX_STYLE) -> bool {
    unsafe { MessageBoxW(None, &HSTRING::from(text), NAME, kind | MB_SETFOREGROUND) == IDYES }
}

fn read(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let r = unsafe { RegGetValueW(root, key, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)) };
    r.is_ok().then(|| String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
}

fn set_start_with_windows(on: bool) {
    unsafe {
        if !on {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        } else if let Ok(exe) = std::env::current_exe() {
            let line = HSTRING::from(format!("\"{}\"", exe.display()));
            let size = (line.len() as u32 + 1) * 2;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr() as _), size);
        }
    }
}

/// Whether the mixer can be changed on this PC. Says why if not.
pub fn check() -> bool {
    if testing() {
        return true;
    }
    let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let build: u32 = read(HKEY_LOCAL_MACHINE, key, w!("CurrentBuildNumber")).and_then(|b| b.parse().ok()).unwrap_or(0);
    if !(22621..26100).contains(&build) {
        say(
            &format!(
                "BetterMixer doesn't work on this version of Windows yet.\n\nIt needs Windows 11 version 23H2. \
                 This PC has build {build}. Nothing was changed."
            ),
            MB_ICONINFORMATION,
        );
        return false;
    }
    let Some(addon) = std::env::current_exe().ok().map(|p| p.with_file_name(panel::ADDON)).filter(|p| p.exists()) else {
        say(
            "The file bettermixer_addon.dll is missing.\n\nIf you opened BetterMixer from inside the zip, \
             extract the whole zip to a folder first and start it from there.",
            MB_ICONWARNING,
        );
        return false;
    };
    // The Windows panel runs in an app container, which needs read access to
    // the add-on. Unzipping doesn't keep that permission.
    let tool = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()) + r"\System32\icacls.exe";
    let _ = std::process::Command::new(tool)
        .arg(addon)
        .args(["/grant", "*S-1-15-2-1:(RX)", "*S-1-15-2-2:(RX)"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status();
    true
}

/// Starts with Windows from now on, and the first time says so. Always on
/// matters: a boosted app is nearly silent until BetterMixer runs.
pub fn welcome() {
    if testing() {
        return;
    }
    // Written on every start, so it follows the program to a new folder.
    set_start_with_windows(true);
    let mark = levels::folder().join("welcomed");
    if mark.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(levels::folder()).and_then(|_| std::fs::write(&mark, ""));
    say(
        "BetterMixer is on, and starts with Windows from now on.\n\nPress Win + Ctrl + V and scroll down to your \
         apps to use it.\n\nKeep this folder where it is. To turn BetterMixer off, open it again.",
        MB_ICONINFORMATION,
    );
}

/// Opened while it already runs.
pub fn offer_to_stop() {
    if !say("BetterMixer is already running.\n\nTurn it off? It stays off until you open it again.", MB_YESNO | MB_ICONQUESTION) {
        return;
    }
    set_start_with_windows(false);
    unsafe {
        let access = (GENERIC_READ | GENERIC_WRITE).0;
        let pipe = CreateFileW(w!(r"\\.\pipe\bettermixer"), access, FILE_SHARE_NONE, None, OPEN_EXISTING, Default::default(), None);
        let Ok(pipe) = pipe else { return };
        let mut pid = 0;
        let found = GetNamedPipeServerProcessId(pipe, &mut pid);
        let _ = CloseHandle(pipe);
        // Its guard process gives boosted apps their volume back.
        if found.is_ok()
            && let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid)
        {
            let _ = TerminateProcess(p, 0);
            let _ = CloseHandle(p);
        }
    }
}
