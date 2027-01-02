//! The one folder that holds everything the app keeps.
use crate::{index::Index, store::Store};
use anyhow::{bail, Context, Result};
use std::{fs, path::{Path, PathBuf}};

const NAME: &str = "C64 Disk Box";
pub const DOWNLOADS: &str = "Downloads";

#[derive(Clone, Debug, PartialEq)]
pub struct Place(pub PathBuf);
impl Place {
    pub fn db(&self) -> PathBuf { self.0.join("Data/disks.db") }
    pub fn index(&self) -> PathBuf { self.0.join("Data/library.db") }
    pub fn pictures(&self) -> PathBuf { self.0.join("Pictures") }
    pub fn saves(&self) -> PathBuf { self.0.join("Saves") }
    /// Files of what was just released, until the library has them.
    pub fn downloads(&self) -> PathBuf { self.0.join(DOWNLOADS) }
    /// Working files for the VICE that is running. Never worth keeping.
    pub fn vice(&self) -> PathBuf { self.0.join("VICE") }
}

fn usual(home: &Path) -> Place {
    // Some systems call it something else, but only for the real home folder.
    let documents = dirs::document_dir().filter(|_| dirs::home_dir().as_deref() == Some(home));
    Place(documents.unwrap_or_else(|| home.join("Documents")).join(NAME))
}
/// Says where the folder is, if it isn't the usual one. It can't be inside the folder it points to.
fn pointer(home: &Path) -> PathBuf { home.join(".config/c64-disk-box/location") }

/// Held by the one copy of the app that may ask Assembly64's server for things.
pub fn asking(home: &Path) -> PathBuf { pointer(home).with_file_name("asking.lock") }

pub fn find(home: &Path) -> Result<Place> {
    let file = pointer(home);
    if !file.exists() { return Ok(usual(home)) }
    let p = PathBuf::from(fs::read_to_string(&file)?.trim_end_matches('\n'));
    if !p.is_dir() { bail!("Your disks are in {}, which isn't there now. Connect that drive and open the app again.", p.display()) }
    Ok(Place(p))
}
pub fn remember(home: &Path, p: &Place) -> Result<()> {
    let file = pointer(home);
    if *p == usual(home) {
        if file.exists() { fs::remove_file(&file)? }
        if let Some(d) = file.parent() { let _ = fs::remove_dir(d); }
        return Ok(())
    }
    fs::create_dir_all(file.parent().context("no folder")?)?;
    let part = file.with_extension("part");
    fs::write(&part, format!("{}\n", p.0.to_str().context("this folder's name can't be written down")?))?;
    Ok(fs::rename(part, file)?)
}

/// Brings over data from the first version, which kept it in the system's application folder.
pub fn adopt(old: &Path, new: &Place) -> Result<()> {
    let db = old.join("discs.db");
    if !db.is_file() || new.db().exists() { return Ok(()) }
    let s = Store::open(&db)?;
    let done = copy_dir(&old.join("pictures"), &new.pictures())
        .and_then(|_| copy_dir(&old.join("disks"), &new.saves().join("From the first version")))
        // Last, because its presence means the move is finished.
        .and_then(|_| s.copy_to(&new.db()));
    done.with_context(|| format!("couldn't move your disks to {}", new.0.display()))?;
    drop(s);
    for f in ["discs.db", "discs.db-wal", "discs.db-shm", "discs.db-journal"] { let _ = fs::remove_file(old.join(f)); }
    for d in ["pictures", "disks", "vice"] { let _ = fs::remove_dir_all(old.join(d)); }
    let _ = fs::remove_dir(old);
    Ok(())
}

/// Turns the folder a person picked into one the app can have to itself.
pub fn choose(now: &Place, picked: &Path) -> Result<Place> {
    let hidden = |n: &std::ffi::OsStr| n.to_string_lossy().starts_with('.');
    let empty = |p: &Path| fs::read_dir(p).map(|d| d.flatten().all(|e| hidden(&e.file_name()))).unwrap_or(!p.exists());
    let p = if empty(picked) { picked.to_path_buf() } else { picked.join(NAME) };
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
    if real(&p) == real(&now.0) { bail!("Your disks are already there") }
    if real(picked).starts_with(real(&now.0)) { bail!("That is inside the folder being moved") }
    if !empty(&p) { bail!("There are already files in {}. Choose an empty folder.", p.display()) }
    Ok(Place(p))
}

/// Copies everything worth keeping. If anything fails, `to` is left as it was.
pub fn copy(s: &Store, from: &Place, to: &Place) -> Result<()> {
    let data = to.db().parent().context("no folder")?.to_path_buf();
    let ours = [to.pictures(), to.saves(), to.downloads(), data];
    if let Some(p) = ours.iter().find(|p| p.exists()) { bail!("{} is already there", p.display()) }
    let done = copy_dir(&from.pictures(), &to.pictures()).and_then(|_| copy_dir(&from.saves(), &to.saves())).and_then(|_| copy_dir(&from.downloads(), &to.downloads())).and_then(|_| s.copy_to(&to.db()));
    if done.is_err() { for d in ours { let _ = fs::remove_dir_all(d); } }
    // Only saves time. Without it, the library is read again.
    else if from.index().is_file() && Index::look_at(&from.index()).and_then(|i| i.copy_to(&to.index())).is_err() { Index::delete(&to.index()) }
    done
}

/// Removes the app's own folders, and the one around them if nothing else is in it.
pub fn clear(p: &Place) {
    for d in [p.pictures(), p.saves(), p.downloads(), p.vice()] { let _ = fs::remove_dir_all(d); }
    if let Some(d) = p.db().parent() { let _ = fs::remove_dir_all(d); }
    let _ = fs::remove_file(p.0.join(".DS_Store"));
    let _ = fs::remove_dir(&p.0);
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() { return Ok(()) }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let (a, b) = (e.path(), to.join(e.file_name()));
        if e.file_type()?.is_dir() { copy_dir(&a, &b)? } else { fs::copy(&a, &b).with_context(|| format!("can't copy {}", a.display()))?; }
    }
    Ok(())
}
