//! Starts VICE with a chosen setup, and talks to it while it runs.
use crate::{model::Kind, sides::{extension, is_tape}, store::Store, ultimate};
use anyhow::{bail, Context, Result};
use regex::bytes::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::hash_map::RandomState, ffi::OsString, hash::{BuildHasher, Hasher}, fs, io::{Read, Write}, net::{TcpListener, TcpStream}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, sync::{atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering}, Arc, LazyLock, Mutex, MutexGuard}, time::{Duration, Instant}};

/// A way of running VICE, or the Ultimate.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub name: String,
    /// Replaces the saved VICE settings. Without one, a standard C64 is used.
    pub config: Option<PathBuf>,
    pub cartridge: Option<PathBuf>,
    /// Use VICE exactly as the user has saved it.
    pub own: bool,
    /// Not VICE at all, but the user's Ultimate 64. Older versions of the app saved setups without this.
    pub ultimate: bool,
}


const OWN: &str = "My VICE";
const STOCK: &str = "Standard C64";
const ULTIMATE: &str = "Ultimate 64";
/// Tapes have their own choice, because some disk ROMs leave out the tape loader.
pub const TAPES: &str = "Tapes";

/// The two that always exist, the Ultimate if there is one, then the user's own.
pub fn setups(s: &Store) -> Vec<Setup> {
    let mut all = vec![Setup { name: STOCK.into(), ..Default::default() }, Setup { name: OWN.into(), own: true, ..Default::default() }];
    if ultimate::saved(s).is_some() { all.push(Setup { name: ULTIMATE.into(), ultimate: true, ..Default::default() }) }
    all.extend(s.all::<Setup>("setup").into_iter().map(|x| x.1));
    all
}
pub fn add_setup(s: &Store, new: &Setup) -> Result<()> {
    if new.name.trim().is_empty() { bail!("Give the setup a name") }
    if setups(s).iter().any(|x| x.name.eq_ignore_ascii_case(&new.name)) || new.name.eq_ignore_ascii_case(ULTIMATE) { bail!("There is already a setup called {}", new.name) }
    s.put("setup", &new.name, new)
}
pub fn remove_setup(s: &Store, name: &str) -> Result<()> { s.remove("setup", name) }
pub fn choose_for_kind(s: &Store, kind: Kind, name: &str) -> Result<()> { s.put("kind setup", kind.label(), &name) }
pub fn choose_for_tapes(s: &Store, name: &str) -> Result<()> { s.put("kind setup", TAPES, &name) }
/// For what is set to run on the Ultimate, when it can't.
pub fn choose_instead(s: &Store, name: &str) -> Result<()> { s.put("kind setup", ULTIMATE, &name) }
pub fn choose_for_release(s: &Store, key: &str, name: &str) -> Result<()> { s.put("release setup", key, &name) }

/// The release's own choice, or the one for tapes or its kind, or a standard C64.
pub fn setup_for(s: &Store, key: &str, kind: Kind, file: &Path) -> Setup { choose(s, key, kind, file, setups(s)) }
/// What VICE uses when the Ultimate was chosen but can't be used: the one for the kind, or if that is the Ultimate too, the one chosen for this. That one may not load tapes.
pub fn instead(s: &Store, kind: Kind, file: &Path) -> Setup {
    let own = setup_for(s, "", kind, file);
    if !own.ultimate { own } else if is_tape(file) { setups(s).swap_remove(0) } else { replacement(s) }
}
/// Whether any kind or release is set to run on the Ultimate.
pub fn wants_ultimate(s: &Store) -> bool { ["kind setup", "release setup"].iter().any(|space| s.all::<String>(space).iter().any(|x| x.1 == ULTIMATE)) }
/// The setup chosen to replace the Ultimate, or a standard C64.
pub fn replacement(s: &Store) -> Setup {
    let all = setups(s);
    let name = s.get::<String>("kind setup", ULTIMATE);
    all.iter().find(|x| !x.ultimate && Some(&x.name) == name.as_ref()).unwrap_or(&all[0]).clone()
}
fn choose(s: &Store, key: &str, kind: Kind, file: &Path, all: Vec<Setup>) -> Setup {
    let kind = if is_tape(file) { TAPES } else { kind.label() };
    [("release setup", key), ("kind setup", kind)].iter().filter_map(|(space, k)| s.get::<String>(space, k))
        .find_map(|n| all.iter().find(|x| x.name == n).cloned()).unwrap_or_else(|| all[0].clone())
}

/// What the default settings start as: anything not named here is VICE's default.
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
    // If the default settings were saved in a run that had a memory expansion, they have it too.
    if s.memory.is_none() && !s.setup.own && s.setup.config.is_none() { a.push("+reu".into()) }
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

