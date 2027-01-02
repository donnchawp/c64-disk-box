//! VICE writes to the disks it runs, so it gets a temporary copy. A copy is kept only if something was saved on it.
use crate::{model::Release, place::Place, sides::extension, store::Store};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, time::SystemTime};

/// What VICE can write to.
const WRITABLE: [&str; 7] = ["d64", "d71", "d81", "g64", "tap", "t64", "crt"];
/// Kept disks, by release and file.
const KEPT: &str = "saved disk";
/// Copies that VICE has, or had when the app last closed.
const OUT: &str = "disk in use";

pub struct Ready {
    pub disks: Vec<PathBuf>,
    /// Assembly64 has a newer version of a disk with saves on it, so it was started afresh.
    pub set_aside: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Kept { /** Inside the saves folder. */ file: PathBuf, /** The library disk it started from. */ from: String }
#[derive(Clone, Serialize, Deserialize)]
struct Out { key: String, place: PathBuf, from: String }

/// Copies a release's disks, tapes and cartridges for VICE, starting from any saves. `dir` is the release's folder.
pub fn begin(s: &Store, p: &Place, r: &Release, dir: &Path, files: &[PathBuf]) -> Result<Ready> {
    settle(s, p)?;
    let run = p.vice().join("In use").join(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_nanos().to_string());
    let id = r.id.map(|i| format!(" ({i})")).unwrap_or_default();
    let title = safe(&if r.group.is_empty() { format!("{}{id}", r.name) } else { format!("{} - {}{id}", r.name, r.group) });
    let mut ready = Ready { disks: vec![], set_aside: false };
    let inside = |f: &PathBuf| f.strip_prefix(dir).unwrap_or(f).iter().map(|p| safe(&p.to_string_lossy())).filter(|p| p != "_").collect::<PathBuf>();
    let key_of = |f: &PathBuf| format!("{}\n{}", r.key, inside(f).display());
    for (n, f) in files.iter().enumerate() {
        if !WRITABLE.contains(&extension(f).as_str()) { ready.disks.push(f.clone()); continue }
        let place = Path::new(&title).join(inside(f));
        let key = key_of(f);
        let mut start = fs::read(f).with_context(|| format!("can't read {}", f.display()))?;
        let from = fingerprint(&start);
        if !s.has(KEPT, &key) {
            // Saved when the release was run from another copy, which may spell the same disk's name differently.
            let same = |old: &str| old.split_once('\n').is_some_and(|(k, p)| k == r.key && Path::new(p).file_name().map(|n| n.to_ascii_lowercase()) == f.file_name().map(|n| n.to_ascii_lowercase()));
            let taken: Vec<String> = files.iter().map(key_of).collect();
            if let Some((old, k)) = s.all::<Kept>(KEPT).into_iter().find(|(old, k)| k.from == from && same(old) && !taken.contains(old)) { s.put(KEPT, &key, &k)?; s.remove(KEPT, &old)? }
        }
        if let Some(k) = s.get::<Kept>(KEPT, &key) {
            let kept = p.saves().join(&k.file);
            if kept.is_file() && k.from == from { start = fs::read(&kept)? }
            else {
                if kept.is_file() { fs::rename(&kept, free(&kept.with_file_name(old_name(&kept))))?; ready.set_aside = true }
                s.remove(KEPT, &key)?;
            }
        }
        // Numbered, so two sides can never share a name.
        let copy = run.join(format!("{n}")).join(place.file_name().unwrap_or_default());
        write(&copy, &start)?;
        write(&before(&copy), &start)?;
        s.put(OUT, &copy.to_string_lossy(), &Out { key, place, from })?;
        ready.disks.push(copy);
    }
    Ok(ready)
}

/// Keeps the disks that were saved to and clears the rest away. Call it once VICE has closed.
pub fn settle(s: &Store, p: &Place) -> Result<usize> {
    let mut count = 0;
    for (copy, o) in s.all::<Out>(OUT) {
        let copy = PathBuf::from(copy);
        if let (Ok(now), Ok(then)) = (fs::read(&copy), fs::read(before(&copy))) {
            if now != then && contents(&now).is_none_or(|c| Some(c) != contents(&then)) {
                let old = s.get::<Kept>(KEPT, &o.key).map(|k| k.file);
                let file = old.unwrap_or_else(|| free(&p.saves().join(&o.place)));
                let file = file.strip_prefix(p.saves()).unwrap_or(&file).to_path_buf();
                write(&p.saves().join(&file), &now).with_context(|| format!("Couldn't save to {}. The app will try again.", p.saves().display()))?;
                s.put(KEPT, &o.key, &Kept { file, from: o.from.clone() })?;
                count += 1;
            }
        }
        s.remove(OUT, &copy.to_string_lossy())?;
        for f in [before(&copy), copy.clone()] { let _ = fs::remove_file(f); }
        for d in copy.ancestors().skip(1).take(3) { let _ = fs::remove_dir(d); }
    }
    Ok(count)
}

/// What is on a cartridge, by bank and address. VICE writes a whole new file whenever one comes out: other names, parts split up, empty ones left out.
fn contents(crt: &[u8]) -> Option<BTreeMap<(u16, u16), &[u8]>> {
    const PART: usize = 0x2000;
    if !crt.starts_with(b"C64 CARTRIDGE") { return None }
    let number = |at: usize, long: usize| Some(crt.get(at..at + long)?.iter().fold(0usize, |n, b| n << 8 | *b as usize));
    let (mut at, mut all) = (number(16, 4)?, BTreeMap::new());
    while at < crt.len() {
        let (bank, start, size) = (number(at + 10, 2)?, number(at + 12, 2)?, number(at + 14, 2)?);
        for (n, part) in crt.get(at + 16..at + 16 + size)?.chunks(PART).enumerate() {
            // The same chip shows up at either address.
            let start = match start + n * PART { 0xe000 => 0xa000, s => s };
            if part.iter().any(|b| *b != 0xff) { all.insert((bank as u16, start as u16), part); }
        }
        at += number(at + 4, 4)?.max(16)
    }
    Some(all)
}

fn before(copy: &Path) -> PathBuf { copy.with_extension("before") }

/// Never leaves a half-written file under the real name.
fn write(file: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(file.parent().context("no folder")?)?;
    let part = file.with_extension("part");
    fs::write(&part, bytes)?;
    Ok(fs::rename(part, file)?)
}

fn old_name(f: &Path) -> String {
    let day = f.metadata().and_then(|m| m.modified()).map(crate::capture::day).unwrap_or_default();
    format!("{} (saved {}).{}", f.file_stem().unwrap_or_default().to_string_lossy(), crate::shelf::pretty(&day), extension(f))
}

/// The same name, or with a number if that is taken.
fn free(f: &Path) -> PathBuf {
    let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::iter::once(f.to_path_buf()).chain((2..).map(|n| f.with_file_name(format!("{stem} {n}.{}", extension(f))))).find(|p| !p.exists()).unwrap_or_default()
}

/// Works as a file name anywhere, and in VICE's monitor.
pub(crate) fn safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let s = s.trim_matches(['.', ' ']);
    if s.is_empty() { "_".into() } else { s.chars().take(120).collect() }
}

/// Tells one version of a disk from another (FNV-1a).
pub(crate) fn fingerprint(b: &[u8]) -> String {
    format!("{}-{:016x}", b.len(), b.iter().fold(0xcbf29ce484222325u64, |h, x| (h ^ *x as u64).wrapping_mul(0x100000001b3)))
}
