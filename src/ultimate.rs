//! Runs things on an Ultimate 64 on the local network, through its web API and its older port 64.
use crate::{sides::extension, store::Store};
use anyhow::{bail, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, fs, io::{ErrorKind::ConnectionRefused, Read, Write}, net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket}, path::Path, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc, LazyLock, Mutex}, thread, time::{Duration, Instant}};

/// Where one is, and how to get in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Address { pub host: String, pub password: String, pub web: u16, pub dma: u16 }
impl Address {
    /// From what someone typed, which may have come from a browser.
    pub fn new(host: &str, password: &str) -> Result<Address> {
        static HOST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?i:http://)?([A-Za-z0-9._-]+)/?$").unwrap());
        let Some(host) = HOST.captures(host.trim()) else { bail!("That doesn't look like an address. It should be something like 192.168.1.64.") };
        Ok(Address { host: host[1].into(), password: password.into(), web: 80, dma: 64 })
    }
}
const KEY: &str = "ultimate";
pub fn saved(s: &Store) -> Option<Address> { s.get("settings", KEY) }
pub fn save(s: &Store, a: Option<&Address>) -> Result<()> { match a { Some(a) => s.put("settings", KEY, a), None => s.remove("settings", KEY) } }

/// Why something didn't work, to go in the middle of a sentence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble { Silent, Password, /** Off, or not device 8. */ Drive, /** Port 64 is closed. */ Closed, /** It was sent, and may be running. */ Lost, /** Something else is at that address. */ Stranger, /** The last disk is still being written to. */ Writing, /** Its firmware is from before it could be sent a .g64. */ Old, Refused }
impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Trouble::Silent => "your Ultimate isn't answering",
            Trouble::Password => "your Ultimate has a different password",
            Trouble::Drive => "drive A of your Ultimate isn't on as device 8",
            Trouble::Closed => "the DMA service of your Ultimate is off",
            Trouble::Lost => "your Ultimate stopped answering",
            Trouble::Stranger => "what's at that address isn't an Ultimate",
            Trouble::Writing => "your Ultimate is still writing to the last disk",
            Trouble::Old => "your Ultimate can't use this .g64 disk (they need firmware 3.15)",
            Trouble::Refused => "your Ultimate can't use this file",
        })
    }
}
type Done = Result<(), Trouble>;

/// It has to say that it's there within this.
const PRESENT: Duration = Duration::from_secs(2);
/// Changing a setting is quick, but a drive has to read its ROM.
const CHANGED: Duration = Duration::from_secs(10);
/// A big cartridge takes a while to send.
const SENT: Duration = Duration::from_secs(30);
/// Port 64 drops anything bigger without saying so.
const MOST: u64 = 200_000;
const FILL: u16 = 0xff07;
const RUN_DISK: u16 = 0xff0b;
const NAME: u16 = 0xff0e;
const PASSWORD: u16 = 0xff1f;

/// Run on the C64, this queues the keys that load and start what's on the disk.
/// `1 PRINT"{clear}{down}{down}LOAD"CHR$(34)"*"CHR$(34)",8,1{home}";`, then `2` pokes Return, RUN and Return into the keyboard buffer, and `3 NEW`.
const LOADER: &[u8] = b"\x01\x08%\x08\x01\x00\x99\"\x93\x11\x11LOAD\"\xc7(34)\"*\"\xc7(34)\",8,1\x13\";\x00X\x08\x02\x00\x97631,13:\x97632,82:\x97633,85:\x97634,78:\x97635,13:\x97198,5\x00^\x08\x03\x00\xa2\x00\x00\x00";
/// The drives that each disk goes in. If drive A isn't one of them it becomes one. A 1571 stays one for a .d64, though some of those can't load from it.
const DISKS: [(&str, &[&str]); 4] = [("d64", &["1541", "1571"]), ("g64", &["1541", "1571"]), ("d71", &["1571"]), ("d81", &["1581"])];
const SETTINGS: &str = "C64 and Cartridge Settings";
const EXPANSION: [&str; 2] = ["RAM Expansion Unit", "REU Size"];
const SIZES: [&str; 8] = ["128 KB", "256 KB", "512 KB", "1 MB", "2 MB", "4 MB", "8 MB", "16 MB"];

fn is_disk(kind: &str) -> bool { DISKS.iter().any(|d| d.0 == kind) }
/// Whether this is something it can't run, or not yet.
pub fn unfit(file: &Path) -> bool { let kind = extension(file); !is_disk(&kind) && !["prg", "crt", "sid"].contains(&kind.as_str()) }
/// Whether something can be saved on this, which is then lost.
pub fn forgets(file: &Path) -> bool { let kind = extension(file); is_disk(&kind) || kind == "crt" }

