#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::{Context, Result};
use c64_disk_box::{csdb::Web, place, view};
use slint::ComponentHandle;
use std::time::Duration;

fn main() -> Result<()> {
    let done = run();
    if let Err(e) = &done { rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("C64 Disk Box").set_description(format!("{e:#}")).show(); }
    done
}

fn run() -> Result<()> {
    let home = dirs::home_dir().context("no home folder")?;
    let place = place::find(&home)?;
    if let Some(d) = dirs::data_dir() { place::adopt(&d.join("c64-discs"), &place)? }
    // CSDb asks for one request at a time with a generous pause.
    let v = view::open(&home, place, Web::default(), Duration::from_secs(3))?;
    v.window.run()?;
    v.close();
    Ok(())
}
