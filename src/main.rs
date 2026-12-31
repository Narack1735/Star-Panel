//! star-panel — read-only monitor of Star Citizen's backend and telemetry connections.
//!
//! It never talks to CIG's servers. It only reads local data:
//!   * /proc/<pid>/fd and /proc/<pid>/net/{tcp,tcp6,udp,udp6} — the game's open sockets
//!   * Game.log — which gRPC services the client opened, the trace (telemetry) stream state
//!
//! The one network action is a normal DNS lookup of the backend hostname the game itself
//! logged, so its sockets can be labelled.
//!
//! With --gui it also reads the game's local Game Telemetry stream (127.0.0.1:2942,
//! TelemetryStream only) while the game has that port open. See telemetry.rs.

// Windows: no console window when double-clicked or started by OpenDeck; the terminal modes
// attach to the console they were started from (see main).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod alerts;
mod blueprints;
mod contracts;
mod kb_backup;
mod keybinds;
mod sticks;
mod stick_import;
mod stick_pack;
mod terminal_read;
mod read_link;
mod capture;
mod about;
mod fuel;
mod landing;
mod datapack;
mod dirs;
mod autoprofile;
mod app;
mod keys;
mod mfd;
mod keyface;
#[cfg(windows)]
mod launcher;
mod layout;
mod names;
mod opendeck;
mod ships;
mod smart;
mod steel;
mod storage;
mod map_view;
mod crash;
mod game_install;
mod wikelo;
mod strip;
mod session;
mod resources;
mod refinery;
mod refinery_calc;
mod crafting;
mod craft_plan;
mod deckbuild;
mod deckstyle;
mod shields;
mod patch;
mod pictures;
mod plugin;
mod telemetry;
mod update;
#[cfg(windows)]
mod mic_win;
mod voice;
mod voice_get;
mod web;
#[cfg(windows)]
mod win;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
#[cfg(unix)]
use std::net::Ipv6Addr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, thread};

const USAGE: &str = "\
star-panel (Star-Panel) — read-only Star Citizen cockpit companion and telemetry monitor

USAGE: star-panel [--log <Game.log>] [--interval <secs>] [--once | --app | --gui [--port <n>]]

  --log <path>      Game.log to follow (default: derived from the running
                    StarCitizen.exe, else ~/Games/star-citizen/.../LIVE/Game.log)
  --interval <s>    refresh period in seconds (default 2)
  --once            print one snapshot and exit (no screen clearing)
  --app             open the dashboard in its own desktop window
  --gui             serve the dashboard at http://127.0.0.1:7942 (this PC only)
  --port <n>        dashboard port for --gui (default 7942)
  --map [place]     open the harvestable map
  --install-plugin  put Star-Panel's keys into OpenDeck";

/// Services whose purpose is telemetry rather than gameplay.
const TELEMETRY_SERVICES: &[&str] = &["trace.v1.TraceService", "analytics.v1.AnalyticsService"];
const MAX_EVENTS: usize = 200;
const TERMINAL_EVENTS: usize = 12;
const DEFAULT_GUI_PORT: u16 = 7942;
const DASHBOARD_HTML: &str = include_str!("../ui/index.html");
/// Local Game Telemetry gRPC server (sc.game.telemetry.v1.GameTelemetryService),
/// present only when "Game Telemetry" is on in Options and you're in the verse.
const GAME_TELEMETRY_PORT: u16 = 2942;

// ---------------------------------------------------------------- args

struct Args {
    log: Option<PathBuf>,
    interval: u64,
    once: bool,
    gui: bool,
    app: bool,
    overlay: bool,
    port: u16,
}

fn parse_args() -> Args {
    let mut a = Args { log: None, interval: 2, once: false, gui: false, app: false, overlay: false, port: DEFAULT_GUI_PORT };
    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--log" => a.log = it.next().map(PathBuf::from),
            "--interval" => {
                a.interval = it.next().and_then(|v| v.parse().ok()).unwrap_or(2).max(1)
            }
            "--once" => a.once = true,
            "--gui" => a.gui = true,
            "--app" => a.app = true,
            "--voice" => a.app = true, // the window, on its Voice page
            "--overlay" => {
                a.app = true;
                a.overlay = true;
            }
            "--port" => a.port = it.next().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_GUI_PORT),
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => {
                eprintln!("unknown argument: {other}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }
    // Windows beginners double-click the .exe: with no arguments, open the window
    if cfg!(windows) && env::args().len() == 1 {
        a.app = true;
    }
    a
}

// ---------------------------------------------------------------- time

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn hms(secs: u64) -> String {
    let s = secs % 86_400;
    format!("{:02}:{:02}:{:02}Z", s / 3600, s % 3600 / 60, s % 60)
}

fn age(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m{:02}s", secs / 60, secs % 60),
        _ => format!("{}h{:02}m", secs / 3600, secs % 3600 / 60),
    }
}

/// "<2026-12-04T20:13:56.434Z> ..." -> "20:13:56Z"
fn log_time(line: &str) -> String {
    line.strip_prefix('<')
        .and_then(|r| r.split_once('>'))
        .and_then(|(ts, _)| ts.split_once('T'))
        .map(|(_, t)| format!("{}Z", t.get(..8).unwrap_or(t)))
        .unwrap_or_else(|| "--:--:--Z".into())
}

// ---------------------------------------------------------------- game process

struct Game {
    pid: u32,
    exe: Option<PathBuf>,
}

#[cfg(windows)]
fn find_game() -> Option<Game> {
    win::find_game().map(|(pid, exe)| Game { pid, exe })
}

#[cfg(unix)]
fn find_game() -> Option<Game> {
    for e in fs::read_dir("/proc").ok()?.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(raw) = fs::read(e.path().join("cmdline")) else { continue };
        let argv0 = String::from_utf8_lossy(raw.split(|&b| b == 0).next().unwrap_or(&[])).into_owned();
        let lower = argv0.to_ascii_lowercase();
        // StarCitizen.exe only, not StarCitizen_Launcher.exe
        if lower.ends_with("\\starcitizen.exe") || lower.ends_with("/starcitizen.exe") {
            return Some(Game { pid, exe: wine_to_unix(&argv0) });
        }
    }
    None
}

