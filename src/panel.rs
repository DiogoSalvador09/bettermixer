//! Loads the add-on into the Windows panel that hosts the mixer, and again
//! whenever that panel restarts.
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_NOT_FOUND, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HRESULT, HSTRING, PCWSTR, s, w};

/// The mixer and quick settings.
const PANEL: &str = "ShellExperienceHost.exe";
/// The volume mixer page in Settings.
const SETTINGS: &str = "SystemSettings.exe";
pub const ADDON: &str = "bettermixer_addon.dll";
/// Same value as addon/ids.h.
const CLSID: GUID = GUID::from_u128(0x6b0f3c52_8e0b_4c57_9a41_2d1e7f5a9c10);

type Init = unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, GUID, PCWSTR) -> HRESULT;

fn text(raw: &[u16]) -> String {
    String::from_utf16_lossy(raw.split(|c| *c == 0).next().unwrap_or_default())
}

fn host_pid(exe: &str) -> Option<u32> {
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
            if text(&e.szExeFile).eq_ignore_ascii_case(exe) && session(e.th32ProcessID) == mine {
                found = Some(e.th32ProcessID);
                break;
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Whether the add-on is truly working in the panel. A load can report success
/// and still be dropped if the panel was only just starting, so ask the add-on.
fn attached(signal: &HSTRING) -> bool {
    unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, signal) }.map(|h| unsafe { CloseHandle(h) }).is_ok()
}

static OPENED: Mutex<Vec<Sender<()>>> = Mutex::new(vec![]);

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut class = [0u16; 64];
    unsafe { GetClassNameW(window, &mut class) };
    // Windows' own panels, and Settings and Store apps.
    if matches!(text(&class).as_str(), "Windows.UI.Core.CoreWindow" | "ApplicationFrameWindow") {
        for tx in OPENED.lock().unwrap().iter() {
            let _ = tx.send(());
        }
    }
}

/// Decides how often to look for the panel: often just after it may have been
/// opened, otherwise rarely, so waiting costs next to nothing.
struct Pace {
    opened: Receiver<()>,
    since: Instant,
    quick: Duration,
}

impl Pace {
    fn new(quick: Duration) -> Self {
        let (tx, opened) = channel();
        OPENED.lock().unwrap().push(tx);
        Self { opened, since: Instant::now(), quick }
    }

    fn wait(&mut self) {
        let recent = self.since.elapsed() < Duration::from_secs(4);
        let time = if recent { self.quick } else { Duration::from_secs(5) };
        if self.opened.recv_timeout(time).is_ok() {
            self.since = Instant::now();
            while self.opened.try_recv().is_ok() {}
        }
    }
}

/// Keeps loading until the add-on answers. False if the panel closed first.
fn attach(init: Init, pid: u32, host: HANDLE, dll: &HSTRING, signal: &HSTRING, pace: &mut Pace) -> bool {
    loop {
        if attached(signal) {
            return true;
        }
        // While the panel sleeps this fails, and works once it is opened.
        if load(init, pid, dll) {
            for _ in 0..15 {
                std::thread::sleep(Duration::from_millis(20));
                if attached(signal) {
                    return true;
                }
            }
        }
        pace.wait();
        if unsafe { WaitForSingleObject(host, 0) } == WAIT_OBJECT_0 {
            return false;
        }
    }
}

fn load(init: Init, pid: u32, dll: &HSTRING) -> bool {
    // Each program watching a panel needs its own connection number.
    for i in 1..=10 {
        let name = HSTRING::from(format!("VisualDiagConnection{i}"));
        let hr = unsafe { init(PCWSTR(name.as_ptr()), pid, PCWSTR::null(), PCWSTR(dll.as_ptr()), CLSID, PCWSTR::null()) };
        if hr != ERROR_NOT_FOUND.to_hresult() {
            return hr.is_ok();
        }
    }
    false
}

/// A program that ended by crashing, not by being closed.
fn crashed(host: HANDLE) -> bool {
    let mut code = 0;
    unsafe { GetExitCodeProcess(host, &mut code) }.is_ok() && code >> 28 == 0xC
}

pub fn keep_loaded() {
    crate::sessions::init_com();
    let Some(dll) = std::env::current_exe().ok().map(|p| p.with_file_name(ADDON)).filter(|p| p.exists()) else {
        return;
    };
    let Some(sid) = crate::server::shell_sid() else { return };
    let init: Init = unsafe {
        let Ok(xaml) = LoadLibraryExW(w!("Windows.UI.Xaml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let Some(f) = GetProcAddress(xaml, s!("InitializeXamlDiagnosticsEx")) else { return };
        std::mem::transmute(f)
    };
    let dll = HSTRING::from(dll.as_os_str());
    let copy = dll.clone();
    std::thread::spawn(move || {
        crate::sessions::init_com();
        watch(SETTINGS, init, &copy, |pid| format!("bettermixer-attached-{pid}"));
    });
    std::thread::spawn(move || {
        crate::sessions::init_com();
        watch(PANEL, init, &dll, |_| format!(r"AppContainerNamedObjects\{sid}\bettermixer-attached"));
    });
    unsafe {
        let event = EVENT_SYSTEM_FOREGROUND;
        SetWinEventHook(event, event, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
    }
}

fn watch(exe: &str, init: Init, dll: &HSTRING, signal: impl Fn(u32) -> String) {
    // Test builds can look faster, to load as early as possible.
    let fast = cfg!(debug_assertions) && std::env::var_os("BETTERMIXER_EARLY").is_some();
    let mut pace = Pace::new(Duration::from_millis(if fast { 10 } else { 100 }));
    let mut crashes = 0;
    // Three quick crashes in a row and we stop: a working panel matters more.
    while crashes < 3 {
        let host = host_pid(exe).and_then(|pid| {
            let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
            unsafe { OpenProcess(access, false, pid) }.ok().map(|h| (pid, h))
        });
        let Some((pid, host)) = host else {
            pace.wait();
            continue;
        };
        let start = Instant::now();
        let worked = attach(init, pid, host, dll, &HSTRING::from(signal(pid)), &mut pace);
        unsafe { WaitForSingleObject(host, INFINITE) };
        let quick = worked && crashed(host) && start.elapsed() < Duration::from_secs(15);
        crashes = if quick { crashes + 1 } else { 0 };
        let _ = unsafe { CloseHandle(host) };
    }
}
