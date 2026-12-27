//! Walks through every page with the real library and saves a picture of each.
//! Uses its own data folder and only CSDb replies saved earlier, so it never contacts CSDb.
//! `cargo run --example tour -- OUT_FOLDER SAVED_REPLIES`
use anyhow::{bail, Context, Result};
use c64_disk_box::{csdb::{set_contact, Fetch}, store::Store, view::{self, Do, Page, View}};
use slint::{ComponentHandle, Model};
use std::{fs, path::{Path, PathBuf}, rc::Rc, time::Duration};

struct Saved(PathBuf);
impl Fetch for Saved {
    fn get(&self, url: &str, _: &str) -> Result<Vec<u8>> {
        for kind in ["release", "event"] {
            if let Some(id) = url.split(&format!("type={kind}&id=")).nth(1).and_then(|r| r.split('&').next()) { return Ok(fs::read(self.0.join("xml").join(format!("{kind}-{id}.xml")))?) }
        }
        let stem = url.rsplit('/').next().and_then(|f| f.split_once('.')).context("no picture")?.0;
        // Not saved: answer with rubbish, so the app doesn't think CSDb is down.
        for e in ["raw.gif", "raw.png", "raw.jpg", "png"] { if let Ok(b) = fs::read(self.0.join("img").join(format!("{stem}.{e}"))) { return Ok(b) } }
        if url.contains("/gfx/") { return Ok(b"missing".to_vec()) }
        bail!("not saved")
    }
}
impl Saved { fn or_rubbish(self) -> Lenient { Lenient(self) } }
struct Lenient(Saved);
impl Fetch for Lenient { fn get(&self, url: &str, c: &str) -> Result<Vec<u8>> { Ok(self.0.get(url, c).unwrap_or_else(|_| b"missing".to_vec())) } }