#[cfg(unix)]
/// Wine maps Z: to /, so "Z:\home\...\Bin64/StarCitizen.exe" -> "/home/.../Bin64/StarCitizen.exe".
fn wine_to_unix(p: &str) -> Option<PathBuf> {
    let rest = p.strip_prefix("Z:").or_else(|| p.strip_prefix("z:"))?;
    Some(PathBuf::from(rest.replace('\\', "/")))
}

fn default_log(game: Option<&Game>) -> PathBuf {
    if let Some(log) = game
        .and_then(|g| g.exe.as_ref())
        .and_then(|exe| exe.parent()?.parent().map(|live| live.join("Game.log")))
        .filter(|p| p.exists())
    {
        return log;
    }
    #[cfg(windows)]
    {
        win::default_live().join("Game.log")
    }
    #[cfg(unix)]
    {
        let home = env::var("HOME").unwrap_or_default();
        PathBuf::from(home).join(
            "Games/star-citizen/drive_c/Program Files/Roberts Space Industries/StarCitizen/LIVE/Game.log",
        )
    }
}

/// The running game's StarCitizen.exe, if it says where it is.
/// Is the game running (any StarCitizen.exe)?
pub fn game_running() -> bool {
    find_game().is_some()
}

pub fn find_game_exe() -> Option<PathBuf> {
    find_game().and_then(|g| g.exe)
}

/// The LIVE channel folder (blueprints count from LIVE only): beside the running game's channel
/// folder (any drive, Wine paths translated), else the default install.
pub fn live_dir() -> PathBuf {
    if let Some(live) = find_game()
        .and_then(|g| g.exe)
        .and_then(|exe| Some(exe.parent()?.parent()?.parent()?.join("LIVE")))
        .filter(|p| p.is_dir())
    {
        return live;
    }
    default_log(None).parent().map(PathBuf::from).unwrap_or_default()
}

/// Identity of a log file, to notice when the game starts a new one.
#[cfg(unix)]
fn file_id(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.ino()
}
#[cfg(windows)]
fn file_id(meta: &fs::Metadata) -> u64 {
    use std::os::windows::fs::MetadataExt;
    meta.creation_time()
}

// ---------------------------------------------------------------- sockets

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct ConnKey {
    proto: &'static str,
    local: (IpAddr, u16),
    remote: (IpAddr, u16),
}

struct Conn {
    key: ConnKey,
    state: &'static str,
}

#[cfg(unix)]
fn socket_inodes(pid: u32) -> HashSet<u64> {
    let mut set = HashSet::new();
    if let Ok(rd) = fs::read_dir(format!("/proc/{pid}/fd")) {
        for e in rd.flatten() {
            if let Ok(target) = fs::read_link(e.path()) {
                let t = target.to_string_lossy();
                if let Some(n) = t.strip_prefix("socket:[").and_then(|x| x.strip_suffix(']')) {
                    if let Ok(inode) = n.parse() {
                        set.insert(inode);
                    }
                }
            }
        }
    }
    set
}

#[cfg(unix)]
fn tcp_state(code: u8) -> &'static str {
    match code {
        0x01 => "ESTAB",
        0x02 => "SYN_SENT",
        0x03 => "SYN_RECV",
        0x04 => "FIN_WAIT1",
        0x05 => "FIN_WAIT2",
        0x06 => "TIME_WAIT",
        0x07 => "CLOSE",
        0x08 => "CLOSE_WAIT",
        0x09 => "LAST_ACK",
        0x0A => "LISTEN",
        0x0B => "CLOSING",
        _ => "?",
    }
}

/// /proc/net address: hex of native-endian 32-bit words, then ":PORT" in hex.
#[cfg(unix)]
fn parse_addr(s: &str, v6: bool) -> Option<(IpAddr, u16)> {
    let (a, p) = s.split_once(':')?;
    let port = u16::from_str_radix(p, 16).ok()?;
    let ip = if v6 {
        if a.len() != 32 {
            return None;
        }
        let mut bytes = [0u8; 16];
        for i in 0..4 {
            let w = u32::from_str_radix(&a[i * 8..i * 8 + 8], 16).ok()?;
            bytes[i * 4..i * 4 + 4].copy_from_slice(&w.to_ne_bytes());
        }
        let v6 = Ipv6Addr::from(bytes);
        match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        }
    } else {
        IpAddr::V4(Ipv4Addr::from(u32::from_str_radix(a, 16).ok()?.to_ne_bytes()))
    };
    Some((ip, port))
}

#[cfg(windows)]
fn game_connections(pid: u32) -> Vec<Conn> {
    win::tcp_rows()
        .into_iter()
        .filter(|r| r.pid == pid && !r.listening && !r.remote.0.is_unspecified())
        .map(|r| Conn { key: ConnKey { proto: "tcp", local: r.local, remote: r.remote }, state: r.state })
        .collect()
}

#[cfg(windows)]
fn game_telemetry_listener(pid: Option<u32>) -> Option<(IpAddr, bool)> {
    win::tcp_rows()
        .into_iter()
        .find(|r| r.listening && r.local.1 == GAME_TELEMETRY_PORT)
        // by name too: there can be a second StarCitizen.exe, and the first found isn't always the one
        .map(|r| (r.local.0, Some(r.pid) == pid || win::is_game(r.pid)))
}

