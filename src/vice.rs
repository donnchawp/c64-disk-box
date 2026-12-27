//! Starts VICE with a chosen setup, and talks to it while it runs.
use crate::{model::Kind, sides::{extension, is_tape}, store::Store};
use anyhow::{bail, Context, Result};
use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use std::{ffi::OsString, fs, io::{Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{atomic::{AtomicI32, AtomicU16, Ordering}, LazyLock}, time::{Duration, Instant}};

/// A way of running VICE.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub name: String,
    /// Replaces the saved VICE settings. Without one, a standard C64 is used.
    pub config: Option<PathBuf>,
    pub cartridge: Option<PathBuf>,
    /// Use VICE exactly as the user has saved it.
    pub own: bool,
}

const OWN: &str = "My VICE";
const STOCK: &str = "Standard C64";
/// Tapes have their own choice, because some disk ROMs leave out the tape loader.
pub const TAPES: &str = "Tapes";

/// The two that always exist, then the user's own.
pub fn setups(s: &Store) -> Vec<Setup> {
    let mut all = vec![Setup { name: STOCK.into(), ..Default::default() }, Setup { name: OWN.into(), own: true, ..Default::default() }];
    all.extend(s.all::<Setup>("setup").into_iter().map(|x| x.1));
    all
}
pub fn add_setup(s: &Store, new: &Setup) -> Result<()> {
    if new.name.trim().is_empty() { bail!("Give the setup a name") }
    if setups(s).iter().any(|x| x.name.eq_ignore_ascii_case(&new.name)) { bail!("There is already a setup called {}", new.name) }
    s.put("setup", &new.name, new)
}
pub fn remove_setup(s: &Store, name: &str) -> Result<()> { s.remove("setup", name) }
pub fn choose_for_kind(s: &Store, kind: Kind, name: &str) -> Result<()> { s.put("kind setup", kind.label(), &name) }
pub fn choose_for_tapes(s: &Store, name: &str) -> Result<()> { s.put("kind setup", TAPES, &name) }
pub fn choose_for_release(s: &Store, key: &str, name: &str) -> Result<()> { s.put("release setup", key, &name) }

/// The release's own choice, or the one for tapes or its kind, or a standard C64.
pub fn setup_for(s: &Store, key: &str, kind: Kind, file: &Path) -> Setup {
    let all = setups(s);
    let kind = if is_tape(file) { TAPES } else { kind.label() };
    [("release setup", key), ("kind setup", kind)].iter().filter_map(|(space, k)| s.get::<String>(space, k))
        .find_map(|n| all.iter().find(|x| x.name == n).cloned()).unwrap_or_else(|| all[0].clone())
}

/// Stock settings: anything not named here is VICE's default.
pub const STANDARD: &str = "[Version]\nConfigVersion=3.9\n\n[C64SC]\nSaveResourcesOnExit=0\nConfirmOnExit=0\n";

pub struct Start<'a> { pub setup: &'a Setup, pub file: &'a Path, pub port: u16, pub standard: &'a Path, pub flip_list: Option<&'a Path>, /** What a memory expansion holds, and its size in KB. */ pub memory: Option<(&'a Path, u32)> }

pub fn program(file: &Path) -> &'static str { if extension(file) == "sid" { "vsid" } else { "x64sc" } }

pub fn arguments(s: &Start) -> Vec<OsString> {
    let tune = program(s.file) == "vsid";
    let mut a: Vec<OsString> = vec![];
    // VICE ignores -config unless it comes first.
    if !tune && !s.setup.own { a.extend(["-config".into(), s.setup.config.as_deref().unwrap_or(s.standard).into()]) }
    // Never let VICE save our options into the user's settings.
    a.push("+saveres".into());
    if tune { a.push(s.file.into()); return a }
    let mut add = |flag: &str, value: &Path| { a.push(flag.into()); a.push(value.into()) };
    let cartridge_game = extension(s.file) == "crt";
    if let Some(c) = s.setup.cartridge.as_deref().filter(|_| !cartridge_game && s.memory.is_none()) { add("-cartcrt", c) }
    if let Some(f) = s.flip_list { add("-flipname", f) }
    add(if cartridge_game { "-cartcrt" } else { "-autostart" }, s.file);
    // The size comes first, or VICE tries the image at the wrong one. The library's own file must never be written to.
    if let Some((image, size)) = s.memory.filter(|_| takes_memory(s.file)) { a.extend(["-reusize".into(), size.to_string().into(), "+reuimagerw".into(), "-reuimage".into(), image.into(), "-reu".into()]) }
    a.extend(["-remotemonitor".into(), "-remotemonitoraddress".into(), format!("ip4://127.0.0.1:{}", s.port).into()]);
    a
}

