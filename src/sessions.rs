//! Windows audio sessions: listing them, naming them, setting their volume.
use crate::server::Shared;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Ref, Result, implement, w};

pub const SYSTEM_SOUNDS: &str = "system-sounds";

pub struct Session {
    /// The program's path, as made by `levels::app_key`. All its sessions share one level.
    pub app: String,
    pub names: Vec<String>,
    pub pid: u32,
    pub device: String,
    pub active: bool,
    pub volume: ISimpleAudioVolume,
    pub meter: Option<IAudioMeterInformation>,
    pub instance: String,
}

impl Session {
    pub fn percent(&self) -> Option<f64> {
        unsafe { self.volume.GetMasterVolume() }.ok().map(|v| v as f64 * 100.0)
    }
    pub fn set_percent(&self, p: f64) -> bool {
        unsafe { self.volume.SetMasterVolume((p / 100.0).clamp(0.0, 1.0) as f32, std::ptr::null()) }.is_ok()
    }
}

pub fn init_com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

unsafe fn take(p: Result<PWSTR>) -> String {
    let Ok(p) = p else { return String::new() };
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn exe_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok().map(|_| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// The program's own description, such as "Brave Browser". Read from disk once.
fn description(exe: &str) -> Option<String> {
    static KNOWN: Mutex<BTreeMap<String, Option<String>>> = Mutex::new(BTreeMap::new());
    KNOWN.lock().unwrap().entry(exe.to_string()).or_insert_with(|| read_description(exe)).clone()
}

fn read_description(exe: &str) -> Option<String> {
    unsafe {
        let path = HSTRING::from(exe);
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr() as _).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(data.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut n).as_bool() || n < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(p as *const u16, 2);
        let key = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", t[0], t[1]));
        if !VerQueryValueW(data.as_ptr() as _, &key, &mut p, &mut n).as_bool() || n == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize));
        Some(s.trim_end_matches('\0').trim().to_string())
    }
}

/// Titles of visible windows, by process.
fn window_titles() -> HashMap<u32, Vec<String>> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let mut buf = [0u16; 512];
                let n = GetWindowTextW(h, &mut buf);
                if n > 0 {
                    let mut pid = 0;
                    GetWindowThreadProcessId(h, Some(&mut pid));
                    let map = &mut *(l.0 as *mut HashMap<u32, Vec<String>>);
                    map.entry(pid).or_default().push(String::from_utf16_lossy(&buf[..n as usize]));
                }
            }
        }
        true.into()
    }
    let mut map = HashMap::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut map as *mut _ as isize)) };
    map
}

fn devices(en: &IMMDeviceEnumerator) -> Vec<IMMDevice> {
    unsafe {
        let Ok(c) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return vec![] };
        (0..c.GetCount().unwrap_or(0)).filter_map(|i| c.Item(i).ok()).collect()
    }
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()
}

fn list(manager: &IAudioSessionManager2) -> Vec<(IAudioSessionControl2, ISimpleAudioVolume)> {
    unsafe {
        let Ok(e) = manager.GetSessionEnumerator() else { return vec![] };
        (0..e.GetCount().unwrap_or(0))
            .filter_map(|i| {
                let c = e.GetSession(i).ok()?;
                Some((c.cast().ok()?, c.cast().ok()?))
            })
            .collect()
    }
}

fn endpoint_volume(d: &IMMDevice) -> Option<IAudioEndpointVolume> {
    unsafe { d.Activate(CLSCTX_ALL, None) }.ok()
}

/// The PC's main volume. Windows remembers this one itself.
pub fn main_volume() -> Option<IAudioEndpointVolume> {
    endpoint_volume(&unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eMultimedia) }.ok()?)
}

pub fn main_percent(v: &IAudioEndpointVolume) -> Option<f64> {
    unsafe { v.GetMasterVolumeLevelScalar() }.ok().map(|v| v as f64 * 100.0)
}

/// Returns the level the sound card really took, which can be coarser.
pub fn set_main_percent(v: &IAudioEndpointVolume, p: f64) -> Option<f64> {
    unsafe { v.SetMasterVolumeLevelScalar((p / 100.0) as f32, std::ptr::null()) }.ok()?;
    main_percent(v)
}