#[cfg(unix)]
fn game_connections(pid: u32) -> Vec<Conn> {
    let inodes = socket_inodes(pid);
    let mut out = Vec::new();
    for (file, proto, v6) in [("tcp", "tcp", false), ("tcp6", "tcp", true), ("udp", "udp", false), ("udp6", "udp", true)] {
        // the game's own network namespace
        let Ok(text) = fs::read_to_string(format!("/proc/{pid}/net/{file}")) else { continue };
        for line in text.lines().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 10 {
                continue;
            }
            let Ok(inode) = f[9].parse::<u64>() else { continue };
            if inode == 0 || !inodes.contains(&inode) {
                continue;
            }
            let (Some(local), Some(remote)) = (parse_addr(f[1], v6), parse_addr(f[2], v6)) else { continue };
            if remote.0.is_unspecified() && proto == "tcp" {
                continue; // listening sockets
            }
            let state = if proto == "tcp" {
                tcp_state(u8::from_str_radix(f[3], 16).unwrap_or(0))
            } else {
                "-"
            };
            out.push(Conn { key: ConnKey { proto, local, remote }, state });
        }
    }
    out
}

/// Is anything listening on the Game Telemetry port? Returns the listen address and
/// whether the socket belongs to the game. Only reads /proc; never connects.
#[cfg(unix)]
fn game_telemetry_listener(pid: Option<u32>) -> Option<(IpAddr, bool)> {
    // Under Wine, listening sockets are often held by wineserver rather than the .exe,
    // so count wineserver's sockets as the game's too.
    let mut inodes = pid.map(socket_inodes).unwrap_or_default();
    if pid.is_some() {
        if let Ok(rd) = fs::read_dir("/proc") {
            for e in rd.flatten() {
                let Ok(p) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
                if fs::read_to_string(format!("/proc/{p}/comm")).map(|c| c.trim() == "wineserver").unwrap_or(false) {
                    inodes.extend(socket_inodes(p));
                }
            }
        }
    }
    let base = pid.map(|p| format!("/proc/{p}/net")).unwrap_or_else(|| "/proc/net".into());
    for (file, v6) in [("tcp", false), ("tcp6", true)] {
        let Ok(text) = fs::read_to_string(format!("{base}/{file}")) else { continue };
        for line in text.lines().skip(1) {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 10 || f[3] != "0A" {
                continue;
            }
            let Some((ip, port)) = parse_addr(f[1], v6) else { continue };
            if port == GAME_TELEMETRY_PORT {
                let ours = f[9].parse::<u64>().map(|i| inodes.contains(&i)).unwrap_or(false);
                return Some((ip, ours));
            }
        }
    }
    None
}

fn in_v4_net(ip: IpAddr, net: [u8; 4], bits: u32) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
            (u32::from(v4) & mask) == (u32::from(Ipv4Addr::from(net)) & mask)
        }
        _ => false,
    }
}

fn category(remote: (IpAddr, u16), backend: &HashSet<IpAddr>) -> &'static str {
    match describe(remote, backend) {
        d if d.starts_with("CIG") => "backend",
        d if d.starts_with("probably the game") => "game",
        d if d.starts_with("Cloudflare") => "cdn",
        d if d.starts_with("UDP") => "udp",
        d if d.starts_with("local") => "local",
        _ => "unknown",
    }
}

fn describe(remote: (IpAddr, u16), backend: &HashSet<IpAddr>) -> &'static str {
    let (ip, port) = remote;
    if backend.contains(&ip) {
        "CIG gRPC backend (login/social/... + trace & analytics telemetry)"
    } else if ip.is_unspecified() {
        "UDP socket with no fixed peer (sends to many hosts)"
    } else if ip.is_loopback() {
        "local (loopback)"
    } else if [([104, 16, 0, 0], 13), ([104, 24, 0, 0], 14), ([172, 64, 0, 0], 13), ([162, 158, 0, 0], 15)]
        .iter()
        .any(|&(n, b)| in_v4_net(ip, n, b))
    {
        "Cloudflare (CDN / web API)"
    } else if port == 8000 {
        "probably the game server (shard/hub)"
    } else {
        "unknown"
    }
}

// ---------------------------------------------------------------- Game.log

struct Svc {
    first_seen: String,
    channel_uses: u32,
}

#[derive(Default)]
struct LogState {
    path: PathBuf,
    ino: u64,
    offset: u64,
    carry: Vec<u8>,
    env_id: Option<String>,
    endpoint: Option<String>,
    elastic: Option<String>,
    services: BTreeMap<String, Svc>,
    trace_streams: u32,
    last_trace: Option<String>,
    /// "Awarded 500 aUEC" notifications: (unix time, notification number, aUEC, the contract it
    /// was for or ""), the last 200
    awards: VecDeque<(u64, u32, i64, String)>,
    /// contracts just completed, whose payment comes next: (unix time, title)
    completed: VecDeque<(u64, String)>,
}

impl LogState {
    fn new(path: PathBuf) -> Self {
        LogState { path, ..Default::default() }
    }