/// How it was before something needed it to be different.
#[derive(Clone, Default)]
struct Before { drive: Option<String>, expansion: Option<[String; 2]> }
#[derive(Deserialize)]
struct Drive { enabled: bool, bus_id: u32, #[serde(rename = "type", default)] kind: String }

/// Its clones are the same one, running the same thing.
#[derive(Clone)]
pub struct Ultimate { at: Address, web: ureq::Agent, before: Arc<Mutex<Before>>, given_up: Arc<AtomicBool> }
impl Ultimate {
    pub fn new(at: Address) -> Ultimate {
        // It is on this network, so never through a proxy.
        Ultimate { at, web: ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false).build().into(), before: Arc::default(), given_up: Arc::default() }
    }
    pub fn at(&self) -> &Address { &self.at }
    /// The same one, for running something else. It still knows what hasn't been put back.
    pub fn next(&self) -> Ultimate { Ultimate { given_up: Arc::default(), ..self.clone() } }

    /// Whether it is there and lets us in, and can run a disk if it is to have one.
    pub fn check(&self, disk: bool) -> Done {
        let a = self.drive()?;
        if !disk || a.is_some_and(|a| a.enabled && a.bus_id == 8) { Ok(()) } else { Err(Trouble::Drive) }
    }
    fn drive(&self) -> Result<Option<Drive>, Trouble> {
        #[derive(Deserialize)]
        struct Drives { drives: Vec<BTreeMap<String, serde_json::Value>> }
        let text = self.get("drives").map_err(|t| if t == Trouble::Refused { Trouble::Stranger } else { t })?;
        let all: Drives = serde_json::from_str(&text).map_err(|_| Trouble::Stranger)?;
        Ok(all.drives.into_iter().find_map(|mut d| serde_json::from_value(d.remove("a")?).ok()))
    }
    /// `memory` is an image for a memory expansion. Filling that is slow, so `filled` is told how much of it is done, in percent.
    pub fn start(&self, file: &Path, memory: Option<&Path>, filled: &dyn Fn(usize)) -> Done {
        let done = memory.map_or(Ok(()), |m| self.fill(&read(m)?, filled)).and_then(|_| self.run(file));
        if done.is_err_and(|t| t != Trouble::Lost) { let _ = self.put_back(); }
        done
    }
    /// Has `start` go no further. It still has to be stopped.
    pub fn give_up(&self) { self.given_up.store(true, SeqCst) }
    pub fn given_up(&self) -> bool { self.given_up.load(SeqCst) }
    fn run(&self, file: &Path) -> Done {
        if self.given_up() { return Err(Trouble::Lost) }
        match extension(file).as_str() {
            "prg" => self.send("runners:run_prg", file),
            // It is written over the one in use, which may be from before the app was opened.
            "crt" => self.reboot().and_then(|_| self.send("runners:run_crt", file)),
            "sid" => self.send("runners:sidplay", file),
            "d64" if file.metadata().is_ok_and(|m| m.len() <= MOST) => self.run_disk(&read(file)?),
            // Nothing runs until the disk is in.
            _ => self.insert(file).map_err(|t| if t == Trouble::Lost { Trouble::Silent } else { t }).and_then(|_| self.upload("runners:run_prg", "prg", LOADER)),
        }
    }
    /// Mounting changes the drive if the disk doesn't go in it, so notes what it was.
    fn note_drive(&self, disk: &str) -> Done {
        let goes_in = |drive: &str| DISKS.iter().any(|(kind, drives)| *kind == disk && drives.contains(&drive));
        // Some may not say what it is.
        if let Some(now) = self.drive()?.filter(|d| !d.kind.is_empty() && !goes_in(&d.kind)) { self.before.lock().unwrap().drive.get_or_insert(now.kind); }
        Ok(())
    }
    /// Changes the disk in drive A, and the C64 carries on.
    pub fn insert(&self, disk: &Path) -> Done {
        let kind = extension(disk);
        if !is_disk(&kind) { return Err(Trouble::Refused) }
        if self.given_up() { return Err(Trouble::Lost) }
        self.note_drive(&kind)?;
        // A disk with changes to write gets the same answer as a wrong password, but the password was right a moment ago. It takes about two seconds.
        for _ in 0..8 {
            let done = self.send(&format!("drives/a:mount?type={kind}"), disk);
            if done != Err(Trouble::Password) { return done.map_err(|t| if t == Trouble::Refused && kind == "g64" { Trouble::Old } else { t }) }
            thread::sleep(Duration::from_millis(500))
        }
        Err(Trouble::Writing)
    }
    /// Ends what is running, and undoes what was changed for it. What can't be undone now is left for the next time.
    pub fn stop(&self) -> Done {
        let back = self.put_back();
        self.reboot().and(back)
    }
    /// A reset would leave a cartridge in, and start it again.
    fn reboot(&self) -> Done { self.put("machine:reboot") }
    fn put_back(&self) -> Done {
        let Before { drive, expansion } = self.before.lock().unwrap().clone();
        let drive = drive.map_or(Ok(()), |kind| {
            // The disk in it is for the other kind of drive.
            let _ = self.put("drives/a:remove");
            self.put(&format!("drives/a:set_mode?mode={kind}")).map(|_| self.before.lock().unwrap().drive = None)
        });
        expansion.map_or(Ok(()), |[on, size]| self.expand(&on, &size).map(|_| self.before.lock().unwrap().expansion = None)).and(drive)
    }

