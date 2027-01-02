use crate::{csdb::*, store::Store};
use anyhow::{bail, Result};
use std::{cell::RefCell, time::{Duration, Instant}};

const RELEASE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<CSDbData><Release><ID>266308</ID><Name>Pipes'n'Lines</Name><Type>C64 Demo</Type><AIUsage>Contains AI generated content</AIUsage>
<ReleaseDay>28</ReleaseDay><ReleaseMonth>11</ReleaseMonth><ReleaseYear>2026</ReleaseYear>
<ReleasedAt><Event><ID>3609</ID><Name>Transmission64 2026</Name></Event></ReleasedAt>
<Rating>9.5</Rating><ScreenShot>https://csdb.dk/gfx/releases/266000/266308.gif</ScreenShot></Release></CSDbData>"#;
const EVENT: &str = r#"<CSDbData><Event><ID>3609</ID><Name>Transmission64 2026</Name><StartDay>28</StartDay><StartMonth>11</StartMonth><StartYear>2026</StartYear>
<Compo><Type>C64 Demo</Type><Releases>
<Release><ID>2</ID><Name>Second</Name><Achievement><Compo>C64 Demo</Compo><Place>2</Place></Achievement></Release>
<Release><ID>1</ID><Name>First</Name><Achievement><Compo>C64 Demo</Compo><Place>1</Place></Achievement><ScreenShot>https://csdb.dk/gfx/releases/0/1.png</ScreenShot></Release>
</Releases></Compo><Compo><Type>Outside Compo</Type><Releases><Release><ID>3</ID><Name>Extra</Name></Release></Releases></Compo></Event></CSDbData>"#;

struct Fake { reply: &'static str, asked: RefCell<Vec<Instant>> }
impl Fetch for Fake {
    fn get(&self, _: &str, _: &str) -> Result<Vec<u8>> {
        self.asked.borrow_mut().push(Instant::now());
        if self.reply.is_empty() { bail!("down") }
        if self.reply == "blocked" { return Err(Blocked.into()) }
        Ok(self.reply.into())
    }
}
fn csdb(reply: &'static str, gap: u64) -> Csdb<Fake> { Csdb::new(Fake { reply, asked: RefCell::default() }, Duration::from_millis(gap)) }
fn store() -> (tempfile::TempDir, Store) { let d = tempfile::tempdir().unwrap(); let s = Store::open(&d.path().join("t.db")).unwrap(); set_contact(&s, "me@example.org").unwrap(); (d, s) }

#[test]
fn reads_date_rating_ai_and_picture() {
    let (d, event) = parse_release(RELEASE).unwrap();
    assert_eq!((d.date.as_deref(), d.rating, d.ai, event), (Some("2026-11-28"), 9.5, true, Some(3609)));
    assert_eq!(d.image_url.as_deref(), Some("https://csdb.dk/gfx/releases/266000/266308.gif"));
    let (d, _) = parse_release("<CSDbData><Release><ID>1</ID><ReleaseYear>1989</ReleaseYear><AIUsage>Contains NO AI generated content</AIUsage></Release></CSDbData>").unwrap();
    assert_eq!((d.date.as_deref(), d.ai), (Some("1989"), false));
}

#[test]
fn competition_lists_places_by_category() {
    let e = parse_event(EVENT).unwrap();
    assert_eq!((e.name.as_str(), e.date.as_deref()), ("Transmission64 2026", Some("2026-11-28")));
    let got: Vec<_> = e.entries.iter().map(|x| (x.compo.as_str(), x.place, x.name.as_str())).collect();
    assert_eq!(got, [("C64 Demo", 1, "First"), ("C64 Demo", 2, "Second"), ("Outside Compo", 0, "Extra")]);
}

#[test]
fn second_lookup_does_not_ask_again() {
    let ((_d, s), mut c) = (store(), csdb(RELEASE, 0));
    c.release(&s, 266308).unwrap();
    assert_eq!(c.release(&s, 266308).unwrap().0.rating, 9.5);
    assert_eq!(c.fetch.asked.borrow().len(), 1);
}

#[test]
fn requests_are_spaced_out() {
    let ((_d, s), mut c) = (store(), csdb(RELEASE, 60));
    for id in 1..=3 { c.release(&s, id).unwrap(); }
    let t = c.fetch.asked.borrow();
    assert!(t.windows(2).all(|w| w[1] - w[0] >= Duration::from_millis(60)));
}

#[test]
fn rubbish_reply_is_an_error_and_is_not_remembered() {
    let ((_d, s), mut c) = (store(), csdb("<html>busy", 0));
    assert!(c.release(&s, 1).is_err() && c.release(&s, 1).is_err());
    assert_eq!(c.fetch.asked.borrow().len(), 2);
    assert!(parse_release("<CSDbData></CSDbData>").is_err());
}

#[test]
fn only_csdb_pictures_are_fetched() {
    assert_eq!(screenshot_name("https://csdb.dk/gfx/releases/266000/266308.gif").as_deref(), Some("266308.gif"));
    for bad in ["https://evil.example/gfx/releases/1/1.png", "https://csdb.dk/gfx/releases/1/../../x.png", "file:///etc/passwd"] {
        assert_eq!(screenshot_name(bad), None, "{bad}");
    }
}

// CSDb's rules: https://csdb.dk/webservice/

#[test]
fn nothing_is_asked_without_a_contact_address() {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("t.db")).unwrap();
    let mut c = csdb(RELEASE, 0);
    assert!(c.release(&s, 1).is_err());
    assert!(c.fetch.asked.borrow().is_empty());
    for bad in ["", "me", "me@example.org\r\nX: y", "a b@example.org"] { assert!(set_contact(&s, bad).is_err(), "{bad:?}") }
    set_contact(&s, " me@example.org ").unwrap();
    assert!(c.release(&s, 1).is_ok());
}

#[test]
fn requests_name_the_program_and_say_how_to_reach_the_user() {
    let a = user_agent("me@example.org");
    assert!(a.starts_with("C64DiskBox/") && a.contains("me@example.org"), "{a}");
}

#[test]
fn when_blocked_it_stops_asking_even_after_a_restart() {
    let (_d, s) = store();
    let mut c = csdb("blocked", 0);
    for id in 1..5 { assert!(c.release(&s, id).is_err()) }
    assert!(c.screenshot(&s, "https://csdb.dk/gfx/releases/0/1.png").is_err());
    assert_eq!(c.fetch.asked.borrow().len(), 1);
    let mut again = csdb(RELEASE, 0);
    assert!(again.release(&s, 1).is_err() && again.fetch.asked.borrow().is_empty());
}

#[test]
fn being_blocked_again_means_a_longer_wait() {
    let waits: Vec<_> = (1..=10).map(wait_when_blocked).collect();
    assert!(waits[0] >= Duration::from_secs(900) && waits.windows(2).all(|w| w[1] >= w[0]) && waits[1] > waits[0]);
}

#[test]
fn when_csdb_is_down_it_waits_before_asking_again() {
    let ((_d, s), mut c) = (store(), csdb("", 0));
    for id in 1..5 { assert!(c.release(&s, id).is_err()) }
    assert_eq!(c.fetch.asked.borrow().len(), 1);
}

/// A web server that gives one reply and returns what it was asked.
fn serve(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    (url, std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut b = [0; 4096];
        let n = s.read(&mut b).unwrap();
        s.write_all(reply.as_bytes()).unwrap();
        String::from_utf8_lossy(&b[..n]).into_owned()
    }))
}

