#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::{Context, Result};
use c64_disk_box::{csdb::Web, drawing::{Drawing, CHOICE, PROCESSOR}, place, view};
use slint::ComponentHandle;
use std::{process::Command, time::Duration};

/// CSDb and Assembly64's server ask for one request at a time with a pause between.
const PAUSE: Duration = Duration::from_secs(1);

fn main() -> Result<()> {
    let done = run();
    if let Err(e) = &done { rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("C64 Disk Box").set_description(format!("{e:#}")).show(); }
    done
}

fn run() -> Result<()> {
    let drawing = Drawing::new(std::env::args().skip(1), std::env::var_os(CHOICE).is_some());
    if drawing.slow {
        std::env::set_var(CHOICE, PROCESSOR);
        // The app that started this one may have just asked for something.
        std::thread::sleep(PAUSE)
    }
    let home = dirs::home_dir().context("no home folder")?;
    let place = place::find(&home)?;
    if let Some(d) = dirs::data_dir() { place::adopt(&d.join("c64-discs"), &place)? }
    let v = view::open(&home, place, Web::default(), PAUSE)?;
    // Once the window system is up, or it would put its own icon back.
    #[cfg(target_os = "macos")]
    if !packaged() { slint::Timer::single_shot(Duration::ZERO, dock_icon) }
    let done = v.window.run();
    v.close();
    let (Err(e), Some(slowly)) = (&done, drawing.next()) else { return Ok(done?) };
    // Slint can only be set up once in a program, so this takes a new one.
    std::env::current_exe().and_then(|app| Command::new(app).arg(slowly).spawn()).with_context(|| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn packaged() -> bool { std::env::current_exe().is_ok_and(|p| p.parent().is_some_and(|d| d.ends_with("Contents/MacOS"))) }

/// The Dock only knows icons from packaged apps, so an app run straight from a build has to bring its own.
#[cfg(target_os = "macos")]
fn dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    let Some(here) = MainThreadMarker::new() else { return };
    let icon = objc2_foundation::NSData::with_bytes(include_bytes!("../ui/icon/icon.png"));
    let image = objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &icon);
    unsafe { objc2_app_kit::NSApplication::sharedApplication(here).setApplicationIconImage(image.as_deref()) }
}
