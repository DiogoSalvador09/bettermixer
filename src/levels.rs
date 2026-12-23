//! The level chosen for each app, kept on disk.
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct Levels {
    path: PathBuf,
    map: BTreeMap<String, f64>,
    changed: bool,
}

impl Levels {
    pub fn open(path: PathBuf) -> Levels {
        let map = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Levels { path, map, changed: false }
    }
    pub fn default_path() -> PathBuf {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("BetterMixer").join("levels.json")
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
    /// Written to a second file and swapped in, so a crash can't leave half a file.
    pub fn save(&mut self) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("json.tmp");
        if let Ok(s) = serde_json::to_string_pretty(&self.map) {
            let _ = std::fs::write(&tmp, s).and_then(|_| std::fs::rename(&tmp, &self.path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Levels;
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
