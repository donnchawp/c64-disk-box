//! Stands in for VICE in the window's tests, on any system. The tests build this as a program of its own.
//! What it does besides running for a while is in "x64sc.does", beside it:
//! saves (to the disk it started with), listens (answers its monitor), dims (says what its settings are, all of them 70), late (takes a while to start listening), taken (hangs up and stops listening), brief (soon closes by itself).
use std::{env, fs, io::{BufRead, BufReader, Write}, net::TcpListener, thread::sleep, time::Duration};

fn main() {
    let dir = env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let does = fs::read_to_string(dir.join("x64sc.does")).unwrap_or_default();
    let all: Vec<String> = env::args().skip(1).collect();
    let mut log = fs::File::options().create(true).append(true).open(dir.join("x64sc.log")).unwrap();
    writeln!(log, "started {}", all.join(" ")).unwrap();
    if does.contains("saves") {
        let disk = all.iter().position(|a| a == "-autostart").map(|i| &all[i + 1]).unwrap();
        writeln!(fs::File::options().append(true).open(disk).unwrap(), "saved").unwrap();
    }
    if does.contains("brief") { return sleep(Duration::from_secs(1)) }
    if does.contains("listens") {
        if does.contains("late") { sleep(Duration::from_secs(3)) }
        let port = all.iter().find_map(|a| a.strip_prefix("ip4://")).unwrap();
        let mut door = Some(TcpListener::bind(port).unwrap());
        let (s, _) = door.as_ref().unwrap().accept().unwrap();
        if does.contains("taken") { drop((s, door)); return sleep(Duration::from_secs(30)) }
        for line in BufReader::new(s.try_clone().unwrap()).lines() {
            let Ok(line) = line else { break };
            writeln!(log, "{line}").unwrap();
            if line.contains("MonitorServer") { door = None }
            if let Some(name) = line.strip_prefix("resourceget ").filter(|_| does.contains("dims")) { let _ = (&s).write_all(format!("{}=70\n", name.trim_matches('"')).as_bytes()); }
            if !line.starts_with('x') && (&s).write_all(b"(C:$e5cf) ").is_err() { break }
        }
        drop(door)
    }
    sleep(Duration::from_secs(30))
}
