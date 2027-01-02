mod assembly;
mod charts;
mod csdb;
mod dates;
mod discs;
mod drawing;
mod folders;
mod fresh;
mod game_pages;
pub mod gamebase;
mod index;
mod indexer;
mod intros;
mod library;
mod note;
mod old;
mod party;
mod place;
mod saves;
mod shelf;
mod sides;
mod store;
mod titles;
mod ultimate;
mod updates;
mod vice;
mod view;
mod worker;

use crate::model::Entry;
use std::{fs, path::Path};

pub fn entry(collection: &str, path: &str, id: u32, name: &str, group: &str, year: i32) -> Entry {
    Entry { version: "5.1.2".into(), collection: collection.into(), path: path.into(), id: Some(id), name: name.into(), group: group.into(), year }
}
pub fn touch(root: &Path, file: &str) {
    let p = root.join(file);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, "x").unwrap();
}
/// The start of a tune, as HVSC writes it.
pub fn sid(title: &str, released: &str) -> Vec<u8> {
    let mut b = vec![0; 0x7c];
    b[..4].copy_from_slice(b"PSID");
    for (at, t) in [(0x16, title), (0x56, released)] { b[at..at + t.len()].copy_from_slice(t.as_bytes()) }
    b
}