async fn wait(ms: u64) {
    let (tell, done) = std::sync::mpsc::channel::<()>();
    let t = slint::Timer::default();
    t.start(slint::TimerMode::SingleShot, Duration::from_millis(ms), move || { let _ = tell.send(()); });
    std::future::poll_fn(move |c| {
        if done.try_recv().is_ok() { return std::task::Poll::Ready(()) }
        let w = c.waker().clone();
        slint::Timer::single_shot(Duration::from_millis(30), move || w.wake());
        std::task::Poll::Pending
    }).await;
    drop(t);
}
fn shot(v: &View, out: &Path, name: &str) {
    match v.window.window().take_snapshot() {
        Ok(p) => { let _ = image::save_buffer(out.join(format!("{name}.png")), p.as_bytes(), p.width(), p.height(), image::ColorType::Rgba8); println!("saved {name}") }
        Err(e) => println!("no picture of {name}: {e}"),
    }
}

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1).map(PathBuf::from);
    let (out, saved) = (a.next().context("where to save?")?, a.next().context("which saved replies?")?);
    let data = c64_disk_box::place::Place(out.join("data"));
    let s = Store::open(&data.db())?;
    set_contact(&s, "tour@example.org")?;
    drop(s);
    let v = view::open(&dirs::home_dir().context("no home")?, data, Saved(saved).or_rubbish(), Duration::ZERO)?;
    let tour: Rc<View> = v.clone();
    slint::spawn_local(async move {
        let w = &tour.window;
        for _ in 0..80 { if w.get_page() == Page::Mixed { break } wait(250).await }
        println!("first disk: {:?}", w.get_page());
        wait(1500).await;
        shot(&tour, &out, "1-mixed");
        for t in w.get_picks().iter() { println!("pick: {} | {} | {} | {}", t.name, t.group, t.date, t.reason) }
        println!("note: {}", w.get_note_text());
        let shelf: Vec<_> = w.get_boxes().iter().flat_map(|b| b.disks.iter().map(move |d| (b.name.clone(), d.title.clone(), d.id.clone())).collect::<Vec<_>>()).collect();
        println!("shelf: {:?}", shelf.iter().map(|s| (&s.0, &s.1)).collect::<Vec<_>>());
        w.invoke_another();
        wait(2500).await;
        shot(&tour, &out, "2-another");
        w.invoke_star_disc();
        if let Some(t) = w.get_picks().row_data(0) { w.global::<Do>().invoke_star(t.key.clone()); w.global::<Do>().invoke_like(t.group.clone()) }
        w.invoke_open_box_page();
        wait(2500).await;
        println!("box: {}", w.get_box_summary());
        shot(&tour, &out, "3-box");
        let many = w.get_box_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).find(|t| t.versions > 1);
        if let Some(t) = many { w.global::<Do>().invoke_run(t.key); wait(1500).await; shot(&tour, &out, "4-versions"); w.invoke_back(); }
        w.invoke_set_filter(1, false, true);
        wait(1500).await;
        println!("all demos, no AI: {}", w.get_box_summary());
        shot(&tour, &out, "5-filtered");
        if let Some(p) = shelf.iter().find(|s| s.0.starts_with("Comp")) { w.invoke_open(p.2.clone()); wait(5000).await; println!("competition: {}", w.get_summary()); shot(&tour, &out, "6-competition"); }
        let fav = w.get_boxes().iter().find(|b| b.name == "Favourites").and_then(|b| b.disks.row_data(0));
        if let Some(d) = fav { w.invoke_open(d.id); wait(1000).await; shot(&tour, &out, "7-favourites"); }
        w.invoke_open_settings();
        wait(700).await;
        shot(&tour, &out, "8-settings");
        w.invoke_back();
        let find = |t: &str| { w.set_shelf_search(t.into()); w.invoke_search_shelf(t.into()) };
        for (n, t) in ["fairlight", "uridium", "edge of disgrase", "commando"].iter().enumerate() {
            find(t);
            wait(2500).await;
            println!("\"{t}\": {}", w.get_found_summary());
            shot(&tour, &out, &format!("9-{n}-search"));
        }
        find("uridium");
        wait(1000).await;
        let many = w.get_found_lines().iter().find(|l| l.tile.versions > 1);
        if let Some(l) = many { w.global::<Do>().invoke_run(l.tile.key); wait(1500).await; println!("{}", w.get_versions_heading()); shot(&tour, &out, "9-versions"); w.invoke_back(); }
        find("fairlight");
        w.global::<Do>().invoke_open_group("Fairlight".into());
        wait(2500).await;
        shot(&tour, &out, "9-group");
        // One of each, in the real VICE, while the library may still be being read.
        for (t, kind) in [("legacy", "Demos"), ("uridium +", "Games"), ("commando", "Music")] {
            find(t);
            wait(1500).await;
            let Some(l) = w.get_found_lines().iter().find(|l| l.kind == kind && l.tile.versions == 1 && !l.tile.empty) else { println!("nothing to run for {t}"); continue };
            let started = std::time::Instant::now();
            w.global::<Do>().invoke_run(l.tile.key.clone());
            println!("run {} ({}): took {:.1?}, playing {}, says {:?}, {}", l.tile.name, l.kind, started.elapsed(), w.get_playing(), w.get_status(), w.get_found_summary());
            wait(5000).await;
            println!("   still running after five seconds: {}", w.get_playing());
            w.invoke_close_vice();
        }
        find("");
        w.invoke_open_competitions();
        for _ in 0..1200 { if w.get_year_lines().row_count() > 0 && w.get_year_summary().ends_with("competitions") { break } wait(250).await }
        println!("competitions: {}, older {}", w.get_year_summary(), w.get_older());
        shot(&tour, &out, "A-year");
        let open = |t: &str| { if let Some(l) = w.get_year_lines().iter().find(|l| l.title == t) { w.global::<Do>().invoke_open_party(l.party) } };
        open("X2026");
        wait(1500).await;
        shot(&tour, &out, "A-x2026-early");
        // One of each while titles are still being looked for.
        let tiles = || w.get_tile_rows().iter().flat_map(|r| r.tiles.iter().collect::<Vec<_>>()).collect::<Vec<_>>();
        for n in [0, 45, 70] {
            let Some(t) = tiles().into_iter().nth(n) else { continue };
            let started = std::time::Instant::now();
            w.global::<Do>().invoke_run(t.key.clone());
            println!("run {} by {}: took {:.1?}, playing {}, says {:?}", t.name, t.group, started.elapsed(), w.get_playing(), w.get_status());
            wait(4000).await;
            println!("   still running: {}", w.get_playing());
            w.invoke_close_vice();
        }
        wait(5000).await;
        println!("X2026: {}; {} of {} tiles have a title", w.get_summary(), tiles().iter().filter(|t| t.name != t.group).count(), tiles().len());
        shot(&tour, &out, "A-x2026");
        w.set_linking(true);
        w.invoke_add_link("nonsense".into());
        wait(300).await;
        shot(&tour, &out, "A-link");
        w.invoke_back();
        w.invoke_set_year(1996);
        wait(1000).await;
        w.global::<Do>().invoke_show_more();
        shot(&tour, &out, "A-1996");
        find("syntax");
        wait(1500).await;
        shot(&tour, &out, "A-search");
        find("");
        println!("cleared: {:?}", w.get_page());
        println!("done");
        let _ = slint::quit_event_loop();
    }).map_err(|e| anyhow::anyhow!("{e}"))?;
    v.window.run()?;
    Ok(())
}
