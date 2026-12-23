//! Answers the mixer add-on over a local pipe. One text line per request:
//!   GET <tab> label            ->  LEVEL <tab> percent <tab> note | NONE
//!   SET <tab> percent <tab> label  ->  LEVEL <tab> percent <tab> note | NONE
//! The note is "boost", "cannot boost" or empty.
use crate::levels::Levels;
use crate::matching;
use crate::sessions::{self, Session};
use crate::volume::{MAX, Volumes};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PWSTR, w};

/// The mixer's process on Windows 11 22H2 and 23H2.
const SHELL_PACKAGE: &str = "microsoft.windows.shellexperiencehost_cw5n1h2txyewy";
const CLIENTS: u32 = 4;
const MAX_LINE: u64 = 4096;
/// Stands for the PC's main volume in place of an app's label.
const MAIN: &str = "@main";
/// The Settings app tells us each row's process, as "@pid 1234".
const PID: &str = "@pid ";

fn percent(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|p| p.is_finite()).map(|p| p.clamp(0.0, MAX))
}

pub struct Shared {
    levels: Mutex<Levels>,
    pub volumes: Mutex<Volumes>,
    /// Goes up whenever Windows reports a new session or device.
    pub changes: AtomicU32,
    save: Sender<()>,
}

impl Shared {
    pub fn new(wake: Sender<()>) -> Arc<Shared> {
        let (save, asked) = channel();
        let shared = Arc::new(Shared {
            levels: Mutex::new(Levels::open(Levels::default_path())),
            volumes: Mutex::new(Volumes::new(wake)),
            changes: AtomicU32::new(0),
            save,
        });
        let saver = Arc::downgrade(&shared);
        std::thread::spawn(move || {
            // Waits for a drag to pause, then writes once.
            while asked.recv().is_ok() {
                while asked.recv_timeout(Duration::from_millis(300)).is_ok() {}
                let Some(s) = saver.upgrade() else { return };
                s.levels.lock().unwrap().save();
            }
        });
        shared
    }

    pub fn level(&self, app: &str) -> Option<f64> {
        self.levels.lock().unwrap().get(app)
    }

    pub fn remember(&self, app: &str, percent: f64) {
        if self.levels.lock().unwrap().set(app, percent) {
            let _ = self.save.send(());
        }
    }
}

unsafe fn sid_text(sid: PSID) -> Option<String> {
    unsafe {
        let mut p = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut p).ok()?;
        let s = p.to_string().ok();
        LocalFree(Some(HLOCAL(p.0 as _)));
        s
    }
}

/// Only this user and the Windows shell panel may connect.
fn access_rule() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let _close = OwnedHandle::from_raw_handle(token.0);
        let mut n = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut n);
        let mut buf = vec![0u64; (n as usize).div_ceil(8)];
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as _), n, &mut n).ok()?;
        let user = sid_text((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid)?;
        Some(format!("D:P(A;;GA;;;{user})(A;;GRGW;;;{})S:(ML;;NW;;;LW)", shell_sid()?))
    }
}

/// The identity Windows gives the panel's process.
pub fn shell_sid() -> Option<String> {
    unsafe {
        let package = DeriveAppContainerSidFromAppContainerName(&HSTRING::from(SHELL_PACKAGE)).ok()?;
        let text = sid_text(package);
        FreeSid(package);
        text
    }
}

pub struct Pipe(HANDLE);
unsafe impl Send for Pipe {}

impl Pipe {
    pub fn claim() -> Option<Pipe> {
        Pipe::open(FILE_FLAG_FIRST_PIPE_INSTANCE)
    }

