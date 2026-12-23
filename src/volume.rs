//! Applies a level to an app: Windows' own volume up to 100%, a boost above it.
use crate::engine::{End, Engine, LOW, Watched};
use crate::sessions::{self, SYSTEM_SOUNDS, Session};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

pub const MAX: f64 = 300.0;

/// Apps turned down for a boost, with the level to give back. Kept on disk so a
/// crash can't leave an app nearly silent.
pub struct Marks {
    path: PathBuf,
    map: BTreeMap<String, f64>,
}

impl Marks {
    pub fn open(path: &Path) -> Marks {
        let map = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Marks { path: path.to_path_buf(), map }
    }
    pub fn default_path() -> PathBuf {
        crate::levels::folder().join("boosted.json")
    }
    fn save(&self) -> bool {
        crate::levels::write(&self.path, &self.map)
    }
    fn add(&mut self, app: &str, old: f64) -> bool {
        if self.map.contains_key(app) {
            return true;
        }
        self.map.insert(app.to_string(), old);
        self.save()
    }
    fn remove(&mut self, app: &str) -> Option<f64> {
        let old = self.map.remove(app);
        if old.is_some() {
            self.save();
        }
        old
    }
}

/// Gives marked apps their old level back. Only touches sessions still at the
/// boost level, so a level someone chose is never "repaired". Apps that aren't
/// open keep their mark for next time.
pub fn restore(marks: &mut Marks, list: &[Session], skip: impl Fn(&str) -> bool) {
    let apps: Vec<(String, f64)> = marks.map.iter().map(|(a, p)| (a.clone(), *p)).collect();
    for (app, old) in apps.into_iter().filter(|(a, _)| !skip(a)) {
        let mut open = false;
        for s in list.iter().filter(|s| s.app == app) {
            open = true;
            if at_low(s) {
                s.set_percent(old);
            }
        }
        if open {
            marks.remove(&app);
        }
    }
}

fn at_low(s: &Session) -> bool {
    s.percent().is_some_and(|p| (p - LOW as f64 * 100.0).abs() < 0.001)
}

struct Boost {
    percent: f64,
    engines: HashMap<u32, Engine>,
    /// The sessions the engines were set up for.
    sessions: Vec<String>,
}

pub struct Volumes {
    marks: Marks,
    boosts: HashMap<String, Boost>,
    failed: HashSet<String>,
    wake: Sender<()>,
    guard: Option<std::process::Child>,
}

impl Volumes {
    pub fn new(wake: Sender<()>) -> Volumes {
        let marks = Marks::open(&Marks::default_path());
        Volumes { marks, boosts: HashMap::new(), failed: HashSet::new(), wake, guard: None }
    }
    pub fn restore(&mut self, list: &[Session], skip: impl Fn(&str) -> bool) {
        restore(&mut self.marks, list, skip);
    }
    pub fn boosted(&self, app: &str) -> Option<f64> {
        self.boosts.get(app).map(|b| b.percent)
    }
    /// True after a boost was given up because the app's sound can't be captured.
    pub fn failed(&self, app: &str) -> bool {
        self.failed.contains(app)
    }

    /// Returns the level now in effect.
    pub fn apply(&mut self, app: &str, percent: f64, list: &[Session]) -> Option<f64> {
        let mine: Vec<&Session> = list.iter().filter(|s| s.app == app).collect();
        if mine.is_empty() {
            return None;
        }
        if percent > 100.0 && app != SYSTEM_SOUNDS {
            self.failed.remove(app);
            return Some(self.boost(app, percent, &mine));
        }
        let percent = percent.min(100.0);
        // Dropping the engines first means the two copies never play together.
        self.boosts.remove(app);
        let any = mine.iter().fold(false, |any, s| s.set_percent(percent) | any);
        self.marks.remove(app);
        any.then_some(percent)
    }

