mod csdb;
mod discs;
mod folders;
mod index;
mod indexer;
mod library;
mod note;
mod party;
mod place;
mod saves;
mod shelf;
mod sides;
mod store;
mod titles;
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
