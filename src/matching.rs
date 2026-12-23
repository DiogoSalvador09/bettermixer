//! Works out which app a mixer row belongs to from the row's label.

/// `label` is what Windows shows, such as "Brave Browser (Mute app)". Each app
/// has several possible names. The longest name found in the label wins. If two
/// different apps fit equally well the answer is None, because changing the
/// wrong app is worse than leaving the normal slider in place.
pub fn best<'a>(label: &str, apps: impl Iterator<Item = (&'a str, &'a [String])>) -> Option<&'a str> {
    let label = label.to_lowercase();
    let mut found: Option<(usize, &str)> = None;
    let mut tie = false;
    for (key, names) in apps {
        let score = names
            .iter()
            .map(|n| n.trim().to_lowercase())
            .filter(|n| n.chars().count() >= 2 && label.contains(n.as_str()))
            .map(|n| n.chars().count())
            .max();
        let Some(score) = score else { continue };
        match found {
            Some((s, k)) if s == score && k != key => tie = true,
            Some((s, _)) if s >= score => {}
            _ => {
                found = Some((score, key));
                tie = false;
            }
        }
    }
    if tie { None } else { found.map(|f| f.1) }
}

#[cfg(test)]
mod tests {
    use super::best;

    fn pick(label: &str, apps: &[(&str, &[&str])]) -> Option<String> {
        let owned: Vec<(String, Vec<String>)> =
            apps.iter().map(|(k, n)| (k.to_string(), n.iter().map(|s| s.to_string()).collect())).collect();
        best(label, owned.iter().map(|(k, n)| (k.as_str(), n.as_slice()))).map(str::to_string)
    }

    const STEAM: &[(&str, &[&str])] =
        &[("steam.exe", &["Steam", "steam"]), ("helper.exe", &["Steam Client WebHelper", "steamwebhelper"])];

    #[test]
    fn longest_name_wins() {
        assert_eq!(pick("Steam Client WebHelper (Mute app)", STEAM).as_deref(), Some("helper.exe"));
        assert_eq!(pick("Steam (Mute app)", STEAM).as_deref(), Some("steam.exe"));
    }
    #[test]
    fn window_titles_and_case() {
        let apps: &[(&str, &[&str])] = &[("discord.exe", &["Discord", "room - Discord"]), ("s", &["System Sounds"])];
        assert_eq!(pick("other room - Discord (Mute app)", apps).as_deref(), Some("discord.exe"));
        assert_eq!(pick("System sounds (Mute app)", apps).as_deref(), Some("s"));
    }
    #[test]
    fn unsure_means_none() {
        let apps: &[(&str, &[&str])] = &[("a\\game.exe", &["Game"]), ("b\\game.exe", &["Game"])];
        assert_eq!(pick("Game (Mute app)", apps), None);
        assert_eq!(pick("Something else", apps), None);
        assert_eq!(pick("x", &[("a", &["", "x"])]), None);
    }
}