/// For programs that run one after another. A cartridge would stop them from starting by themselves, one that is put straight into memory starts soonest, and one that crashes mustn't make VICE ask what to do.
pub fn show_arguments(s: &Start) -> Vec<OsString> {
    let setup = Setup { cartridge: None, ..s.setup.clone() };
    let mut a = arguments(&Start { setup: &setup, flip_list: None, memory: None, ..*s });
    a.extend(["-autostartprgmode", "1", "+cart", "-jamaction", "1"].map(OsString::from));
    a
}

/// An image of a memory expansion and the size to give VICE, in KB. VICE refuses one that doesn't fill the expansion, so that gets a longer copy.
pub fn fit_memory(image: &Path, dir: &Path) -> Result<(PathBuf, u32)> {
    let length = image.metadata().with_context(|| format!("can't read {}", image.display()))?.len();
    let Some(size) = [128u32, 256, 512, 1024, 2048, 4096, 8192, 16384].into_iter().find(|k| *k as u64 * 1024 >= length) else { bail!("{} is too big for a memory expansion", image.display()) };
    if length == size as u64 * 1024 { return Ok((image.into(), size)) }
    let mut all = fs::read(image)?;
    all.resize(size as usize * 1024, 0);
    fs::create_dir_all(dir)?;
    let copy = dir.join("memory.reu");
    fs::write(&copy, all)?;
    Ok((copy, size))
}
/// Whether a file can use a memory expansion: a cartridge has its port, and a tune has no use for one.
pub fn takes_memory(file: &Path) -> bool { !["crt", "sid"].contains(&extension(file).as_str()) }

/// Lets VICE's own next-disk shortcut work.
pub fn flip_list(sides: &[PathBuf]) -> String {
    let files: String = sides.iter().map(|s| format!("{}\n", s.display())).collect();
    format!("# Vice fliplist file\n\nUNIT 8\n{files}")
}

/// Whether the setup puts a cartridge in, directly or through its config file.
pub fn has_cartridge(s: &Setup) -> bool {
    let set = |t: String| t.lines().any(|l| l.strip_prefix("CartridgeFile=").is_some_and(|v| !v.trim_matches(['"', ' ']).is_empty()));
    s.cartridge.is_some() || s.config.as_ref().and_then(|c| fs::read_to_string(c).ok()).is_some_and(set)
}

/// VICE's monitor, on a port only this computer can reach.
pub struct Monitor(pub u16);
impl Monitor {
    /// Sends one command, then lets the C64 carry on.
    fn ask(&self, command: &str) -> Result<String> {
        let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], self.0).into(), Duration::from_secs(1)).context("VICE isn't answering")?;
        s.set_read_timeout(Some(Duration::from_millis(250)))?;
        s.write_all(format!("{command}\n").as_bytes())?;
        let reply = prompt(&mut s);
        s.write_all(b"x\n")?;
        // VICE may greet with a prompt first, and then the reply comes after it.
        Ok(reply + &prompt(&mut s))
    }
    pub fn insert(&self, disk: &Path) -> Result<()> {
        self.ask(&format!("attach {} 8", quoted(disk)?)).map(drop)
    }
    /// Resets the C64 and runs another program.
    pub fn autostart(&self, program: &Path) -> Result<()> {
        if !self.ask(&format!("autostart {}", quoted(program)?))?.contains("(C:$") { bail!("VICE isn't answering") }
        Ok(())
    }
    /// VICE only finishes writing a save when the disk comes out.
    pub fn eject(&self) -> Result<()> { self.ask("detach 8").map(drop) }
    /// Whether LOAD has finished: READY appears below LOADING on the screen.
    pub fn loaded(&self) -> Result<bool> {
        let screen = self.ask("sc")?.to_lowercase();
        Ok(screen.rsplit_once("loading").is_some_and(|(_, after)| after.contains("ready.")))
    }
    pub fn type_run(&self) -> Result<()> { self.ask("keybuf run\\x0d").map(drop) }
}

fn quoted(file: &Path) -> Result<String> {
    let name = file.to_str().context("VICE can't read this file name")?;
    if name.contains(['"', '\n']) { bail!("VICE can't change to a file with a quotation mark in its name or folder") }
    Ok(format!("\"{name}\""))
}

/// Such as "(C:$e5cf) ". A bracket alone won't do: screens have those too.
static PROMPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(C:\$[0-9a-fA-F]{4}\) $").unwrap());

/// Reads until VICE shows its prompt or goes quiet.
fn prompt(s: &mut TcpStream) -> String {
    let (mut all, mut b) = (vec![], [0; 4096]);
    while let Ok(n) = s.read(&mut b) {
        all.extend_from_slice(&b[..n]);
        if n == 0 || PROMPT.is_match(&all) { break }
    }
    String::from_utf8_lossy(&all).into_owned()
}