/// Every app session on every active output.
pub fn scan() -> Vec<Session> {
    let Some(en) = enumerator() else { return vec![] };
    let mut titles: HashMap<String, Vec<String>> = HashMap::new();
    for (pid, t) in window_titles() {
        if let Some(exe) = exe_of(pid) {
            titles.entry(exe.to_lowercase()).or_default().extend(t);
        }
    }
    let mut out = Vec::new();
    for d in devices(&en) {
        let device = unsafe { take(d.GetId()) };
        let Ok(m) = (unsafe { d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else { continue };
        for (c, volume) in list(&m) {
            unsafe {
                let mut names = Vec::new();
                let mut shown = take(c.GetDisplayName());
                if shown.starts_with('@') {
                    let mut buf = [0u16; 512];
                    shown = match SHLoadIndirectString(&HSTRING::from(&shown), &mut buf, None) {
                        Ok(_) => PCWSTR(buf.as_ptr()).to_string().unwrap_or_default(),
                        Err(_) => String::new(),
                    };
                }
                names.push(shown);
                let pid = c.GetProcessId().unwrap_or(0);
                let app = if c.IsSystemSoundsSession().0 == 0 {
                    SYSTEM_SOUNDS.to_string()
                } else {
                    let Some(exe) = exe_of(pid) else { continue };
                    names.extend(description(&exe));
                    let file = std::path::Path::new(&exe);
                    names.extend(file.file_stem().map(|s| s.to_string_lossy().to_string()));
                    let key = exe.to_lowercase();
                    names.extend(titles.get(&key).into_iter().flatten().cloned());
                    crate::levels::app_key(&exe)
                };
                names.retain(|n| !n.is_empty());
                out.push(Session {
                    app,
                    names,
                    pid,
                    device: device.clone(),
                    active: c.GetState().is_ok_and(|s| s == AudioSessionStateActive),
                    meter: volume.cast().ok(),
                    volume,
                    instance: take(c.GetSessionInstanceIdentifier()),
                });
            }
        }
    }
    out
}

/// Each running program's parent.
pub fn parents() -> HashMap<u32, u32> {
    let mut map = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return map };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            map.insert(e.th32ProcessID, e.th32ParentProcessID);
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    map
}

pub fn has_ancestor(pid: u32, among: &HashSet<u32>, parents: &HashMap<u32, u32>) -> bool {
    let mut p = pid;
    // Bounded, because reused process numbers can form a loop.
    for _ in 0..32 {
        match parents.get(&p) {
            Some(&up) if up != p && up != 0 => p = up,
            _ => return false,
        }
        if among.contains(&p) && p != pid {
            return true;
        }
    }
    false
}

// ------------------------------------------- reapplying remembered levels ---

#[implement(IAudioSessionNotification)]
struct NewSession(Sender<()>);
impl IAudioSessionNotification_Impl for NewSession_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceChange(Sender<()>);
#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for DeviceChange_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Gives every newly opened app its remembered level. Sleeps until Windows
/// reports a new session or device, so it costs nothing while idle.
pub fn watch(shared: Arc<Shared>, tx: Sender<()>, rx: Receiver<()>) {
    init_com();
    let Some(en) = enumerator() else { return };
    let device_events: IMMNotificationClient = DeviceChange(tx.clone()).into();
    let _ = unsafe { en.RegisterEndpointNotificationCallback(&device_events) };
    let session_events: IAudioSessionNotification = NewSession(tx).into();
    let mut managers: HashMap<String, IAudioSessionManager2> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    loop {
        let mut present = HashSet::new();
        for d in devices(&en) {
            let id = unsafe { take(d.GetId()) };
            present.insert(id.clone());
            if managers.contains_key(&id) {
                continue;
            }
            unsafe {
                if let Ok(m) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                    && m.RegisterSessionNotification(&session_events).is_ok()
                {
                    // Windows only starts reporting after the list was read once.
                    let _ = list(&m);
                    managers.insert(id, m);
                }
            }
        }
        managers.retain(|id, _| present.contains(id));
        shared.changes.fetch_add(1, Relaxed);
        let now = scan();
        {
            let mut volumes = shared.volumes.lock().unwrap();
            for (app, level) in volumes.tidy(&now) {
                shared.remember(&app, level);
            }
            // Left turned down by a crash and not meant to be boosted again.
            volumes.restore(&now, |app| shared.level(app).is_some_and(|p| p > 100.0));
            let new: BTreeSet<&str> = now.iter().filter(|s| !seen.contains(&s.instance)).map(|s| s.app.as_str()).collect();
            for app in new {
                if let Some(p) = shared.level(app) {
                    volumes.apply(app, p, &now);
                }
            }
        }
        seen = now.into_iter().map(|s| s.instance).collect();
        if rx.recv().is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
        while rx.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Dips each real output for a moment. Run with: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn main_volume_below_one_percent() {
        init_com();
        for d in devices(&enumerator().unwrap()) {
            let v = endpoint_volume(&d).unwrap();
            let before = unsafe { v.GetMasterVolumeLevelScalar() }.unwrap();
            let got = [0.5, 0.1, 0.01].map(|p| {
                let r = set_main_percent(&v, p);
                (p, r, unsafe { v.GetMasterVolumeLevel() }.ok())
            });
            unsafe { v.SetMasterVolumeLevelScalar(before, std::ptr::null()) }.unwrap();
            let after = unsafe { v.GetMasterVolumeLevelScalar() }.unwrap();
            println!("was {before}, now {after}; asked/got/dB {got:?}");
            assert!((before - after).abs() < 0.005);
        }
    }
}