/// One that nothing uses. It stays below those that systems give to outgoing connections: trying one of those again and again can end up connected to itself.
fn free_port() -> Result<u16> {
    let any = || 20000 + (RandomState::new().build_hasher().finish() % 12000) as u16;
    std::iter::repeat_with(any).take(100).find(|p| TcpListener::bind(("127.0.0.1", *p)).is_ok()).context("There is no free port for VICE")
}

/// Has VICE take no more connections to its monitor. The one it has stays.
const ONLY_US: &str = "resourceset \"MonitorServer\" \"0\"";
/// VICE has gone quiet when it says nothing for this long.
const QUIET: Duration = Duration::from_millis(250);

enum Line { /** VICE is still starting. */ Waiting, Open(TcpStream), /** It answers something else. */ Taken, Closed }
struct Link { port: u16, cartridge: bool, patience: Duration, line: Mutex<Line>, /** The last that VICE had, other than none. */ contrast: AtomicU32, leaving: AtomicBool }

/// With none of this the picture is black.
const CONTRAST: &str = "VICIIColorContrast";
/// What VICE has if nobody changes it.
const USUAL_CONTRAST: u32 = 1250;
fn contrast(c: u32) -> String { format!("resourceset \"{CONTRAST}\" \"{c}\"") }
/// Stops VICE when a program sets the volume of the C64's sound chip. The C64 does that itself when it is reset, from the addresses left out here.
const FIRST_SOUND: &str = "watch store d418 if (pc < $fd00) || (pc > $fdff)";
/// How long a program that makes no sound is given before it is seen. Most have something on the screen by then.
const DARK: Duration = Duration::from_millis(2500);
/// A sound this soon is from the program before.
const OLD_SOUND: Duration = Duration::from_millis(250);

/// The one connection to VICE's monitor, kept for as long as VICE runs.
#[derive(Clone)]
pub struct Monitor(Arc<Link>);
impl Monitor {
    /// `cartridge`: the game is on one.
    pub fn new(port: u16, cartridge: bool) -> Monitor { Monitor(Arc::new(Link { port, cartridge, patience: Duration::from_secs(30), line: Mutex::new(Line::Waiting), contrast: AtomicU32::new(USUAL_CONTRAST), leaving: AtomicBool::new(false) })) }
    /// How long VICE may take to answer the first time.
    pub fn patient_for(self, patience: Duration) -> Monitor { Monitor(Arc::new(Link { patience, port: self.0.port, cartridge: self.0.cartridge, line: Mutex::new(Line::Waiting), contrast: AtomicU32::new(USUAL_CONTRAST), leaving: AtomicBool::new(false) })) }
    fn line(&self) -> MutexGuard<'_, Line> { self.0.line.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Whether VICE answers something other than this app.
    pub fn taken(&self) -> bool { matches!(*self.line(), Line::Taken) }
    fn close(&self) { *self.line() = Line::Closed }

    /// Waits until VICE has started, and gets to its monitor before anything else can.
    pub fn connect(&self) {
        let (began, mut lost) = (Instant::now(), None::<Instant>);
        while matches!(*self.line(), Line::Waiting) {
            // Windows is slow to say that nothing listens yet, so don't wait for it.
            let Ok(mut s) = TcpStream::connect_timeout(&([127, 0, 0, 1], self.0.port).into(), Duration::from_millis(100)) else {
                // VICE hung up on us and shut the door, but wasn't quitting. That wasn't us.
                if lost.is_some_and(|l| l.elapsed() > self.0.patience / 10) { return self.settle(Line::Taken) }
                // Some never listen.
                std::thread::sleep(Duration::from_millis(if began.elapsed() < Duration::from_secs(60) { 10 } else { 1000 }));
                continue
            };
            match self.greet(&mut s) {
                Ok(true) => {
                    self.settle(Line::Open(s));
                    let link = Arc::downgrade(&self.0);
                    std::thread::spawn(move || while let Some(l) = link.upgrade() {
                        if !Monitor(l).listen() { return }
                        std::thread::sleep(Duration::from_millis(100))
                    });
                }
                Ok(false) => self.settle(Line::Taken),
                Err(_) => lost = lost.or(Some(Instant::now())),
            }
        }
    }
    /// Unless VICE was closed meanwhile.
    fn settle(&self, now: Line) { let mut line = self.line(); if matches!(*line, Line::Waiting) { *line = now } }
    /// False if there is no answer, and an error if VICE hangs up.
    fn greet(&self, s: &mut TcpStream) -> Result<bool> {
        s.set_read_timeout(Some(self.0.patience))?;
        s.write_all(format!("{ONLY_US}\n").as_bytes())?;
        if !PROMPT.is_match(prompt(s).as_bytes()) { waiting(s)?; return Ok(false) }
        s.set_read_timeout(Some(QUIET))?;
        s.write_all(b"x\n")?;
        prompt(s);
        Ok(true)
    }
    /// VICE asks us, not the user, when a program crashes or its own monitor is opened. It stands still until it hears to carry on. Returns whether to keep listening.
    fn listen(&self) -> bool {
        let mut line = self.line();
        let Line::Open(s) = &mut *line else { return false };
        match waiting(s) {
            Ok(false) => true,
            Ok(true) => { quiet(s); s.write_all(b"x\n").map(|_| quiet(s)).is_ok() }
            Err(_) => { *line = Line::Closed; false }
        }
    }

