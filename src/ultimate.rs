//! Runs things on an Ultimate 64 on the local network, through its web API and its older port 64.
use crate::{sides::extension, store::Store};
use anyhow::{bail, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, fs, io::{ErrorKind::ConnectionRefused, Read, Write}, net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket}, path::Path, sync::LazyLock, time::{Duration, Instant}};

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
pub enum Trouble { Silent, Password, /** Off, or not device 8. */ Drive, /** Port 64 is closed. */ Closed, /** It was sent, and may be running. */ Lost, /** Something else is at that address. */ Stranger, Refused }
impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Trouble::Silent => "your Ultimate isn't answering",
            Trouble::Password => "your Ultimate has a different password",
            Trouble::Drive => "drive A of your Ultimate isn't on as device 8",
            Trouble::Closed => "the DMA service of your Ultimate is off",
            Trouble::Lost => "your Ultimate stopped answering",
            Trouble::Stranger => "what's at that address isn't an Ultimate",
            Trouble::Refused => "your Ultimate can't use this file",
        })
    }
}
type Done = Result<(), Trouble>;

/// It has to say that it's there within this.
const PRESENT: Duration = Duration::from_secs(2);
/// A big cartridge takes a while to send.
const SENT: Duration = Duration::from_secs(30);
/// Port 64 drops anything bigger without saying so.
const MOST: u64 = 200_000;
const RUN_DISK: u16 = 0xff0b;
const NAME: u16 = 0xff0e;
const PASSWORD: u16 = 0xff1f;

/// Whether this is something it can't run, or not yet.
pub fn unfit(file: &Path) -> bool {
    match extension(file).as_str() {
        "prg" | "crt" | "sid" => false,
        "d64" => file.metadata().is_ok_and(|m| m.len() > MOST),
        _ => true,
    }
}
/// Whether something can be saved on this, which is then lost.
pub fn forgets(file: &Path) -> bool { ["d64", "crt"].contains(&extension(file).as_str()) }

#[derive(Clone)]
pub struct Ultimate { at: Address, web: ureq::Agent }
impl Ultimate {
    pub fn new(at: Address) -> Ultimate {
        // It is on this network, so never through a proxy.
        Ultimate { at, web: ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false).build().into() }
    }

    /// Whether it is there and lets us in, and can run a disk if it is to have one.
    pub fn check(&self, disk: bool) -> Done {
        #[derive(Deserialize)]
        struct Drive { enabled: bool, bus_id: u32 }
        #[derive(Deserialize)]
        struct Drives { drives: Vec<BTreeMap<String, serde_json::Value>> }
        let ask = self.web.get(self.url("drives")).header("X-Password", &self.at.password).config().timeout_global(Some(PRESENT)).build();
        let text = answer(ask.call()).map_err(|t| if t == Trouble::Refused { Trouble::Stranger } else { t })?;
        let all: Drives = serde_json::from_str(&text).map_err(|_| Trouble::Stranger)?;
        if !disk { return Ok(()) }
        let a = all.drives.into_iter().find_map(|mut d| serde_json::from_value::<Drive>(d.remove("a")?).ok());
        if a.is_some_and(|a| a.enabled && a.bus_id == 8) { Ok(()) } else { Err(Trouble::Drive) }
    }
    pub fn start(&self, file: &Path) -> Done {
        match extension(file).as_str() {
            "prg" => self.send("runners:run_prg", file),
            // It is written over the one in use, which may be from before the app was opened.
            "crt" => self.reboot().and_then(|_| self.send("runners:run_crt", file)),
            "sid" => self.send("runners:sidplay", file),
            "d64" if !unfit(file) => self.run_disk(&read(file)?),
            _ => Err(Trouble::Refused),
        }
    }
    /// Changes the disk in drive A, and the C64 carries on.
    pub fn insert(&self, disk: &Path) -> Done {
        let kind = extension(disk);
        if !["d64", "g64"].contains(&kind.as_str()) { return Err(Trouble::Refused) }
        self.send(&format!("drives/a:mount?type={kind}"), disk)
    }
    /// A reset would leave a cartridge in, and start it again.
    pub fn reboot(&self) -> Done {
        let ask = self.web.put(self.url("machine:reboot")).header("X-Password", &self.at.password).config().timeout_global(Some(PRESENT)).build();
        answer(ask.send_empty()).map(drop)
    }

    fn url(&self, command: &str) -> String { format!("http://{}:{}/v1/{command}", self.at.host, self.at.web) }
    fn send(&self, command: &str, file: &Path) -> Done {
        const MARK: &str = "----c64diskbox7f3a91";
        // Its own name could have anything in it, and only the ending matters.
        let mut body = format!("--{MARK}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"file.{}\"\r\nContent-Type: application/octet-stream\r\n\r\n", extension(file)).into_bytes();
        body.extend(read(file)?);
        body.extend(format!("\r\n--{MARK}--\r\n").bytes());
        let ask = self.web.post(self.url(command)).header("X-Password", &self.at.password).header("Content-Type", format!("multipart/form-data; boundary={MARK}"));
        let reply = ask.config().timeout_connect(Some(PRESENT)).timeout_global(Some(SENT)).build().send(&body[..]);
        let never = matches!(&reply, Err(ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect))) || matches!(&reply, Err(ureq::Error::Io(e)) if e.kind() == ConnectionRefused);
        // Once some of it has gone, there is no telling whether the rest did.
        answer(reply).map(drop).map_err(|t| if t == Trouble::Silent && !never { Trouble::Lost } else { t })
    }

    /// Port 64 is the only way to have a disk start by itself.
    fn run_disk(&self, disk: &[u8]) -> Done {
        let to = (self.at.host.as_str(), self.at.dma).to_socket_addrs().ok().and_then(|mut a| a.find(SocketAddr::is_ipv4)).ok_or(Trouble::Silent)?;
        let mut s = TcpStream::connect_timeout(&to, PRESENT).map_err(|e| if e.kind() == ConnectionRefused { Trouble::Closed } else { Trouble::Silent })?;
        let quiet = |_| Trouble::Silent;
        for t in [s.set_read_timeout(Some(SENT)), s.set_write_timeout(Some(SENT))] { t.map_err(quiet)? }
        if !self.at.password.is_empty() {
            let mut ok = [0];
            s.write_all(&order(PASSWORD, self.at.password.as_bytes())).and_then(|_| s.read_exact(&mut ok)).map_err(quiet)?;
            if ok != [1] { return Err(Trouble::Password) }
        }
        // It does things in order, so once it has said its name the disk is running. The name has to be read to its end, or closing cuts the connection off.
        let mut length = [0];
        // It ignores a disk that didn't all arrive.
        s.write_all(&order(RUN_DISK, disk)).map_err(quiet)?;
        s.write_all(&order(NAME, &[])).and_then(|_| s.read_exact(&mut length)).and_then(|_| s.read_exact(&mut vec![0; length[0] as usize])).map_err(|_| Trouble::Lost)
    }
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