    /// Gives the C64 a memory expansion with this in it.
    fn fill(&self, image: &[u8], filled: &dyn Fn(usize)) -> Done {
        const PART: usize = 32 * 1024;
        let Some((size, name)) = SIZES.iter().enumerate().map(|(i, name)| ((128 * 1024) << i, name)).find(|s| s.0 >= image.len()) else { return Err(Trouble::Refused) };
        if self.given_up() { return Err(Trouble::Lost) }
        // What is running could be using it.
        self.reboot()?;
        #[derive(Deserialize)]
        struct Now { #[serde(rename = "C64 and Cartridge Settings")] all: BTreeMap<String, serde_json::Value> }
        let now: Now = serde_json::from_str(&self.get("configs/C64%20and%20Cartridge%20Settings")?).map_err(|_| Trouble::Refused)?;
        let [Some(on), Some(was)] = EXPANSION.map(|e| now.all.get(e).and_then(|v| v.as_str()).map(String::from)) else { return Err(Trouble::Refused) };
        self.before.lock().unwrap().expansion.get_or_insert([on, was]);
        self.expand("Enabled", name)?;
        let mut s = self.port()?;
        for at in (0..size).step_by(PART) {
            if self.given_up() { return Err(Trouble::Lost) }
            let mut part = (at as u32).to_le_bytes()[..3].to_vec();
            part.extend(image.iter().skip(at).take(PART));
            // It still has what was there before.
            part.resize(3 + PART, 0);
            s.write_all(&order(FILL, &part)).map_err(|_| Trouble::Silent)?;
            filled((at + PART) * 100 / size)
        }
        finished(&mut s).map_err(|_| Trouble::Silent)
    }
    fn expand(&self, on: &str, size: &str) -> Done {
        let [a, b] = EXPANSION;
        let ask = self.web.post(self.url("configs")).header("X-Password", &self.at.password).header("Content-Type", "application/json");
        answer(ask.config().timeout_connect(Some(PRESENT)).timeout_global(Some(CHANGED)).build().send(serde_json::json!({ SETTINGS: { a: on, b: size } }).to_string())).map(drop)
    }

    fn url(&self, command: &str) -> String { format!("http://{}:{}/v1/{command}", self.at.host, self.at.web) }
    fn get(&self, what: &str) -> Result<String, Trouble> {
        answer(self.web.get(self.url(what)).header("X-Password", &self.at.password).config().timeout_global(Some(PRESENT)).build().call())
    }
    fn put(&self, command: &str) -> Done {
        answer(self.web.put(self.url(command)).header("X-Password", &self.at.password).config().timeout_connect(Some(PRESENT)).timeout_global(Some(CHANGED)).build().send_empty()).map(drop)
    }
    fn send(&self, command: &str, file: &Path) -> Done { self.upload(command, &extension(file), &read(file)?) }
    fn upload(&self, command: &str, kind: &str, bytes: &[u8]) -> Done {
        const MARK: &str = "----c64diskbox7f3a91";
        // Its own name could have anything in it, and only the ending matters.
        let mut body = format!("--{MARK}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"file.{kind}\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend(bytes);
        body.extend(format!("\r\n--{MARK}--\r\n").bytes());
        let ask = self.web.post(self.url(command)).header("X-Password", &self.at.password).header("Content-Type", format!("multipart/form-data; boundary={MARK}"));
        let reply = ask.config().timeout_connect(Some(PRESENT)).timeout_global(Some(SENT)).build().send(&body[..]);
        let never = matches!(&reply, Err(ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect))) || matches!(&reply, Err(ureq::Error::Io(e)) if e.kind() == ConnectionRefused);
        // Once some of it has gone, there is no telling whether the rest did.
        answer(reply).map(drop).map_err(|t| if t == Trouble::Silent && !never { Trouble::Lost } else { t })
    }

    /// Its older way in, once it has let us in.
    fn port(&self) -> Result<TcpStream, Trouble> {
        let to = (self.at.host.as_str(), self.at.dma).to_socket_addrs().ok().and_then(|mut a| a.find(SocketAddr::is_ipv4)).ok_or(Trouble::Silent)?;
        let mut s = TcpStream::connect_timeout(&to, PRESENT).map_err(|e| if e.kind() == ConnectionRefused { Trouble::Closed } else { Trouble::Silent })?;
        let quiet = |_| Trouble::Silent;
        for t in [s.set_read_timeout(Some(SENT)), s.set_write_timeout(Some(SENT))] { t.map_err(quiet)? }
        if !self.at.password.is_empty() {
            let mut ok = [0];
            s.write_all(&order(PASSWORD, self.at.password.as_bytes())).and_then(|_| s.read_exact(&mut ok)).map_err(quiet)?;
            if ok != [1] { return Err(Trouble::Password) }
        }
        Ok(s)
    }
    fn run_disk(&self, disk: &[u8]) -> Done {
        self.note_drive("d64")?;
        let mut s = self.port()?;
        // It ignores a disk that didn't all arrive.
        s.write_all(&order(RUN_DISK, disk)).map_err(|_| Trouble::Silent)?;
        finished(&mut s).map_err(|_| Trouble::Lost)
    }
}
/// It does things in order, so once it has said its name the rest is done. The name has to be read to its end, or closing cuts the connection off.
fn finished(s: &mut TcpStream) -> std::io::Result<()> {
    let mut length = [0];
    s.write_all(&order(NAME, &[]))?;
    s.read_exact(&mut length)?;
    s.read_exact(&mut vec![0; length[0] as usize])
}
fn read(file: &Path) -> Result<Vec<u8>, Trouble> { fs::read(file).map_err(|_| Trouble::Refused) }
/// A disk's length has a byte more than other lengths.
fn order(command: u16, data: &[u8]) -> Vec<u8> {
    let length = (data.len() as u32).to_le_bytes();
    [&command.to_le_bytes()[..], &length[..if command == RUN_DISK { 3 } else { 2 }], data].concat()
}
/// Only the status counts: it can list an error when all is well.
fn answer(reply: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<String, Trouble> {
    let mut reply = reply.map_err(|_| Trouble::Silent)?;
    match reply.status().as_u16() {
        200..=299 => reply.body_mut().read_to_string().map_err(|_| Trouble::Silent),
        403 => Err(Trouble::Password),
        _ => Err(Trouble::Refused),
    }
}

/// Those that answer on this network: the address of each, and what it says it is.
pub fn find(wait: Duration) -> Vec<(String, String)> { ask_around(([255, 255, 255, 255], 64).into(), wait).unwrap_or_default() }
pub(crate) fn ask_around(to: SocketAddr, wait: Duration) -> std::io::Result<Vec<(String, String)>> {
    #[derive(Deserialize)]
    struct Answer { product: String, your_string: String }
    const AGAIN: Duration = Duration::from_millis(400);
    let s = UdpSocket::bind(("0.0.0.0", 0))?;
    s.set_broadcast(true)?;
    let (end, mut asked, mut found, mut b) = (Instant::now() + wait, None, BTreeMap::new(), [0; 2048]);
    while let Some(left) = end.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
        // Wi-Fi often loses a message to everyone, so keep asking.
        if asked.is_none_or(|a: Instant| a.elapsed() >= AGAIN) { s.send_to(b"jsondiskbox", to)?; asked = Some(Instant::now()) }
        s.set_read_timeout(Some(left.min(AGAIN)))?;
        let Ok((n, from)) = s.recv_from(&mut b) else { continue };
        // Anything could answer, so it has to say our word back.
        if let Ok(a) = serde_json::from_slice::<Answer>(&b[..n]) { if a.your_string == "diskbox" { found.insert(from.ip().to_string(), a.product); } }
    }
    Ok(found.into_iter().collect())
}