#[test]
fn the_contact_address_is_really_sent() {
    let (url, asked) = serve("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi");
    assert_eq!(Web::default().get(&url, "me@example.org").unwrap(), b"hi");
    let asked = asked.join().unwrap().to_lowercase();
    assert!(asked.contains("user-agent: c64diskbox/") && asked.contains("me@example.org"), "{asked}");
}

#[test]
fn being_told_to_stop_counts_as_blocked() {
    for reply in ["HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n", "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n"] {
        let (url, _h) = serve(reply);
        assert!(Web::default().get(&url, "me@example.org").unwrap_err().is::<Blocked>(), "{reply}");
    }
}

#[test]
fn the_contact_address_never_follows_a_redirect() {
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let reply: &'static str = format!("HTTP/1.1 302 Found\r\nLocation: http://{}/\r\nContent-Length: 0\r\n\r\n", other.local_addr().unwrap()).leak();
    let (url, _h) = serve(reply);
    assert!(Web::default().get(&url, "me@example.org").is_err());
    assert!(other.accept().is_err());
}

#[test]
fn a_page_sent_instead_of_a_picture_is_refused() {
    let ((_d, s), mut c) = (store(), csdb("<html>back soon", 0));
    assert!(c.screenshot(&s, "https://csdb.dk/gfx/releases/0/1.png").is_err());
}

#[test]
fn a_pasted_address_or_number_leads_to_the_right_page() {
    for t in ["https://csdb.dk/event/?id=3485", " http://www.csdb.dk/event/?id=3485&show=all ", "csdb.dk/event/index.php?id=3485", "3485"] { assert_eq!(linked(t), Some(Linked::Event(3485)), "{t}") }
    // Any entry's page says which party it was at.
    assert_eq!(linked("https://csdb.dk/release/?id=266920#comments"), Some(Linked::Release(266920)));
    for t in ["", "X2026", "0", "https://csdb.dk/group/?id=3485", "https://csdb.dk/event/", "https://example.org/event/?id=3485", "https://example.org/csdb.dk/event/?id=3485"] { assert_eq!(linked(t), None, "{t}") }
}

/// Answers one request like a web server would.
fn web_server(status: &'static str, body: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut c = l.accept().unwrap().0;
        let _ = c.read(&mut [0; 4096]);
        let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", body.len());
        let _ = c.write_all(&body);
    });
    at
}

/// It used to be cut short without a word.
#[test]
fn a_reply_that_is_too_long_is_an_error() {
    let web = crate::csdb::Web::default();
    assert_eq!(web.assembly(&web_server("200 OK", vec![1; 16_800_000])).unwrap().len(), 16_800_000);
    assert!(web.assembly(&web_server("200 OK", vec![1; 21_000_000])).is_err());
    assert!(web.get(&web_server("200 OK", vec![1; 8_000_001]), "me@example.org").is_err());
}

#[test]
fn no_files_is_told_from_trouble_and_from_being_told_to_stop() {
    let ask = |status, body: &str| crate::csdb::Web::default().assembly(&web_server(status, body.into())).unwrap_err();
    assert!(ask("500 Oops", r#"{"message":"Directory/file /x/1/ did not exist"}"#).is::<crate::csdb::Absent>());
    let e = ask("500 Oops", "database down");
    assert!(!e.is::<crate::csdb::Absent>() && !e.is::<Blocked>());
    assert!(ask("429 Slow down", "").is::<Blocked>());
}
