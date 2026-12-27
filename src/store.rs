//! What the app remembers, in one SQLite file.
use crate::{capture::Captured, model::{merge, Entry, Release}};
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::{cell::RefCell, path::Path, time::Duration};

pub struct Store(RefCell<Connection>);

impl Store {
    pub fn open(file: &Path) -> Result<Store> {
        if let Some(d) = file.parent() { std::fs::create_dir_all(d)? }
        let c = Connection::open(file)?;
        c.busy_timeout(Duration::from_secs(5))?;
        c.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS updates(version TEXT PRIMARY KEY, seen TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS kept(space TEXT, key TEXT, value TEXT NOT NULL, PRIMARY KEY(space, key));")?;
        let format: u32 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if format < 1 {
            // The first format mixed up releases with the same name and group.
            c.execute_batch("BEGIN IMMEDIATE;
                CREATE TABLE IF NOT EXISTS entries(version TEXT, collection TEXT, path TEXT, name TEXT, entry TEXT NOT NULL);
                ALTER TABLE entries RENAME TO old_entries;
                CREATE TABLE entries(version TEXT, collection TEXT, path TEXT, name TEXT, id INTEGER NOT NULL, entry TEXT NOT NULL, PRIMARY KEY(version, collection, path, name, id));
                INSERT OR IGNORE INTO entries SELECT version, collection, path, name, COALESCE(json_extract(entry, '$.id'), 0), entry FROM old_entries ORDER BY rowid;
                DROP TABLE old_entries;
                PRAGMA user_version = 1;
                COMMIT;")?;
        }
        Ok(Store(RefCell::new(c)))
    }

    /// Writes a complete copy, even while something else is using this one.
    pub fn copy_to(&self, file: &Path) -> Result<()> {
        if let Some(d) = file.parent() { std::fs::create_dir_all(d)? }
        self.0.borrow().execute("VACUUM INTO ?", [file.to_str().context("this folder's name can't be used")?])?;
        Ok(())
    }
    /// Carries on with another copy.
    pub fn reopen(&self, file: &Path) -> Result<()> {
        let new = Store::open(file)?.0.into_inner();
        *self.0.borrow_mut() = new;
        Ok(())
    }

    pub fn add(&self, new: &Captured) -> Result<()> {
        let c = self.0.borrow();
        let t = c.unchecked_transaction()?;
        t.execute("INSERT OR IGNORE INTO updates VALUES(?, ?)", params![new.version, new.seen])?;
        for e in &new.entries {
            t.execute("INSERT OR IGNORE INTO entries VALUES(?, ?, ?, ?, ?, ?)", params![new.version, new.collection, e.path, e.name, e.id.unwrap_or(0), serde_json::to_string(e)?])?;
        }
        Ok(t.commit()?)
    }

    pub fn has_list(&self, version: &str, collection: &str) -> bool {
        self.0.borrow().query_row("SELECT 1 FROM entries WHERE version = ? AND collection = ? LIMIT 1", [version, collection], |_| Ok(())).is_ok()
    }

    /// Version and the day it was first seen, newest first.
    pub fn versions(&self) -> Vec<(String, String)> {
        let mut v = self.rows("SELECT version, seen FROM updates", |r| Ok((r.get::<_, String>(0)?, r.get(1)?)));
        v.sort_by_key(|(v, _)| std::cmp::Reverse(version_number(v)));
        v
    }

    /// Moves an older update into a newer one, so missed updates become one.
    pub fn fold(&self, old: &str, new: &str) -> Result<()> {
        let c = self.0.borrow();
        let t = c.unchecked_transaction()?;
        t.execute("INSERT OR IGNORE INTO entries SELECT ?, collection, path, name, id, entry FROM entries WHERE version = ?", [new, old])?;
        t.execute("DELETE FROM entries WHERE version = ?", [old])?;
        t.execute("DELETE FROM updates WHERE version = ?", [old])?;
        Ok(t.commit()?)
    }

    pub fn releases(&self, version: &str) -> Vec<Release> {
        let c = self.0.borrow();
        let mut q = match c.prepare("SELECT entry FROM entries WHERE version = ? ORDER BY rowid") { Ok(q) => q, Err(_) => return vec![] };
        let entries: Vec<Entry> = q.query_map([version], |r| r.get::<_, String>(0)).into_iter().flatten().flatten()
            .filter_map(|j| serde_json::from_str(&j).ok()).collect();
        merge(entries)
    }

    /// Every release in every list, and a mark that changes when a list arrives.
    pub fn lists(&self) -> Vec<Entry> {
        self.rows("SELECT entry FROM entries ORDER BY rowid", |r| r.get::<_, String>(0)).into_iter().filter_map(|j| serde_json::from_str(&j).ok()).collect()
    }
    pub fn lists_mark(&self) -> String {
        self.rows("SELECT count(*), COALESCE(max(rowid), 0) FROM entries", |r| Ok(format!("{} {}", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).pop().unwrap_or_default()
    }

    pub fn get<T: DeserializeOwned>(&self, space: &str, key: &str) -> Option<T> {
        let j: String = self.0.borrow().query_row("SELECT value FROM kept WHERE space = ? AND key = ?", [space, key], |r| r.get(0)).optional().inspect_err(|e| eprintln!("CHECK get {space} {key} {e:?}")).ok()??;
        serde_json::from_str(&j).ok()
    }
    pub fn has(&self, space: &str, key: &str) -> bool {
        self.0.borrow().query_row("SELECT 1 FROM kept WHERE space = ? AND key = ?", [space, key], |_| Ok(())).is_ok()
    }
    pub fn put<T: Serialize>(&self, space: &str, key: &str, value: &T) -> Result<()> {
        self.0.borrow().execute("INSERT OR REPLACE INTO kept VALUES(?, ?, ?)", params![space, key, serde_json::to_string(value)?])?;
        Ok(())
    }
    /// Changes something that another thread may be changing too. `change` says whether to keep what it did.
    pub fn change<T: Serialize + DeserializeOwned>(&self, space: &str, key: &str, change: impl FnOnce(&mut T) -> bool) -> Result<()> {
        let c = self.0.borrow();
        let t = rusqlite::Transaction::new_unchecked(&c, rusqlite::TransactionBehavior::Immediate)?;
        let now: Option<String> = t.query_row("SELECT value FROM kept WHERE space = ? AND key = ?", [space, key], |r| r.get(0)).optional()?;
        let Some(mut value) = now.and_then(|j| serde_json::from_str::<T>(&j).ok()) else { return Ok(()) };
        if change(&mut value) { t.execute("UPDATE kept SET value = ? WHERE space = ? AND key = ?", params![serde_json::to_string(&value)?, space, key])?; }
        Ok(t.commit()?)
    }
    pub fn remove(&self, space: &str, key: &str) -> Result<()> {
        self.0.borrow().execute("DELETE FROM kept WHERE space = ? AND key = ?", [space, key])?;
        Ok(())
    }
    pub fn count(&self, space: &str) -> usize { self.0.borrow().query_row("SELECT count(*) FROM kept WHERE space = ?", [space], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize }
    pub fn clear(&self, space: &str) -> Result<()> { self.0.borrow().execute("DELETE FROM kept WHERE space = ?", [space])?; Ok(()) }
    pub fn all<T: DeserializeOwned>(&self, space: &str) -> Vec<(String, T)> {
        let c = self.0.borrow();
        let mut q = match c.prepare("SELECT key, value FROM kept WHERE space = ? ORDER BY key") { Ok(q) => q, Err(_) => return vec![] };
        let rows: Vec<(String, String)> = q.query_map([space], |r| Ok((r.get(0)?, r.get(1)?))).into_iter().flatten().flatten().collect();
        rows.into_iter().filter_map(|(k, v)| Some((k, serde_json::from_str(&v).ok()?))).collect()
    }

    fn rows<T>(&self, sql: &str, f: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>) -> Vec<T> {
        let c = self.0.borrow();
        let Ok(mut q) = c.prepare(sql) else { return vec![] };
        let out = q.query_map([], |r| f(r)).into_iter().flatten().flatten().collect();
        out
    }
}

pub fn version_number(v: &str) -> Vec<u32> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() }
