//! Loads the add-on into the Windows panel that hosts the mixer, and again
//! whenever that panel restarts.
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_NOT_FOUND};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::core::{GUID, HRESULT, HSTRING, PCWSTR, s, w};

const HOST: &str = "ShellExperienceHost.exe";
const ADDON: &str = "past100_addon.dll";
/// Same value as addon/ids.h.
const CLSID: GUID = GUID::from_u128(0x6b0f3c52_8e0b_4c57_9a41_2d1e7f5a9c10);

type Init = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;

fn text(raw: &[u16]) -> String {
    String::from_utf16_lossy(raw.split(|c| *c == 0).next().unwrap_or_default())
}

fn host_pid() -> Option<u32> {
    unsafe {
        let session = |pid| {
            let mut s = 0;
            ProcessIdToSessionId(pid, &mut s).ok().map(|_| s)
        };
        let mine = session(GetCurrentProcessId());
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            if text(&e.szExeFile).eq_ignore_ascii_case(HOST) && session(e.th32ProcessID) == mine {
                found = Some(e.th32ProcessID);
                break;
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn already_loaded(pid: u32) -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid) else { return false };
        let mut e = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Module32FirstW(snap, &mut e).is_ok();
        while more && !found {
            found = text(&e.szModule).eq_ignore_ascii_case(ADDON);
            more = Module32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn load(init: Init, pid: u32, dll: &HSTRING) -> bool {
    // Each program watching a panel needs its own connection number.
    for i in 1..=50 {
        let name = HSTRING::from(format!("VisualDiagConnection{i}"));
        let hr = unsafe { init(PCWSTR(name.as_ptr()), pid, PCWSTR::null(), PCWSTR(dll.as_ptr()), CLSID, PCWSTR::null()) };
        if hr != ERROR_NOT_FOUND.to_hresult() {
            return hr.is_ok();
        }
    }
    false
}

pub fn keep_loaded() {
    crate::sessions::init_com();
    let Some(dll) = std::env::current_exe().ok().map(|p| p.with_file_name(ADDON)).filter(|p| p.exists()) else {
        return;
    };
    let dll = HSTRING::from(dll.as_os_str());
    let init: Init = unsafe {
        let Ok(xaml) = LoadLibraryExW(w!("Windows.UI.Xaml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let Some(f) = GetProcAddress(xaml, s!("InitializeXamlDiagnosticsEx")) else { return };
        std::mem::transmute(f)
    };
    let mut quick_deaths = 0;
    // Three quick crashes in a row and we stop: a working panel matters more.
    while quick_deaths < 3 {
        let ready = host_pid().and_then(|pid| unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            if already_loaded(pid) || load(init, pid, &dll) {
                return Some(h);
            }
            let _ = CloseHandle(h);
            None
        });
        let Some(host) = ready else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let start = Instant::now();
        unsafe {
            WaitForSingleObject(host, INFINITE);
            let _ = CloseHandle(host);
        }
        quick_deaths = if start.elapsed() < Duration::from_secs(15) { quick_deaths + 1 } else { 0 };
        std::thread::sleep(Duration::from_secs(1));
    }
}
