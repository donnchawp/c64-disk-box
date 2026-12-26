//! Checks the app against the real VICE and library: a disk swap, a start with a cartridge in, and My VICE.
//! `cargo run --example vice -- DATA_FOLDER CARTRIDGE.crt` (sound is off, except with My VICE)
use anyhow::{bail, Context, Result};
use c64_disk_box::{csdb::Fetch, library::Library, model::{Kind, Release}, sides::{extension, sides}, store::Store, vice::{add_setup, Setup, STANDARD}, view::{self, Do}};
use slint::{ComponentHandle, Model};
use std::{fs, io::{Read, Write}, net::TcpStream, path::PathBuf, process::Command, time::Duration};

struct Never;
impl Fetch for Never { fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { bail!("this check never asks CSDb") } }

async fn wait(secs: u64) {
    let end = std::time::Instant::now() + Duration::from_secs(secs);
    std::future::poll_fn(move |c| {
        if std::time::Instant::now() >= end { return std::task::Poll::Ready(()) }
        let w = c.waker().clone();
        slint::Timer::single_shot(Duration::from_millis(50), move || w.wake());
        std::task::Poll::Pending
    }).await
}
fn running() -> Vec<String> {
    let all = Command::new("ps").args(["-axo", "command"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    all.lines().filter(|l| l.contains("ip4://127.0.0.1:") && l.contains("-remotemonitor") && !l.contains("bash")).map(String::from).collect()
}
fn ask(command: &str) -> String {
    let Some(port) = running().first().and_then(|l| l.split("ip4://127.0.0.1:").nth(1)?.split(' ').next()?.parse::<u16>().ok()) else { return "VICE isn't running".into() };
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return "no answer".into() };
    let _ = s.set_read_timeout(Some(Duration::from_millis(600)));
    let (mut out, mut b) = (vec![], [0; 4096]);
    for c in [command, "x"] { let _ = s.write_all(format!("{c}\n").as_bytes()); while let Ok(n) = s.read(&mut b) { if n == 0 { break } out.extend_from_slice(&b[..n]) } }
    String::from_utf8_lossy(&out).lines().filter(|l| l.trim().len() > 10).take(26).collect::<Vec<_>>().join("\n")
}

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1).map(PathBuf::from);
    let (data, cartridge) = (a.next().context("data folder?")?, a.next().context("cartridge?")?);
    let data = c64_disk_box::place::Place(data);
    let home = dirs::home_dir().context("no home")?;
    let quiet = data.0.join("quiet.ini");
    fs::write(&quiet, format!("{STANDARD}Sound=0\n"))?;
    let s = Store::open(&data.db())?;
    let _ = add_setup(&s, &Setup { name: "Quiet".into(), config: Some(quiet.clone()), ..Default::default() });
    let _ = add_setup(&s, &Setup { name: "Quiet cartridge".into(), config: Some(quiet), cartridge: Some(cartridge), own: false });
    let lib = Library::detect(&home).context("no library")?;
    let all = s.releases(&s.versions().first().context("no update")?.0);
    let of = |k: Kind, ok: &dyn Fn(&Release, &[PathBuf]) -> bool| all.iter().filter(|r| r.kind == k && r.year >= 2025).find(|r| ok(r, &lib.files(r))).cloned();
    let many = of(Kind::Demo, &|r, f| sides(f, &r.name).len() > 1).or_else(|| of(Kind::Game, &|r, f| sides(f, &r.name).len() > 1)).context("nothing with two disks")?;
    let one = of(Kind::Demo, &|_, f| f.first().is_some_and(|f| extension(f) == "d64")).context("no demo")?;
    let picture = of(Kind::Graphics, &|_, f| f.first().is_some_and(|f| extension(f) == "prg")).context("no picture")?;
    let v = view::open(&home, data, Never, Duration::ZERO)?;
    let view = v.clone();
    slint::spawn_local(async move {
        let w = &view.window;
        let run = |r: &Release, setup: &str| w.global::<Do>().invoke_run_with(r.key.as_str().into(), setup.into());
        wait(1).await;
        run(&many, "Quiet");
        wait(6).await;
        println!("== {} | bar: {} {:?}\n{}", many.name, w.get_status(), w.get_disks().iter().collect::<Vec<_>>(), ask("list"));
        w.invoke_play_file(1);
        wait(2).await;
        println!("== after Disk 2 (still {})\n{}", w.get_status(), ask("list"));
        run(&one, "Quiet cartridge");
        wait(6).await;
        println!("== {} with a cartridge, 6 seconds\n{}", one.name, ask("sc"));
        wait(16).await;
        println!("== 22 seconds\n{}", ask("sc"));
        println!("VICEs open: {}", running().len());
        run(&picture, "My VICE");
        wait(5).await;
        println!("== {} with My VICE: {}", picture.name, running().join("\n"));
        ask("quit");
        wait(3).await;
        println!("== after VICE quits, the bar says {:?}", w.get_status());
        run(&many, "Quiet");
        wait(2).await;
        println!("quitting the app with {} VICE open", running().len());
        // Leaves the way Cmd-Q does, without tidying up.
        std::process::exit(0);
    }).map_err(|e| anyhow::anyhow!("{e}"))?;
    v.window.run()?;
    Ok(())
}