    fn boost(&mut self, app: &str, percent: f64, mine: &[&Session]) -> f64 {
        // A drag only moves the level. Nothing needs setting up again.
        if let Some(b) = self.boosts.get_mut(app)
            && b.sessions.iter().eq(mine.iter().map(|s| &s.instance))
            && b.engines.values().all(|e| e.ended().is_none())
        {
            b.percent = percent;
            b.engines.values().for_each(|e| e.set_percent(percent));
            return percent;
        }
        if !self.boosts.contains_key(app) {
            let old = mine.iter().find(|s| !at_low(s)).and_then(|s| s.percent()).unwrap_or(100.0);
            // Nothing is turned down unless the way back is safely written.
            if !self.marks.add(app, old) || !self.guarded() {
                self.marks.remove(app);
                return old;
            }
        }
        let b = self.boosts.entry(app.to_string()).or_insert_with(|| Boost { percent, engines: HashMap::new(), sessions: vec![] });
        b.percent = percent;
        b.sessions = mine.iter().map(|s| s.instance.clone()).collect();
        for s in mine {
            s.set_percent(LOW as f64 * 100.0);
        }
        // Capturing a program includes its children, so a child is never captured twice.
        let pids: HashSet<u32> = mine.iter().map(|s| s.pid).collect();
        let parents = sessions::parents();
        let tops: HashSet<u32> = pids.iter().copied().filter(|p| !sessions::has_ancestor(*p, &pids, &parents)).collect();
        b.engines.retain(|p, e| tops.contains(p) && e.ended().is_none());
        for pid in tops {
            let own: Vec<&&Session> = mine
                .iter()
                .filter(|s| s.pid == pid || sessions::has_ancestor(s.pid, &HashSet::from([pid]), &parents))
                .collect();
            let Some(device) = own.iter().find(|s| s.active).or(own.first()).map(|s| s.device.clone()) else { continue };
            if b.engines.get(&pid).is_some_and(|e| e.device != device && own.iter().any(|s| s.active)) {
                b.engines.remove(&pid);
            }
            let wake = self.wake.clone();
            let e = b.engines.entry(pid).or_insert_with(|| {
                Engine::start(pid, device, percent, move || {
                    let _ = wake.send(());
                })
            });
            e.set_percent(percent);
            e.watch(own.iter().map(|s| Watched(s.volume.clone(), s.meter.clone())).collect());
        }
        percent
    }

    /// Clears up boosts that ended by themselves. Returns apps whose level
    /// changed, with the level they have now.
    pub fn tidy(&mut self, list: &[Session]) -> Vec<(String, f64)> {
        let ended: Vec<(String, End)> = self
            .boosts
            .iter()
            .filter_map(|(a, b)| b.engines.values().find_map(|e| e.ended()).map(|e| (a.clone(), e)))
            .collect();
        let mut changed = vec![];
        for (app, end) in ended {
            let open = list.iter().any(|s| s.app == app);
            match end {
                End::Overridden => {
                    let own = list.iter().filter(|s| s.app == app && !at_low(s)).find_map(|s| s.percent());
                    let level = own.unwrap_or(100.0);
                    self.apply(&app, level, list);
                    changed.push((app, level));
                }
                End::Silent => {
                    self.apply(&app, 100.0, list);
                    self.failed.insert(app.clone());
                    changed.push((app, 100.0));
                }
                // Closed: keep the mark and the chosen level for when it reopens.
                End::Gone if !open => {
                    self.boosts.remove(&app);
                }
                // One of several programs closed, or the output changed: set up again.
                End::Gone => {
                    let p = self.boosts[&app].percent;
                    self.apply(&app, p, list);
                }
            }
        }
        changed
    }

    /// A second, tiny process that puts volumes back if this one dies.
    fn guarded(&mut self) -> bool {
        if self.guard.as_mut().is_some_and(|g| matches!(g.try_wait(), Ok(None))) {
            return true;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        self.guard = std::process::Command::new(exe).args(["--guard", &std::process::id().to_string()]).spawn().ok();
        self.guard.is_some()
    }
}

/// Runs in the guard process.
pub fn guard(pid: u32) {
    use windows::Win32::System::Threading::*;
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, INFINITE);
        }
    }
    sessions::init_com();
    restore(&mut Marks::open(&Marks::default_path()), &sessions::scan(), |_| false);
}
