//! Checks with the real VICE that something saved on the C64 is kept. Uses a made-up library in OUT_FOLDER.
//! `cargo run --example saves -- OUT_FOLDER VICE_BIN_FOLDER` and again with `reopen` at the end.
use anyhow::{bail, Context, Result};
use c64_disk_box::{csdb::Fetch, place::Place, saves, store::Store, view::{self, Do}};
use slint::{ComponentHandle, Model};
use std::{fs, io::{Read, Write}, net::TcpStream, path::{Path, PathBuf}, process::Command, time::{Duration, Instant, SystemTime}};

struct Never;
impl Fetch for Never { fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> { bail!("this check never asks CSDb") } }
async fn wait(secs: u64) {
    let end = Instant::now() + Duration::from_secs(secs);
    std::future::poll_fn(move |c| {
        if Instant::now() >= end { return std::task::Poll::Ready(()) }
        let w = c.waker().clone();
        slint::Timer::single_shot(Duration::from_millis(50), move || w.wake());
        std::task::Poll::Pending
    }).await
}
fn save(name: &str) {
    let all = Command::new("ps").args(["-axo", "command"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let port: u16 = all.lines().filter(|l| l.contains("-remotemonitor")).find_map(|l| l.split("ip4://127.0.0.1:").nth(1)?.split(' ').next()?.parse().ok()).unwrap_or(0);
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else { return println!("no VICE") };
    let _ = s.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = s.write_all(format!("keybuf \\x0d10 rem hi\\x0dsave\"{name}\",8\\x0d\n").as_bytes());
    let _ = s.read_to_end(&mut vec![]);
    let _ = s.write_all(b"x\n");
    std::thread::sleep(Duration::from_millis(200));
}
fn show(bin: &Path, dir: &Path) {
    for d in fs::read_dir(dir).into_iter().flatten().flatten() { for f in fs::read_dir(d.path()).into_iter().flatten().flatten() {
        let o = Command::new(bin.join("c1541")).arg("-attach").arg(f.path()).arg("-list").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        println!("  {}\n{}", f.path().strip_prefix(dir).unwrap_or(&f.path()).display(), o.lines().filter(|l| l.contains("prg")).collect::<Vec<_>>().join("\n"));
    } }
}
fn main() -> Result<()> {
    let a: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let (out, bin) = (a.first().context("folder?")?.clone(), a.get(1).context("VICE's bin folder?")?.clone());
    let (home, data, game) = (out.join("home"), Place(out.join("data")), out.join("lib/Games/Saver/Me/saver.d64"));
    let kept = data.saves();
    let s = Store::open(&data.db())?;
    if a.len() > 2 { println!("settled at reopening: {}", saves::settle(&s, &data)?); show(&bin, &kept); return Ok(()) }
    for d in [home.join(".assembly64/persistent"), home.join(".assembly64/tmp"), game.parent().context("no folder")?.into()] { fs::create_dir_all(d)? }
    Command::new(bin.join("c1541")).args(["-format", "saver,01", "d64"]).arg(&game).output()?;
    let before = fs::read(&game)?;
    fs::write(home.join(".assembly64/persistent/artifacts.json"), r#"[{"name":"CSDB-games","absoluteInstallationPath":"Games"}]"#)?;
    let zip = home.join(".assembly64/tmp/CSDB-games_1.0.1-1.0.0_delta.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&zip)?);
    z.start_file("X/.releaselog.json", zip::write::SimpleFileOptions::default())?;
    let year = &c64_disk_box::capture::day(SystemTime::now())[..4];
    z.write_all(format!(r#"[{{"name":"Saver","group":"Me","year":"{year}","path":"Saver/Me","id":"7"}}]"#).as_bytes())?;
    z.finish()?;
    fs::File::options().write(true).open(&zip)?.set_modified(SystemTime::now() - Duration::from_secs(600))?;
    s.put("settings", "library", &out.join("lib"))?;
    s.put("settings", "vice", &bin)?;
    let v = view::open(&home, data, Never, Duration::ZERO)?;
    let view = v.clone();
    slint::spawn_local(async move {
        let w = &view.window;
        while w.get_picks().row_count() == 0 { wait(1).await }
        let run = || w.global::<Do>().invoke_run("7".into());
        run(); wait(9).await; w.invoke_close_vice();
        println!("ran without saving, kept: {}", fs::read_dir(&kept).map(|d| d.count()).unwrap_or(0));
        run(); wait(9).await; save("first"); wait(5).await;
        let t = Instant::now(); w.invoke_close_vice();
        println!("after Close VICE ({:?}):", t.elapsed()); show(&bin, &kept);
        run(); wait(9).await; save("second"); wait(5).await;
        println!("library disk unchanged: {}\nquitting the app with VICE open", fs::read(&game).ok() == Some(before));
        std::process::exit(0);
    }).map_err(|e| anyhow::anyhow!("{e}"))?;
    v.window.run()?;
    Ok(())
}
