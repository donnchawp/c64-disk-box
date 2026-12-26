//! Reads the list of new releases that Assembly64 packs into each update.
use crate::model::Entry;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs::File, io::Read, path::Path, time::SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Captured {
    pub version: String,
    pub collection: String,
    /// The day the list arrived, as 2026-12-26.
    pub seen: String,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Line {
    name: String,
    #[serde(default)] group: String,
    #[serde(default)] year: String,
    path: String,
    #[serde(default)] id: String,
}

pub fn parse_list(json: &str, version: &str, collection: &str) -> Result<Vec<Entry>> {
    let lines: Vec<Line> = serde_json::from_str(json)?;
    Ok(lines.into_iter().map(|l| Entry {
        version: version.into(), collection: collection.into(), path: l.path, id: l.id.parse().ok(),
        name: l.name, group: l.group, year: l.year.parse().unwrap_or(0),
    }).collect())
}

/// `None` means this zip has no list, for example a full Top 200.
pub fn read_zip(zip: &Path) -> Result<Option<Captured>> {
    let stem = zip.file_stem().context("no file name")?.to_string_lossy();
    let (collection, rest) = stem.split_once('_').context("not an update file")?;
    let version = rest.split(['-', '_']).next().unwrap_or(rest);
    let seen = day(zip.metadata()?.modified()?);
    let mut z = zip::ZipArchive::new(File::open(zip)?)?;
    let Some(name) = z.file_names().find(|n| n.ends_with("/.releaselog.json")).map(String::from) else { return Ok(None) };
    let mut json = String::new();
    z.by_name(&name)?.read_to_string(&mut json)?;
    Ok(Some(Captured { version: version.into(), collection: collection.into(), seen, entries: parse_list(&json, version, collection)? }))
}

/// A moment as a date such as 2026-12-26 (UTC).
pub fn day(t: SystemTime) -> String {
    let days = t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() / 86400).unwrap_or(0) as i64;
    // Days to calendar date, after Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}