    /// Read whatever was appended since last call. Returns notable events.
    fn poll(&mut self) -> Vec<String> {
        let mut events = Vec::new();
        let Ok(meta) = fs::metadata(&self.path) else { return events };
        // New file (game restarted, log rotated) or truncated: start over.
        if file_id(&meta) != self.ino || meta.len() < self.offset {
            if self.ino != 0 {
                events.push(format!("{}  Game.log was replaced — new game session", hms(now_secs())));
            }
            *self = LogState { path: self.path.clone(), ino: file_id(&meta), ..Default::default() };
        }
        let Ok(mut f) = File::open(&self.path) else { return events };
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return events;
        }
        let mut buf = std::mem::take(&mut self.carry);
        let start = buf.len();
        match f.read_to_end(&mut buf) {
            Ok(n) => self.offset += n as u64,
            Err(_) => {
                // read again from the same place next time: keep the half line, not what came after it
                buf.truncate(start);
                self.carry = buf;
                return events;
            }
        }
        if buf.len() == start && start == 0 {
            return events;
        }
        // Only process complete lines; keep a trailing partial line for next time.
        let cut = buf.iter().rposition(|&b| b == b'\n').map(|i| i + 1).unwrap_or(0);
        self.carry = buf.split_off(cut);
        for line in String::from_utf8_lossy(&buf).lines() {
            self.line(line, &mut events);
        }
        events
    }

    fn line(&mut self, line: &str, events: &mut Vec<String>) {
        let t = log_time(line);

        if let Some(v) = between(line, "--system-trace-env-id='", "'") {
            self.env_id = Some(v.to_string());
        }
        if let Some(rest) = line.split_once("[Trace] Elastic:") {
            self.elastic = Some(rest.1.trim().to_string());
        }

        if let Some(c) = completed(line) {
            self.completed.push_back(c);
        }
        if let Some((t, id, n)) = award(line) {
            // the log names the contract, and pays it within a second; two at once are paid in order
            while self.completed.front().is_some_and(|(at, _)| t > at + 10) {
                self.completed.pop_front();
            }
            let title = self.completed.pop_front().map(|(_, title)| title).unwrap_or_default();
            self.awards.push_back((t, id, n, title));
            if self.awards.len() > 200 {
                self.awards.pop_front();
            }
        }

        let channel = between(line, "Opening channel for '", "'")
            .map(|s| (s, true))
            .or_else(|| between(line, "Reusing channel for '", "'").map(|s| (s, false)));
        if let Some((full, opened)) = channel {
            let short = full.strip_prefix("sc.external.services.").unwrap_or(full).to_string();
            if let Some(ep) = between(line, "to endpoint ", " ") {
                if self.endpoint.as_deref() != Some(ep) {
                    self.endpoint = Some(ep.to_string());
                }
            }
            let is_new = !self.services.contains_key(&short);
            let svc = self.services.entry(short.clone()).or_insert(Svc { first_seen: t.clone(), channel_uses: 0 });
            svc.channel_uses += 1;
            if is_new {
                let tag = if is_telemetry(&short) { "  [TELEMETRY]" } else { "" };
                let verb = if opened { "opened" } else { "reused" };
                events.push(format!("{t}  gRPC {verb}: {short}{tag}"));
            }
        }

        if line.contains("[CigTrace]") {
            if let Some(res) = line.split_once("<Stream started> Result: ") {
                self.trace_streams += 1;
                let r = res.1.split(" [").next().unwrap_or("").to_string();
                self.last_trace = Some(format!("{t} {r}"));
                events.push(format!("{t}  telemetry trace stream started: {r}"));
            } else if let Some((tag, _)) = line.splitn(3, '<').nth(2).and_then(|r| r.split_once('>')) {
                // the first <...> is the timestamp; the second is the event tag
                events.push(format!("{t}  CigTrace: {tag}"));
            }
        }

        if line.contains("[gRPC]") {
            let l = line.to_ascii_lowercase();
            if ["error", "fail", "unavailable", "deadline", "disconnect"].iter().any(|w| l.contains(w)) {
                let msg: String = line.splitn(2, "> ").nth(1).unwrap_or(line).chars().take(140).collect();
                events.push(format!("{t}  gRPC problem: {msg}"));
            }
        }
    }
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let j = s[i..].find(end)?;
    Some(&s[i..i + j])
}

fn is_telemetry(service: &str) -> bool {
    TELEMETRY_SERVICES.iter().any(|t| service.ends_with(t))
}

/// A payment in the game's log: (unix time, notification number, aUEC). Only the "Added" line counts:
/// the same notification is logged again as it's shown and removed.
fn award(line: &str) -> Option<(u64, u32, i64)> {
    let (ts, rest) = line.strip_prefix('<')?.split_once('>')?;
    let rest = rest.split_once("Added notification \"Awarded ")?.1;
    let (n, rest) = rest.split_once(" aUEC")?;
    let n: i64 = n.chars().filter(|c| !matches!(c, ',' | '.' | ' ' | '\u{a0}')).collect::<String>().parse().ok()?;
    let id = between(rest, "[", "]")?.parse().ok()?;
    Some((unix_time(ts)?, id, n))
}

/// A contract completed in the game's log: (unix time, its title without the game's markup).
fn completed(line: &str) -> Option<(u64, String)> {
    let (ts, rest) = line.strip_prefix('<')?.split_once('>')?;
    let rest = rest.split_once("Added notification \"Contract Complete: ")?.1;
    let raw = rest.split_once("\" [")?.0.trim_end().trim_end_matches(':');
    // <EM4>...</EM4> is colour; [BP]* marks a blueprint reward in some language packs
    let mut title = String::new();
    let mut tag = false;
    for c in raw.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag && !c.is_control() => title.push(c),
            _ => {}
        }
    }
    let title = title.replace("[BP]*", "").replace("[BP]", "");
    Some((unix_time(ts)?, title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()))
}

/// "2026-11-03T23:09:10.506Z" as unix time.
fn unix_time(ts: &str) -> Option<u64> {
    let part = |a: usize, b: usize| ts.get(a..b)?.parse::<i64>().ok();
    let (y, m, d, h, mi, s) = (part(0, 4)?, part(5, 7)?, part(8, 10)?, part(11, 13)?, part(14, 16)?, part(17, 19)?);
    // days since 1970, counting years from March so the leap day comes last
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + d - 1 - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + mi * 60 + s).ok()
}

#[cfg(test)]
mod award_tests {
    use super::*;

