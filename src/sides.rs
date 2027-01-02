//! Works out which disk images are sides of one release, from their names.
use regex::Regex;
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::LazyLock};

const DISKS: [&str; 4] = ["d64", "d71", "d81", "g64"];

pub fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
pub fn is_tape(p: &Path) -> bool { ["t64", "tap"].contains(&extension(p).as_str()) }
pub fn is_cartridge(p: &Path) -> bool { extension(p) == "crt" }
pub fn is_disk(p: &Path) -> bool { DISKS.contains(&extension(p).as_str()) }

static MARKS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let side = r"(\d{1,2}[a-d]?|[a-h])";
    [format!(r"(?:side|disk|disc|image)[ _#\-]*{side}(?:[^a-z0-9]|$)"), format!(r"\({side}\)"), format!(r"[ _\-.]s?{side}$"), r"[a-z](\d{1,2}[a-d]?)$".into()]
        .iter().map(|r| Regex::new(r).unwrap()).collect()
});

/// The sides in order, or nothing if the release fits on one disk.
pub fn sides(files: &[PathBuf], title: &str) -> Vec<PathBuf> {
    // Files whose names differ only in the side mark belong together.
    type Side = (u32, String, PathBuf);
    let mut sets: HashMap<(PathBuf, String), Vec<Side>> = HashMap::new();
    for f in files.iter().filter(|f| is_disk(f)) {
        let stem = f.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let Some(m) = MARKS.iter().find_map(|r| r.captures(&stem)?.get(1)) else { continue };
        let rest = format!("{}*{}", &stem[..m.start()], &stem[m.end()..]);
        let number = m.as_str().trim_end_matches(|c: char| c.is_alphabetic()).parse().unwrap_or(0);
        let set = sets.entry((f.parent().unwrap_or(Path::new("")).into(), rest)).or_default();
        if !set.iter().any(|s| s.1 == m.as_str()) { set.push((number, m.as_str().into(), f.clone())) }
    }
    // Deeper folders are usually sources, so the shallowest set wins, then the one named most like the title.
    let best = sets.into_iter().filter(|(_, s)| s.len() > 1)
        .min_by_key(|((dir, rest), _)| (dir.components().count(), 1000 - likeness(title, rest), rest.clone()));
    let mut set = best.map(|b| b.1).unwrap_or_default();
    set.sort();
    set.into_iter().map(|s| s.2).collect()
}

/// 0 to 1000: how many letter pairs two names share.
fn likeness(a: &str, b: &str) -> usize {
    let pairs = |s: &str| {
        let c: Vec<char> = s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        c.windows(2).map(|w| (w[0], w[1])).collect::<HashSet<_>>()
    };
    let (a, b) = (pairs(a), pairs(b));
    2000 * a.intersection(&b).count() / (a.len() + b.len()).max(1)
}