/// The VICE now running, or 0. Quitting from the Mac's menu skips normal tidying up, so it is also closed at exit.
static RUNNING: AtomicI32 = AtomicI32::new(0);
static PORT: AtomicU16 = AtomicU16::new(0);
#[cfg(unix)]
unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
}
#[cfg(unix)]
extern "C" fn close_running() {
    let pid = RUNNING.swap(0, Ordering::SeqCst);
    if pid > 1 { let _ = Monitor(PORT.load(Ordering::SeqCst)).eject(); }
    if pid > 1 { unsafe { kill(-pid, 15) }; }
}

/// A VICE this app started.
pub struct Vice { child: Child, pub port: u16 }
impl Vice {
    /// Only if a newer VICE hasn't taken its place.
    fn forget(&self) { let _ = RUNNING.compare_exchange(self.child.id() as i32, 0, Ordering::SeqCst, Ordering::SeqCst); }
    pub fn start(bin: &Path, setup: &Setup, file: &Path, sides: &[PathBuf], memory: Option<&Path>, dir: &Path) -> Result<Vice> { Vice::launch(bin, setup, file, sides, memory, dir, arguments) }
    /// With the first program of a show.
    pub fn start_show(bin: &Path, setup: &Setup, file: &Path, dir: &Path) -> Result<Vice> { Vice::launch(bin, &Setup { cartridge: None, ..setup.clone() }, file, &[], None, dir, show_arguments) }
    fn launch(bin: &Path, setup: &Setup, file: &Path, sides: &[PathBuf], memory: Option<&Path>, dir: &Path, arguments: fn(&Start) -> Vec<OsString>) -> Result<Vice> {
        let (standard, flips) = (dir.join("standard.ini"), dir.join("disks.vfl"));
        fs::create_dir_all(dir)?;
        fs::write(&standard, STANDARD)?;
        fs::write(&flips, flip_list(sides))?;
        for f in [&setup.config, &setup.cartridge].into_iter().flatten() {
            if !f.is_file() { bail!("{} needs {}, which isn't there", setup.name, f.display()) }
        }
        let memory = memory.map(|m| fit_memory(m, dir)).transpose()?;
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let mut c = Command::new(bin.join(program(file)));
        c.args(arguments(&Start { setup, file, port, standard: &standard, flip_list: (sides.len() > 1).then_some(&flips), memory: memory.as_ref().map(|m| (m.0.as_path(), m.1)) }));
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // VICE on the Mac starts through a script, so keep them together to stop both.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        let child = c.spawn().context("VICE didn't start")?;
        PORT.store(port, Ordering::SeqCst);
        RUNNING.store(child.id() as i32, Ordering::SeqCst);
        #[cfg(unix)]
        {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| { unsafe { atexit(close_running) }; });
        }
        Ok(Vice { child, port })
    }
    pub fn has_quit(&mut self) -> bool {
        let quit = !matches!(self.child.try_wait(), Ok(None));
        if quit { self.forget() }
        quit
    }
}
impl Drop for Vice {
    fn drop(&mut self) {
        self.forget();
        if self.has_quit() { return }
        let _ = Monitor(self.port).eject();
        #[cfg(unix)]
        {
            // The whole group: the launcher script and the VICE inside it.
            let group = -(self.child.id() as i32);
            unsafe { kill(group, 15) };
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_secs(2) {
                let _ = self.child.try_wait();
                if unsafe { kill(group, 0) } != 0 { return }
                std::thread::sleep(Duration::from_millis(20));
            }
            unsafe { kill(group, 9) };
        }
        #[cfg(not(unix))]
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The folder with x64sc and vsid in it.
pub fn find(home: &Path) -> Option<PathBuf> {
    let known = fs::read_to_string(home.join(".assembly64/db/emulators.json")).ok()
        .and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok()).unwrap_or_default();
    let from_a64 = known.iter().filter_map(|e| folder_in(Path::new(e.get("path")?.as_str()?).parent()?));
    let apps = fs::read_dir("/Applications").into_iter().flatten().flatten()
        .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("vice")).map(|e| e.path().join("bin"));
    from_a64.chain(apps).chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from)).find(|d| has_vice(d))
}

/// Where the programs are, given VICE's own folder or the one they are in.
pub fn folder_in(chosen: &Path) -> Option<PathBuf> { [chosen.join("bin"), chosen.into()].into_iter().find(|d| has_vice(d)) }
/// Programs have an ending on Windows.
fn has_vice(dir: &Path) -> bool { dir.join(format!("x64sc{}", std::env::consts::EXE_SUFFIX)).is_file() }