    fn open(extra: FILE_FLAGS_AND_ATTRIBUTES) -> Option<Pipe> {
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            let rule = HSTRING::from(access_rule()?);
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, SDDL_REVISION_1, &mut sd, None).ok()?;
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            let h = CreateNamedPipeW(
                w!(r"\\.\pipe\bettermixer"),
                PIPE_ACCESS_DUPLEX | extra,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                CLIENTS,
                4096,
                4096,
                0,
                Some(&sa),
            );
            LocalFree(Some(HLOCAL(sd.0)));
            (!h.is_invalid()).then_some(Pipe(h))
        }
    }

    pub fn serve(self, shared: Arc<Shared>) {
        // The panel keeps its connection, so others need places of their own.
        for _ in 1..CLIENTS {
            let shared = shared.clone();
            if let Some(p) = Pipe::open(FILE_FLAGS_AND_ATTRIBUTES(0)) {
                std::thread::spawn(move || p.answer(shared));
            }
        }
        self.answer(shared)
    }

    fn answer(self, shared: Arc<Shared>) {
        sessions::init_com();
        let mut apps = Apps { shared, list: vec![], read: None, changes: 0 };
        loop {
            unsafe {
                if let Err(e) = ConnectNamedPipe(self.0, None)
                    && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
                {
                    std::thread::sleep(Duration::from_millis(200));
                    let _ = DisconnectNamedPipe(self.0);
                    continue;
                }
                let file = File::from_raw_handle(self.0.0);
                talk(&file, &mut apps);
                // The handle is reused for the next connection, so it must stay open.
                let _ = file.into_raw_handle();
                let _ = DisconnectNamedPipe(self.0);
            }
        }
    }
}

fn talk(file: &File, apps: &mut Apps) {
    let mut reader = BufReader::new(file);
    loop {
        let mut line = String::new();
        let n = std::io::Read::take(&mut reader, MAX_LINE).read_line(&mut line);
        if !matches!(n, Ok(n) if n > 0) || !line.ends_with('\n') {
            return;
        }
        let reply = match apps.answer(line.trim_end_matches(['\r', '\n'])) {
            Some((p, note)) => format!("LEVEL\t{p:.6}\t{note}\n"),
            None => "NONE\n".to_string(),
        };
        let mut out = file;
        if out.write_all(reply.as_bytes()).is_err() {
            return;
        }
    }
}

struct Apps {
    shared: Arc<Shared>,
    list: Vec<Session>,
    read: Option<Instant>,
    changes: u32,
}

impl Apps {
    fn answer(&mut self, line: &str) -> Option<(f64, &'static str)> {
        let (verb, rest) = line.split_once('\t')?;
        if rest == MAIN || rest.ends_with("\t@main") {
            let v = sessions::main_volume()?;
            return match (verb, rest.split_once('\t')) {
                ("GET", None) => sessions::main_percent(&v).map(|p| (p, "")),
                ("SET", Some((p, MAIN))) => sessions::set_main_percent(&v, percent(p)?.min(100.0)).map(|p| (p, "")),
                _ => None,
            };
        }
        // Listing apps is the slow part. New ones are announced, so between
        // announcements the list only goes stale through closed apps and titles.
        let changes = self.shared.changes.load(Relaxed);
        if changes != self.changes || self.read.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.changes = changes;
            self.list = sessions::scan();
            self.read = Some(Instant::now());
        }
        match verb {
            "GET" => {
                let app = self.find(rest)?;
                let note;
                {
                    let v = self.shared.volumes.lock().unwrap();
                    if let Some(p) = v.boosted(&app) {
                        return Some((p, "boost"));
                    }
                    note = if v.failed(&app) { "cannot boost" } else { "" };
                }
                let now = self.list.iter().find(|s| s.app == app)?.percent()?;
                let chosen = self.shared.level(&app);
                // Changed somewhere else since we set it: that is the new choice.
                if chosen.is_some_and(|p| (p - now).abs() > 0.004) {
                    self.shared.remember(&app, now);
                }
                Some((now, note))
            }
            "SET" => {
                let (number, label) = rest.split_once('\t')?;
                let percent = percent(number)?;
                let app = self.find(label)?;
                let now = self.shared.volumes.lock().unwrap().apply(&app, percent, &self.list);
                let Some(now) = now else {
                    self.read = None;
                    return None;
                };
                self.shared.remember(&app, now);
                Some((now, if now > 100.0 { "boost" } else { "" }))
            }
            _ => None,
        }
    }

    fn find(&self, label: &str) -> Option<String> {
        if let Some(pid) = label.strip_prefix(PID) {
            let pid: u32 = pid.parse().ok()?;
            let is = |s: &&Session| if pid == 0 { s.app == sessions::SYSTEM_SOUNDS } else { s.pid == pid };
            return self.list.iter().find(is).map(|s| s.app.clone());
        }
        matching::best(label, self.list.iter().map(|s| (s.app.as_str(), s.names.as_slice()))).map(str::to_string)
    }
}
