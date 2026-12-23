//! The level chosen for each app, kept on disk.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("BetterMixer")
}

/// Written to a second file and swapped in, so a crash can't leave half a file.
pub fn write(path: &Path, map: &BTreeMap<String, f64>) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    let Ok(s) = serde_json::to_string_pretty(map) else { return false };
    std::fs::write(&tmp, s).and_then(|_| std::fs::rename(&tmp, path)).is_ok()
}

/// A program's path in lower case, without version numbers: some apps move to a
/// new folder with every update and should still be the same app.
pub fn app_key(path: &str) -> String {
    let mut out = String::new();
    let lower = path.to_lowercase();
    let mut rest = lower.as_str();
    while let Some(c) = rest.chars().next() {
        let run = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let number = rest[..run].trim_end_matches('.');
        if c.is_ascii_digit() && number.contains('.') {
            out.push('*');
            rest = &rest[number.len()..];
        } else {
            let n = if c.is_ascii_digit() { number.len() } else { c.len_utf8() };
            out.push_str(&rest[..n]);
            rest = &rest[n..];
        }
    }
    out
}

pub struct Levels {
    path: PathBuf,
    map: BTreeMap<String, f64>,
    changed: bool,
}

impl Levels {
    pub fn open(path: PathBuf) -> Levels {
        let map = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<BTreeMap<String, f64>>(&s).ok()).unwrap_or_default();
        let map = map.into_iter().map(|(k, v)| (app_key(&k), v)).collect();
        Levels { path, map, changed: false }
    }
    pub fn default_path() -> PathBuf {
        folder().join("levels.json")
    }
    pub fn get(&self, app: &str) -> Option<f64> {
        self.map.get(app).copied()
    }
    /// True when this needs saving. A drag makes many changes, so saving is separate.
    pub fn set(&mut self, app: &str, percent: f64) -> bool {
        let new = self.map.insert(app.to_string(), percent) != Some(percent);
        self.changed |= new;
        new
    }
    pub fn save(&mut self) {
        if std::mem::take(&mut self.changed) {
            write(&self.path, &self.map);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Levels, app_key};
    #[test]
    fn updates_keep_the_same_app() {
        assert_eq!(app_key(r"C:\Discord\phoenix-2.0.101652\Discord.exe"), r"c:\discord\phoenix-*\discord.exe");
        assert_eq!(app_key(r"C:\Discord\app-1.0.9\Discord.exe"), app_key(r"C:\Discord\app-1.0.10\Discord.exe"));
        assert_eq!(app_key(r"C:\Games2\Half-Life 2\hl2.exe"), r"c:\games2\half-life 2\hl2.exe");
    }
    #[test]
    fn survives_reopening() {
        let p = std::env::temp_dir().join(format!("bettermixer-test-{}.json", std::process::id()));
        let mut l = Levels::open(p.clone());
        assert!(l.set("a.exe", 0.05));
        assert!(!l.set("a.exe", 0.05));
        l.save();
        assert_eq!(Levels::open(p.clone()).get("a.exe"), Some(0.05));
        std::fs::write(&p, "{broken").unwrap();
        assert_eq!(Levels::open(p.clone()).get("a.exe"), None);
        let _ = std::fs::remove_file(p);
    }
}
