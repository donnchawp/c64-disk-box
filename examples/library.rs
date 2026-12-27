//! Reads the real library into an index of its own, then times some searches. Only reads the library.
//! `cargo run --release --example library -- INDEX_FILE [ONLY_THESE_COLLECTIONS…]`
use anyhow::{Context, Result};
use c64_disk_box::{folders, index::{Index, Query}, indexer::mark, library::Library, party::entrants, place, store::Store, titles::title_of};
use std::{path::PathBuf, time::Instant};

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1);
    let file = PathBuf::from(a.next().context("where to put the index?")?);
    let only: Vec<String> = a.collect();
    let home = dirs::home_dir().context("no home")?;
    let lib = Library::detect(&home).context("no library")?;
    let i = Index::open(&file)?;
    let all = Instant::now();
    let had = i.marks();
    let mut names: Vec<&String> = lib.folders.keys().filter(|c| !had.contains_key(*c) && (only.is_empty() || only.contains(c))).collect();
    names.sort();
    for c in names {
        let t = Instant::now();
        let read = match folders::read(&lib, c, &|| false) { Ok(r) => r, Err(e) => { println!("{c}: {e}"); continue } };
        let taken = t.elapsed();
        i.replace(c, &mark(&lib, c).unwrap_or_default(), &read)?;
        println!("{c}: {} in {taken:.1?}, written by {:.1?}. For example {:?} by {:?}", read.len(), t.elapsed(), read.get(read.len() / 2).and_then(|r| r.title.clone()), read.get(read.len() / 2).and_then(|r| r.group.clone()));
    }
    println!("read everything in {:.1?}", all.elapsed());
    // A copy, so the app's own data isn't touched.
    let ours = file.with_extension("disks.db");
    let _ = std::fs::copy(place::find(&home)?.db(), &ours);
    let t = Instant::now();
    i.combine(&Store::open(&ours)?.lists())?;
    println!("{} releases, combined in {:.1?}, {} MB", i.count(), t.elapsed(), file.metadata()?.len() / 1_000_000);
    for text in ["fairlight", "bubble pop", "the", "a", "demo", "intro", "last ninja", "rob hubbard", "edge of disgrase", "fairlite", "f4", "zaxxon", "transmission64 2026", "new"] {
        let t = Instant::now();
        let f = i.look(&Query::Text { text: text.into(), kind: None })?;
        let taken = t.elapsed();
        let named = |i: &c64_disk_box::index::Item| format!("{} / {} ({}, {} places, {} versions)", i.release.name, i.release.group, i.release.year, i.release.entries.len(), i.versions);
        println!("\n\"{text}\" {taken:.1?}: {} groups {:?}; {} items; close {:?} {:?}", f.all_groups, f.groups.iter().take(3).map(|g| (&g.name, g.releases)).collect::<Vec<_>>(), f.all_items, f.close_groups.iter().take(3).map(|g| &g.name).collect::<Vec<_>>(), f.close.iter().take(3).map(named).collect::<Vec<_>>());
        for i in f.items.iter().take(4) { println!("   {}", named(i)) }
    }
    let t = Instant::now();
    let years = i.look(&Query::Year(0))?.years;
    let mut all = vec![];
    for y in &years { all.extend(i.look(&Query::Year(*y))?.competitions) }
    println!("\n{} competitions in {} years with {} entries, all listed in {:.1?}", all.len(), years.len(), all.iter().map(|c| c.entries).sum::<usize>(), t.elapsed());
    i.set_note("combined", "yes")?;
    for (year, name) in [(2026, "C64GFX.com CharSet Logo Compo 2026"), (2026, "X2026"), (2024, "Fjälldata 2024"), (1996, "The Party 1996"), (1988, "Dexion Meeting 1988")] {
        let t = Instant::now();
        let e: Vec<_> = entrants(year, name, None, &[], None, &lib).into_iter().flat_map(|c| c.1).collect();
        let listed = t.elapsed();
        let count = |e: &[c64_disk_box::party::Entrant]| e.iter().filter(|e| title_of(&i, &lib, &e.release, None, &|| false).is_some()).count();
        let (t, n) = (Instant::now(), count(&e));
        let (first, t) = (t.elapsed(), Instant::now());
        count(&e);
        println!("{name}: {} entries in {listed:.1?}, {n} titles in {first:.1?}, again in {:.1?}; other years {:?}", e.len(), t.elapsed(), i.look(&Query::Series { year, name: name.into() })?.competitions.iter().map(|c| c.year).collect::<Vec<_>>());
    }
    let t = Instant::now();
    let f = i.look(&Query::Group { name: "Fairlight".into(), kind: None })?;
    println!("\nFairlight's page: {} in {:.1?}", f.items.len(), t.elapsed());
    Ok(())
}