    /// As the game logged two hauls handed in together, and one before them.
    #[test]
    fn payments_know_their_contract() {
        let note = |t: &str, what: &str, id: u32| format!(r#"<2026-12-16T{t}Z> [Notice] <SHUDEvent_OnNotification> Added notification "{what}: " [{id}] to queue. New queue size: 1, MissionId: [0]"#);
        let mut l = LogState::default();
        let junior = "Contract Complete: Junior | <EM3>DIRECT</EM3> Medium Haul | CRU-L4 Shallow Fields Station > Everus Harbor <EM4>[BP]*</EM4>";
        for line in [
            note("00:30:00.000", "Awarded 500 aUEC", 3),
            note("00:40:13.996", "Contract Complete: Never paid", 32),
            note("02:32:16.151", junior, 88),
            note("02:32:16.191", "Contract Complete: Senior | Medium Haul | from CRU-L4 Shallow Fields Station", 89),
            note("02:32:16.551", "Awarded 55750 aUEC", 90),
            note("02:32:16.551", "Awarded 345500 aUEC", 91),
        ] {
            l.line(&line, &mut Vec::new());
        }
        let got: Vec<(i64, &str)> = l.awards.iter().map(|a| (a.2, a.3.as_str())).collect();
        assert_eq!(got, [(500, ""), (55_750, "Junior | DIRECT Medium Haul | CRU-L4 Shallow Fields Station > Everus Harbor"), (345_500, "Senior | Medium Haul | from CRU-L4 Shallow Fields Station")]);
    }

    #[test]
    fn payments_in_the_log() {
        let l = r#"<2026-11-03T23:09:10.506Z> [Notice] <SHUDEvent_OnNotification> Added notification "Awarded 345,500 aUEC: " [17] to queue. New queue size: 3, MissionId: [0]"#;
        assert_eq!(award(l), Some((1_793_747_350, 17, 345_500)));
        assert_eq!(award(&l.replace("Added notification", "Action: Next notification")), None, "shown again, not paid again");
        assert_eq!(award("<2026-11-03T23:09:10.506Z> Added notification \"Received Blueprint: X: \" [18]"), None);
        assert_eq!(unix_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_time("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(unix_time("nonsense"), None);
    }
}

// ---------------------------------------------------------------- monitor

struct Monitor {
    log: LogState,
    log_overridden: bool,
    pid: Option<u32>,
    conns: BTreeMap<ConnKey, (&'static str, u64)>, // state, first seen
    backend_for: Option<String>,
    backend_ips: HashSet<IpAddr>,
    events: VecDeque<String>,
    game_telemetry: Option<(IpAddr, bool)>,
}

impl Monitor {
    fn push(&mut self, e: String) {
        self.events.push_back(e);
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
    }

    fn tick(&mut self) {
        let now = now_secs();
        let game = find_game();
        let pid = game.as_ref().map(|g| g.pid);
        if pid != self.pid {
            match pid {
                Some(p) => self.push(format!("{}  StarCitizen.exe found (pid {p})", hms(now))),
                None if self.pid.is_some() => self.push(format!("{}  StarCitizen.exe exited", hms(now))),
                None => {}
            }
            self.pid = pid;
            if !self.log_overridden {
                let p = default_log(game.as_ref());
                if p != self.log.path {
                    self.log = LogState::new(p);
                }
            }
        }

        for e in self.log.poll() {
            self.push(e);
        }

        // Resolve the backend host the game logged, to label its sockets.
        if self.log.endpoint != self.backend_for {
            self.backend_for = self.log.endpoint.clone();
            self.backend_ips = self
                .backend_for
                .as_deref()
                .and_then(|ep| ep.to_socket_addrs().ok())
                .map(|it| it.map(|a| a.ip()).collect())
                .unwrap_or_default();
        }

        let gt = game_telemetry_listener(pid);
        if gt != self.game_telemetry {
            let msg = match gt {
                Some((ip, true)) => format!("Game Telemetry server UP on {ip}:{GAME_TELEMETRY_PORT}"),
                Some((ip, false)) => format!("port {GAME_TELEMETRY_PORT} opened on {ip} by ANOTHER process (not the game)"),
                None => format!("Game Telemetry server on :{GAME_TELEMETRY_PORT} went DOWN"),
            };
            if gt.is_some() || self.game_telemetry.is_some() {
                self.push(format!("{}  {msg}", hms(now)));
            }
            self.game_telemetry = gt;
        }

        // Diff the game's sockets against last tick.
        let current = pid.map(game_connections).unwrap_or_default();
        let mut seen = HashMap::new();
        for c in &current {
            seen.insert(c.key, c.state);
        }
        let first_tick_for_pid = self.conns.is_empty();
        let closed: Vec<ConnKey> = self.conns.keys().filter(|k| !seen.contains_key(k)).copied().collect();
        for k in closed {
            self.conns.remove(&k);
            self.push(format!("{}  - closed {} {}:{}  ({})", hms(now), k.proto, k.remote.0, k.remote.1, describe(k.remote, &self.backend_ips)));
        }
        for (k, st) in seen {
            match self.conns.get_mut(&k) {
                Some(entry) => entry.0 = st,
                None => {
                    self.conns.insert(k, (st, now));
                    if !first_tick_for_pid {
                        self.push(format!("{}  + opened {} {}:{}  ({})", hms(now), k.proto, k.remote.0, k.remote.1, describe(k.remote, &self.backend_ips)));
                    }
                }
            }
        }
    }

    /// Current state as JSON for the dashboard.
    fn json(&self, interval: u64) -> String {
        let now = now_secs();
        let opt = |v: Option<&str>| v.map(js).unwrap_or_else(|| "null".into());
        let tele_on = |t: &str| self.log.services.keys().any(|s| s.ends_with(t));
        let gt = match self.game_telemetry {
            Some((ip, true)) => format!(r#"{{"state":"up","addr":{}}}"#, js(&format!("{ip}:{GAME_TELEMETRY_PORT}"))),
            Some((ip, false)) => format!(r#"{{"state":"other","addr":{}}}"#, js(&format!("{ip}:{GAME_TELEMETRY_PORT}"))),
            None => r#"{"state":"down","addr":null}"#.to_string(),
        };
        let services: Vec<String> = self
            .log
            .services
            .iter()
            .map(|(n, s)| {
                format!(r#"{{"name":{},"since":{},"uses":{},"telemetry":{}}}"#, js(n), js(&s.first_seen), s.channel_uses, is_telemetry(n))
            })
            .collect();
        let conns: Vec<String> = self
            .conns
            .iter()
            .map(|(k, (st, first))| {
                let remote = if k.remote.0.is_unspecified() {
                    "*".to_string()
                } else if k.remote.0.is_ipv6() {
                    format!("[{}]:{}", k.remote.0, k.remote.1)
                } else {
                    format!("{}:{}", k.remote.0, k.remote.1)
                };
                format!(
                    r#"{{"proto":{},"state":{},"remote":{},"local_port":{},"age":{},"category":{},"what":{}}}"#,
                    js(k.proto),
                    js(st),
                    js(&remote),
                    k.local.1,
                    now.saturating_sub(*first),
                    js(category(k.remote, &self.backend_ips)),
                    js(if k.local.1 == GAME_TELEMETRY_PORT && k.remote.0.is_loopback() {
                        "local app reading Game Telemetry (e.g. Star-Panel, SCForge Bridge)"
                    } else {
                        describe(k.remote, &self.backend_ips)
                    })
                )
            })
            .collect();
        let events: Vec<String> = self
            .events
            .iter()
            .map(|e| {
                let (t, msg) = e.split_once("  ").unwrap_or(("", e));
                format!(r#"{{"time":{},"text":{}}}"#, js(t), js(msg.trim()))
            })
            .collect();
        let ips: Vec<String> = self.backend_ips.iter().map(|i| js(&i.to_string())).collect();
        format!(
            r#"{{"now":{},"awards":[{}],"time":{},"interval":{},"pid":{},"log":{},"env":{},"endpoint":{},"backend_ips":[{}],"elastic":{},"telemetry":{{"trace":{},"analytics":{},"streams":{},"last":{}}},"game_telemetry":{},"game_telemetry_port":{},"services":[{}],"connections":[{}],"events":[{}]}}"#,
            now,
            self.log.awards.iter().map(|a| serde_json::to_string(a).unwrap_or_else(|_| "[]".into())).collect::<Vec<_>>().join(","),
            js(&hms(now)),
            interval,
            self.pid.map(|p| p.to_string()).unwrap_or_else(|| "null".into()),
            js(&self.log.path.display().to_string()),
            opt(self.log.env_id.as_deref()),
            opt(self.log.endpoint.as_deref()),
            ips.join(","),
            opt(self.log.elastic.as_deref()),
            tele_on("trace.v1.TraceService"),
            tele_on("analytics.v1.AnalyticsService"),
            self.log.trace_streams,
            opt(self.log.last_trace.as_deref()),
            gt,
            GAME_TELEMETRY_PORT,
            services.join(","),
            conns.join(","),
            events.join(",")
        )
    }

    fn render(&self, interval: u64) -> String {
        let now = now_secs();
        let mut o = String::new();
        let pid = self.pid.map(|p| p.to_string()).unwrap_or_else(|| "not running".into());
        o += &format!("star-panel  {}  |  StarCitizen.exe: {pid}  |  refresh {interval}s  |  read-only\n", hms(now));
        o += &format!("log:       {}\n", self.log.path.display());
        o += &format!("env:       {}\n", self.log.env_id.as_deref().unwrap_or("?"));
        let ips: Vec<String> = self.backend_ips.iter().map(|i| i.to_string()).collect();
        o += &format!(
            "backend:   {}  ->  {}\n",
            self.log.endpoint.as_deref().unwrap_or("?"),
            if ips.is_empty() { "?".into() } else { ips.join(", ") }
        );
        if let Some(e) = &self.log.elastic {
            o += &format!("log sink:  {e}  (CIG internal; the game streams to the backend above)\n");
        }

        let tele: Vec<String> = TELEMETRY_SERVICES
            .iter()
            .map(|t| {
                let on = self.log.services.keys().any(|s| s.ends_with(t));
                format!("{} {}", t.rsplit('.').next().unwrap_or(t), if on { "ON" } else { "not seen" })
            })
            .collect();
        o += &format!(
            "telemetry: {}  |  trace streams started: {}{}\n",
            tele.join(", "),
            self.log.trace_streams,
            self.log.last_trace.as_ref().map(|l| format!(" (last {l})")).unwrap_or_default()
        );

        o += &match self.game_telemetry {
            Some((ip, true)) => format!("game telemetry (local): UP  {ip}:{GAME_TELEMETRY_PORT}  (GameTelemetryService, read by e.g. SCForge Bridge)\n"),
            Some((ip, false)) => format!("game telemetry (local): port {GAME_TELEMETRY_PORT} on {ip} is held by another process, not StarCitizen.exe\n"),
            None => format!("game telemetry (local): not listening on :{GAME_TELEMETRY_PORT}  (Options > FOIP > Game Telemetry off, not in the verse, or disabled by CIG)\n"),
        };
        o += &format!("\ngRPC services ({}):\n", self.log.services.len());
        for (name, s) in &self.log.services {
            let tag = if is_telemetry(name) { "  <- telemetry" } else { "" };
            o += &format!("  {:<55} since {}  x{}{tag}\n", name, s.first_seen, s.channel_uses);
        }

        o += &format!("\nopen connections ({}):\n", self.conns.len());
        o += &format!("  {:<4} {:<11} {:<40} {:>7}  {}\n", "PROT", "STATE", "REMOTE", "SEEN", "WHAT");
        for (k, (st, first)) in &self.conns {
            let remote = if k.remote.0.is_unspecified() {
                format!("* (bound local :{})", k.local.1)
            } else if k.remote.0.is_ipv6() {
                format!("[{}]:{}", k.remote.0, k.remote.1)
            } else {
                format!("{}:{}", k.remote.0, k.remote.1)
            };
            o += &format!(
                "  {:<4} {:<11} {:<40} {:>7}  {}\n",
                k.proto,
                st,
                remote,
                age(now.saturating_sub(*first)),
                describe(k.remote, &self.backend_ips)
            );
        }

        o += "\nrecent events:\n";
        if self.events.is_empty() {
            o += "  (none yet)\n";
        }
        for e in self.events.iter().skip(self.events.len().saturating_sub(TERMINAL_EVENTS)) {
            o += &format!("  {e}\n");
        }
        o
    }
}

/// JSON string literal.
fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\r' => o += "\\r",
            '\t' => o += "\\t",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Run the monitor on its own thread. Sets `port_up` while the game serves Game Telemetry,
/// and hands each new JSON snapshot to `on_tick`.
fn spawn_monitor(
    mut m: Monitor,
    interval: u64,
    port_up: std::sync::Arc<std::sync::atomic::AtomicBool>,
    on_tick: impl Fn(String) + Send + 'static,
) {
    thread::spawn(move || loop {
        m.tick();
        port_up.store(matches!(m.game_telemetry, Some((_, true))), std::sync::atomic::Ordering::Relaxed);
        on_tick(m.json(interval));
        thread::sleep(Duration::from_secs(interval));
    });
}

/// Dashboard: monitor in a background thread, tiny HTTP server on loopback only.
fn serve_gui(m: Monitor, interval: u64, port: u16) {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use std::sync::atomic::AtomicBool;

    let state = Arc::new(Mutex::new(String::from("{}")));
    let live = Arc::new(Mutex::new(telemetry::Live::default()));
    let port_up = Arc::new(AtomicBool::new(false));
    telemetry::spawn(Arc::clone(&live), Arc::clone(&port_up));
    {
        let state = Arc::clone(&state);
        spawn_monitor(m, interval, Arc::clone(&port_up), move |j| {
            if let Ok(mut s) = state.lock() {
                *s = j;
            }
        });
    }

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("could not open 127.0.0.1:{port}: {e}  (try --port <other>)");
            std::process::exit(1);
        }
    };
    println!("Star-Panel dashboard: http://127.0.0.1:{port}   (Ctrl-C to stop)");

    for stream in listener.incoming().flatten() {
        let state = Arc::clone(&state);
        let live = Arc::clone(&live);
        thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            if reader.read_line(&mut request).is_err() {
                return;
            }
            // drain headers
            let mut h = String::new();
            while reader.read_line(&mut h).map(|n| n > 2).unwrap_or(false) {
                h.clear();
            }
            let path = request.split_whitespace().nth(1).unwrap_or("/");
            let (status, ctype, body) = if !request.starts_with("GET ") {
                ("405 Method Not Allowed", "text/plain", "GET only".to_string())
            } else if path == "/" || path == "/index.html" {
                ("200 OK", "text/html; charset=utf-8", DASHBOARD_HTML.to_string())
            } else if path == "/api/live" {
                ("200 OK", "application/json", live.lock().map(|l| l.to_json()).unwrap_or_default())
            } else if path == "/api/state" {
                ("200 OK", "application/json", state.lock().map(|s| s.clone()).unwrap_or_default())
            } else {
                ("404 Not Found", "text/plain", "not found".to_string())
            };
            let mut w = &stream;
            let _ = write!(
                w,
                "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        });
    }
}

fn main() {
    // Windows: print to the terminal we were started from (the program has no console of its own)
    #[cfg(windows)]
    win::attach_console();
    // OpenDeck starts plugins with its own arguments (-port, -pluginUUID, -registerEvent, -info)
    let from_opendeck = opendeck::launched_by_opendeck();
    // a crash leaves a line in logs/crash.log; the window also says so (the plugin only logs: a box
    // popping up from OpenDeck would be a puzzle)
    crash::install(!from_opendeck);
    if from_opendeck {
        let m = Monitor {
            log: LogState::new(default_log(find_game().as_ref())),
            log_overridden: false,
            pid: None,
            conns: BTreeMap::new(),
            backend_for: None,
            backend_ips: HashSet::new(),
            events: VecDeque::new(),
            game_telemetry: None,
        };
        opendeck::run(m, 2);
        return;
    }
    // the harvestable map in Star-Panel's map window (as the window's Map buttons do)
    if let Some(pos) = env::args().position(|a| a == "--map") {
        let place = env::args().nth(pos + 1);
        if !resources::open_map(place.as_deref()) {
            eprintln!("star-panel: the harvestable map wasn't found");
            std::process::exit(1);
        }
        return;
    }
    // the game actions the running game offers now (5.0), and which Star-Panel functions they cover
    if env::args().any(|a| a == "--game-actions") {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
        match rt.block_on(actions::list()) {
            Ok(list) => {
                let ours: std::collections::BTreeSet<&str> = keys::DEFAULTS.iter().map(|(a, _)| *a).collect();
                for (name, cat, hold) in &list {
                    println!("{}\t{name}\t{cat}{}", if ours.contains(name.as_str()) { "both" } else { "game" }, if *hold { "\tholdable" } else { "" });
                }
                for a in ours.iter().filter(|a| !list.iter().any(|(n, _, _)| n == *a)) {
                    println!("keys\t{a}");
                }
                eprintln!("{} game actions, {} Star-Panel functions, {} in both", list.len(), ours.len(), list.iter().filter(|(n, _, _)| ours.contains(n.as_str())).count());
            }
            Err(e) => {
                eprintln!("star-panel: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // what the game's telemetry says now, as Star-Panel reads it: star-panel --telemetry-dump [seconds]
    if let Some(pos) = env::args().position(|a| a == "--telemetry-dump") {
        let secs = env::args().nth(pos + 1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(4);
        let live = std::sync::Arc::new(std::sync::Mutex::new(telemetry::Live::default()));
        let up = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        telemetry::spawn(std::sync::Arc::clone(&live), up);
        thread::sleep(Duration::from_secs(secs));
        let v = live.lock().map(|l| l.to_value()).unwrap_or_default();
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return;
    }
    // one game action, once, for testing: star-panel --game-action v_lights_on [hold ms]
    if let Some(pos) = env::args().position(|a| a == "--game-action") {
        let name = env::args().nth(pos + 1).unwrap_or_default();
        let hold = env::args().nth(pos + 2).and_then(|h| h.parse::<u64>().ok()).map(Duration::from_millis);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
        match rt.block_on(actions::trigger_once(&name, hold)) {
            Ok(said) => println!("{name}: {said}"),
            Err(e) => {
                eprintln!("star-panel: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // put the plugin into OpenDeck, as Options > Deck does
    if env::args().any(|a| a == "--install-plugin") {
        match plugin::place() {
            plugin::Place::NoOpenDeck => {
                eprintln!("star-panel: OpenDeck isn't set up here: install it and start it once first");
                std::process::exit(1);
            }
            plugin::Place::There(v) => println!("star-panel: the plugin is installed already ({v})"),
            plugin::Place::Missing(_) => match plugin::install() {
                Ok(m) => println!("star-panel: {m}"),
                Err(e) => {
                    eprintln!("star-panel: {e}");
                    std::process::exit(1);
                }
            },
        }
        return;
    }
    // move placed OpenDeck keys off the plugin's old single actions (OpenDeck closed)
    if env::args().any(|a| a == "--migrate-deck") {
        match deckbuild::migrate_deck() {
            Ok(m) => println!("{m}"),
            Err(e) => {
                eprintln!("star-panel: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // would this program take that data pack? (tools/package_data.py)
    if let Some(pos) = env::args().position(|a| a == "--check-data") {
        match datapack::check_file(&env::args().nth(pos + 1).unwrap_or_default()) {
            Ok(i) => println!("data pack {} ({}): good", i.pack, i.game),
            Err(e) => {
                eprintln!("star-panel: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // voice control trial: what it makes of recorded speech (--wake <word>, --held = push-to-talk,
    // --heard = what it hears when any words will do, as in training)
    // the speech engine for voice control (packaging/linux/install.sh asks)
    // for a shortcut: the RSI Launcher
    #[cfg(windows)]
    if env::args().any(|a| a == "--launch") {
        if let Err(e) = launcher::start() {
            eprintln!("star-panel: {e}");
            std::process::exit(1);
        }
        return;
    }
    if env::args().any(|a| a == "--get-voice") {
        if let Err(e) = voice_get::in_terminal() {
            eprintln!("star-panel: {e}");
            std::process::exit(1);
        }
        return;
    }
    if env::args().any(|a| a == "--voice-list") {
        voice::print_list();
        return;
    }
    #[cfg(windows)]
    if let Some(pos) = env::args().position(|a| a == "--window-picture") {
        let arg = |k: usize| env::args().nth(pos + k).unwrap_or_default();
        match capture::try_out(&arg(1), &arg(2)) {
            Ok(how) => println!("{how}"),
            Err(e) => {
                eprintln!("star-panel: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(pos) = env::args().position(|a| a == "--voice-test") {
        let held = env::args().any(|a| a == "--held");
        let wake = env::args().skip_while(|a| a != "--wake").nth(1);
        let files: Vec<String> = env::args().skip(pos + 1).take_while(|a| !a.starts_with("--")).collect();
        if let Err(e) = voice::test_files(&files, wake, held, env::args().any(|a| a == "--heard")) {
            eprintln!("star-panel: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(pos) = env::args().position(|a| a == "--strip-preview") {
        let dir = env::args().nth(pos + 1).unwrap_or_else(|| "strip-preview".into());
        strip::preview(&dir);
        println!("wrote touch strip presets to {dir}/");
        return;
    }
    if let Some(pos) = env::args().position(|a| a == "--opendeck-preview") {
        let dir = env::args().nth(pos + 1).unwrap_or_else(|| "opendeck-preview".into());
        opendeck::preview(&dir);
        println!("wrote sample key pictures to {dir}/");
        return;
    }
    let args = parse_args();
    let log_overridden = args.log.is_some();
    let log_path = args.log.clone().unwrap_or_else(|| default_log(find_game().as_ref()));
    let mut m = Monitor {
        log: LogState::new(log_path),
        log_overridden,
        pid: None,
        conns: BTreeMap::new(),
        backend_for: None,
        backend_ips: HashSet::new(),
        events: VecDeque::new(),
        game_telemetry: None,
    };

    if args.app {
        if let Err(e) = app::run(m, args.interval, args.overlay) {
            crash::log(&format!("the window couldn't open: {e}"));
            crash::tell(&format!(
                "Star-Panel's window couldn't open:\n\n{e}\n\nIt needs graphics that support OpenGL 2 or newer. Updating your graphics driver usually fixes this. The details are in {}.",
                crate::dirs::data().join("logs").join("crash.log").display()
            ));
            std::process::exit(1);
        }
        return;
    }
    if args.gui {
        serve_gui(m, args.interval, args.port);
        return;
    }

    loop {
        m.tick();
        let screen = m.render(args.interval);
        if args.once {
            print!("{screen}");
            return;
        }
        // clear screen + home cursor, then draw
        print!("\x1b[2J\x1b[H{screen}");
        thread::sleep(Duration::from_secs(args.interval));
    }
}

#[cfg(all(test, unix))]
mod log_read_tests {
    use super::*;

    /// A read that fails (here: a folder in the log's place) keeps the half line from before.
    #[test]
    fn a_failed_read_keeps_the_half_line() {
        let dir = std::env::temp_dir().join(format!("sp-log-read-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut log = LogState { ino: file_id(&fs::metadata(&dir).unwrap()), carry: b"<2026-12-29T03:58".to_vec(), ..LogState::new(dir.clone()) };
        assert!(log.poll().is_empty());
        assert_eq!((log.carry.as_slice(), log.offset), (b"<2026-12-29T03:58".as_slice(), 0));
        let _ = fs::remove_dir(&dir);
    }
}