    /// Sends commands, then lets the C64 carry on.
    pub fn ask(&self, commands: &[&str]) -> Result<String> {
        let mut line = self.line();
        let Line::Open(s) = &mut *line else { bail!("VICE isn't answering") };
        if waiting(s)? { quiet(s); }
        let mut reply = String::new();
        for c in commands {
            s.write_all(format!("{c}\n").as_bytes()).context("VICE isn't answering")?;
            reply += &prompt(s)
        }
        s.write_all(b"x\n")?;
        // VICE may greet with a prompt first, and then the reply comes after it.
        Ok(reply + &quiet(s))
    }
    pub fn insert(&self, disk: &Path) -> Result<()> {
        self.ask(&[&format!("attach {} 8", quoted(disk)?)]).map(drop)
    }
    /// Resets the C64 and runs another program. The picture is black until that makes its first sound, or for as long as DARK, so that the C64 isn't seen starting. Nothing else may talk to VICE meanwhile.
    ///
    /// VICE's sound dips every time it is stopped, and would pop if its volume were changed. So there is no fade, and it is stopped only while there is nothing to hear, and once to bring the picture back.
    pub fn change_to(&self, program: &Path) -> Result<()> {
        let start = format!("autostart {}", quoted(program)?);
        let mut line = self.line();
        let Line::Open(s) = &mut *line else { bail!("VICE isn't answering") };
        let say = |s: &mut TcpStream, what: &str| -> Result<String> { s.write_all(format!("{what}\n").as_bytes()).context("VICE isn't answering")?; Ok(prompt(s)) };
        if waiting(s)? { quiet(s); }
        let mut now = say(s, &format!("resourceget \"{CONTRAST}\""))?;
        if !now.contains("(C:$") { bail!("VICE isn't answering") }
        // VICE may greet with a prompt first.
        if !now.contains(CONTRAST) { now += &prompt(s) }
        let was = now.split_once(&format!("{CONTRAST}=")).and_then(|n| n.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
        // It is dark already if an earlier try got no further than that.
        if let Some(c) = was.filter(|c| *c > 0) { self.0.contrast.store(c, Ordering::SeqCst) }
        if was.is_some() { for c in ["delete", &contrast(0), FIRST_SOUND] { say(s, c)?; } }
        let started = say(s, &start)?;
        s.write_all(b"x\n")?;
        // It says so, but may not show a prompt until it carries on.
        if started.is_empty() { bail!("VICE isn't answering") }
        if was.is_none() { return Ok(()) }

        let began = Instant::now();
        while began.elapsed() < DARK {
            if self.0.leaving.load(Ordering::SeqCst) { return Ok(()) }
            if !waiting(s)? { std::thread::sleep(Duration::from_millis(5)); continue }
            let said = prompt(s);
            let sound = said.contains("on store");
            // That was the program before.
            let heard = sound && began.elapsed() > OLD_SOUND;
            if heard { say(s, "delete")?; }
            // A crash stops it too. A prompt by itself is only late.
            if sound || said.contains("JAM") { s.write_all(b"x\n")? }
            // The screen is set up just after the sound.
            if heard { std::thread::sleep(Duration::from_millis(150)); break }
        }
        if began.elapsed() >= DARK { say(s, "delete")?; }
        say(s, &contrast(self.0.contrast.load(Ordering::SeqCst)))?;
        s.write_all(b"x\n")?;
        quiet(s);
        Ok(())
    }
    /// VICE is about to be closed, so nobody needs to wait for a program to start.
    pub fn give_up(&self) { self.0.leaving.store(true, Ordering::SeqCst) }
    /// VICE only finishes writing a save when the disk or cartridge comes out. The cartridge port is number 32, in hexadecimal.
    pub fn eject(&self) -> Result<()> { self.ask(if self.0.cartridge { &["detach 8", "detach 20"] } else { &["detach 8"] }).map(drop) }
    /// Whether LOAD has finished: READY appears below LOADING on the screen.
    pub fn loaded(&self) -> Result<bool> {
        let screen = self.ask(&["sc"])?.to_lowercase();
        Ok(screen.rsplit_once("loading").is_some_and(|(_, after)| after.contains("ready.")))
    }
    pub fn type_run(&self) -> Result<()> { self.ask(&["keybuf run\\x0d"]).map(drop) }
}

/// Whether VICE has said something that wasn't read yet.
fn waiting(s: &TcpStream) -> std::io::Result<bool> {
    s.set_nonblocking(true)?;
    let n = s.peek(&mut [0]);
    s.set_nonblocking(false)?;
    match n {
        Ok(0) => Err(std::io::ErrorKind::UnexpectedEof.into()),
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(false),
        Err(e) => Err(e),
    }
}
/// Reads all that VICE says until it goes quiet.
fn quiet(s: &mut TcpStream) -> String {
    let (mut all, mut b) = (vec![], [0; 4096]);
    while let Ok(n) = s.read(&mut b) { if n == 0 { break } all.extend_from_slice(&b[..n]) }
    String::from_utf8_lossy(&all).into_owned()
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
static MONITOR: Mutex<Option<Monitor>> = Mutex::new(None);
/// The monitor of the VICE started last.
pub fn monitor() -> Option<Monitor> { MONITOR.lock().unwrap_or_else(|e| e.into_inner()).clone() }
#[cfg(unix)]
unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
}
#[cfg(unix)]
extern "C" fn close_running() {
    let pid = RUNNING.swap(0, Ordering::SeqCst);
    if pid <= 1 { return }
    if let Some(m) = monitor() { let _ = m.eject(); }
    unsafe { kill(-pid, 15) };
}

/// A VICE this app started.
pub struct Vice { child: Child, pub port: u16, pub monitor: Monitor }
impl Vice {
    /// Only if a newer VICE hasn't taken its place.
    fn forget(&self) { let _ = RUNNING.compare_exchange(self.child.id() as i32, 0, Ordering::SeqCst, Ordering::SeqCst); }
    pub fn start(bin: &Path, setup: &Setup, file: &Path, sides: &[PathBuf], memory: Option<&Path>, dir: &Path) -> Result<Vice> { Vice::launch(bin, setup, file, sides, memory, dir, arguments) }
    /// With the first program of a show.
    pub fn start_show(bin: &Path, setup: &Setup, file: &Path, dir: &Path) -> Result<Vice> { Vice::launch(bin, &Setup { cartridge: None, ..setup.clone() }, file, &[], None, dir, show_arguments) }
    fn launch(bin: &Path, setup: &Setup, file: &Path, sides: &[PathBuf], memory: Option<&Path>, dir: &Path, arguments: fn(&Start) -> Vec<OsString>) -> Result<Vice> {
        let (standard, flips) = (dir.join("standard.ini"), dir.join("disks.vfl"));
        fs::create_dir_all(dir)?;
        // Whatever was saved in it since is kept. VICE warns about settings from another version until they're saved again.
        if !standard.is_file() { fs::write(&standard, STANDARD)? }
        fs::write(&flips, flip_list(sides))?;
        for f in [&setup.config, &setup.cartridge].into_iter().flatten() {
            if !f.is_file() { bail!("{} needs {}, which isn't there", setup.name, f.display()) }
        }
        let memory = memory.map(|m| fit_memory(m, dir)).transpose()?;
        let port = free_port()?;
        let mut c = Command::new(bin.join(program(file)));
        c.args(arguments(&Start { setup, file, port, standard: &standard, flip_list: (sides.len() > 1).then_some(&flips), memory: memory.as_ref().map(|m| (m.0.as_path(), m.1)) }));
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // VICE on the Mac starts through a script, so keep them together to stop both.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        let child = c.spawn().context("VICE didn't start")?;
        let monitor = Monitor::new(port, extension(file) == "crt");
        // A tune plays without one.
        if program(file) != "vsid" { std::thread::spawn({ let m = monitor.clone(); move || m.connect() }); }
        *MONITOR.lock().unwrap_or_else(|e| e.into_inner()) = Some(monitor.clone());
        RUNNING.store(child.id() as i32, Ordering::SeqCst);
        #[cfg(unix)]
        {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| { unsafe { atexit(close_running) }; });
        }
        Ok(Vice { child, port, monitor })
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
        if self.has_quit() { return self.monitor.close() }
        self.monitor.give_up();
        let _ = self.monitor.eject();
        #[cfg(unix)]
        {
            // The whole group: the launcher script and the VICE inside it.
            let group = -(self.child.id() as i32);
            unsafe { kill(group, 15) };
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_secs(2) {
                let _ = self.child.try_wait();
                if unsafe { kill(group, 0) } != 0 { return self.monitor.close() }
                std::thread::sleep(Duration::from_millis(20));
            }
            unsafe { kill(group, 9) };
        }
        #[cfg(not(unix))]
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.monitor.close()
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
