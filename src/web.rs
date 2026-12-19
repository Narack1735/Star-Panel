//! Star-Panel on a phone or tablet: a small web server inside the window, on your home network.
//!
//! Off until you turn it on (Options > Phone and tablet). A device pairs once with the 4-digit code
//! the window shows and keeps a key as a cookie; every other request needs that key. The page
//! (web/index.html, built into the program) reads a live stream of what the window knows, about
//! 5 times a second, and its Controls buttons ask the game for its own actions (5.0, Game actions
//! on): no key presses, so the game window needn't be in front.
//!
//! Nothing here goes beyond your network: it serves the devices you pair, and only while it's on.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PORT: u16 = 7942;
const PAGE: &str = include_str!("../web/index.html");
const CARBON: &[u8] = include_bytes!("../data/window/carbon.png");
const CHARACTER: &[u8] = include_bytes!("../data/character.png");
/// Wrong codes in a row before pairing waits a minute.
const TRIES: u32 = 5;

// ---------------------------------------------------------------- the buttons

/// A Controls button: (id, label, the game's action, how it's pressed).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Tap,
    /// held this long in the game (the game's own hold)
    Hold(u32),
    /// held on the screen for a second first: a risky one
    Confirm,
}

pub const BUTTONS: &[(&str, &str, &str, Press)] = &[
    ("gear", "Gear", "v_toggle_landing_system", Press::Tap),
    ("lights", "Lights", "v_lights", Press::Tap),
    ("doors", "Doors", "v_toggle_all_doors", Press::Tap),
    ("locks", "Door locks", "v_toggle_all_doorlocks", Press::Tap),
    ("vtol", "VTOL", "v_vtol_toggle", Press::Tap),
    ("ready", "Flight ready", "v_power_set_on", Press::Tap),
    ("scan", "Scan", "v_scanning_trigger_scan", Press::Hold(1500)),
    ("ping", "Radar ping", "v_invoke_ping", Press::Tap),
    ("mode", "Next mode", "v_operator_mode_cycle_forward", Press::Tap),
    ("atc", "Request landing", "v_atc_request", Press::Tap),
    ("decoy", "Decoy", "v_weapon_countermeasure_decoy_launch", Press::Tap),
    ("noise", "Noise", "v_weapon_countermeasure_noise_launch", Press::Tap),
    ("coupled", "Coupled", "v_ifcs_vector_decoupling_toggle", Press::Tap),
    ("limiter", "Speed limiter", "v_ifcs_speed_limiter_toggle", Press::Tap),
    ("gsafe", "G-safe", "v_ifcs_toggle_gforce_safety", Press::Tap),
    ("lightamp", "Light amp", "v_light_amplification_toggle", Press::Tap),
    ("loadarea", "Loading area", "v_atc_loading_area_request", Press::Tap),
    ("quantum", "Engage quantum", "v_toggle_qdrive_engagement", Press::Confirm),
    ("poweroff", "Power off", "v_power_set_off", Press::Confirm),
];

pub const DEFAULT_BUTTONS: &[&str] = &["gear", "lights", "doors", "locks", "vtol", "ready", "scan", "mode", "atc", "decoy", "noise", "quantum"];

pub fn button(id: &str) -> Option<&'static (&'static str, &'static str, &'static str, Press)> {
    BUTTONS.iter().find(|b| b.0 == id)
}

/// What a button shows under its name, from the ship's state: (text, lit).
pub fn button_state(id: &str, live: &Value) -> (String, bool) {
    let v = live.pointer("/sections/vehicle").filter(|s| s["stale"].as_bool() == Some(false)).map(|s| &s["data"]["state"]);
    let a = live.pointer("/sections/actor").filter(|s| s["stale"].as_bool() == Some(false)).map(|s| &s["data"]["state"]);
    let n = |p: &str| v.and_then(|v| v.pointer(p)).and_then(Value::as_i64);
    let on = |p: &str| v.and_then(|v| v.pointer(p)).and_then(Value::as_bool);
    let word = |x: Option<bool>, yes: &str, no: &str| match x {
        Some(true) => (yes.to_string(), true),
        Some(false) => (no.to_string(), false),
        None => (String::new(), false),
    };
    match id {
        "gear" => match n("/flight/state/gear") {
            Some(1) => ("Up".into(), false),
            Some(2) => ("Lowering".into(), true),
            Some(3) => ("Down".into(), true),
            Some(4) => ("Raising".into(), false),
            _ => (String::new(), false),
        },
        "lights" => word(on("/lights_enabled"), "On", "Off"),
        "doors" => match n("/doors/open_state") {
            Some(1) => ("Open".into(), true),
            Some(2) => ("Closed".into(), false),
            _ => (String::new(), false),
        },
        "locks" => match n("/doors/lock_state") {
            Some(2) => ("Locked".into(), true),
            Some(1) => ("Unlocked".into(), false),
            _ => (String::new(), false),
        },
        "vtol" => match n("/flight/state/vtol") {
            Some(3) => ("On".into(), true),
            Some(1) => ("Off".into(), false),
            Some(_) => ("Moving".into(), true),
            None => (String::new(), false),
        },
        "ready" | "poweroff" => word(on("/power/powerplants"), "Ship on", "Ship off"),
        "coupled" => word(on("/flight/settings/ifcs_coupled/active"), "Coupled", "Decoupled"),
        "limiter" => word(on("/flight/settings/ifcs_speed_limiter/active"), "On", "Off"),
        "gsafe" => word(on("/flight/settings/ifcs_g_safe/active"), "On", "Off"),
        "lightamp" => word(on("/flight/settings/flight_light_amplification"), "On", "Off"),
        "mode" => {
            let m = a.and_then(|a| a.pointer("/operator_mode")).and_then(Value::as_i64);
            let name = match m {
                Some(2) => "Flight",
                Some(3) => "Guns",
                Some(4) => "Turret",
                Some(5) => "Missile",
                Some(6) => "Scan",
                Some(7) => "Mining",
                Some(8) => "Quantum",
                Some(9) => "Refuel",
                Some(11) => "Salvage",
                _ => "",
            };
            (name.to_string(), false)
        }
        "quantum" => match n("/quantum_travel/state") {
            Some(3) => ("Aligning".into(), true),
            Some(4) => ("Traveling".into(), true),
            Some(2) => ("Ready · hold 1 s".into(), false),
            _ => ("Hold 1 s".into(), false),
        },
        "scan" => ("Hold".into(), false),
        _ => (String::new(), false),
    }
}

// ---------------------------------------------------------------- settings

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub key: String,
    pub name: String,
    /// unix seconds
    pub added: u64,
    #[serde(default)]
    pub seen: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub devices: Vec<Device>,
    #[serde(default = "default_buttons")]
    pub buttons: Vec<String>,
}

fn default_buttons() -> Vec<String> {
    DEFAULT_BUTTONS.iter().map(|s| s.to_string()).collect()
}

impl Default for Settings {
    fn default() -> Self {
        Settings { on: false, devices: Vec::new(), buttons: default_buttons() }
    }
}

fn file() -> std::path::PathBuf {
    crate::dirs::config().join("web.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let file = file();
            let _ = crate::dirs::save(&file, b);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)); // device keys
            }
        }
    }
}

/// 128 random bits as hex, from the system's own randomness (std's hash keys are seeded from it).
fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for k in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(k);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

fn new_code() -> String {
    let n = u64::from_str_radix(&random_hex()[..12], 16).unwrap_or(4711) % 10_000;
    format!("{n:04}")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---------------------------------------------------------------- the server

struct Shared {
    settings: Mutex<Settings>,
    /// what the page shows, as the window last published it
    snapshot: Mutex<(u64, String)>,
    ship: Mutex<Option<(Vec<u8>, &'static str)>>,
    code: Mutex<String>,
    /// wrong codes in a row, and when pairing opens again after too many
    tries: Mutex<(u32, Option<Instant>)>,
    stop: AtomicBool,
    running: AtomicBool,
    error: Mutex<Option<String>>,
}

/// The web dashboard, owned by the window.
pub struct Web {
    shared: Arc<Shared>,
    published: Option<Instant>,
}

impl Web {
    pub fn new() -> Self {
        let shared = Arc::new(Shared {
            settings: Mutex::new(Settings::load()),
            snapshot: Mutex::new((0, "{}".into())),
            ship: Mutex::new(None),
            code: Mutex::new(new_code()),
            tries: Mutex::new((0, None)),
            stop: AtomicBool::new(false),
            running: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let mut w = Web { shared, published: None };
        if w.settings().on {
            w.start();
        }
        w
    }

    pub fn settings(&self) -> Settings {
        self.shared.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn set_settings(&mut self, s: Settings) {
        let was = self.settings().on;
        s.save();
        let on = s.on;
        if let Ok(mut x) = self.shared.settings.lock() {
            *x = s;
        }
        match (was, on) {
            (false, true) => self.start(),
            (true, false) => self.stop(),
            _ => {}
        }
    }

    pub fn running(&self) -> bool {
        self.shared.running.load(Ordering::Relaxed)
    }

    pub fn error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|e| e.clone())
    }

    pub fn code(&self) -> String {
        self.shared.code.lock().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn new_code(&self) {
        if let Ok(mut c) = self.shared.code.lock() {
            *c = new_code();
        }
    }

    /// Wanted by the window often; builds and publishes only ~5 times a second, and only while on.
    pub fn due(&mut self) -> bool {
        if !self.running() {
            return false;
        }
        let due = self.published.is_none_or(|t| t.elapsed() >= Duration::from_millis(200));
        if due {
            self.published = Some(Instant::now());
        }
        due
    }

    pub fn publish(&self, snapshot: Value) {
        if let Ok(mut s) = self.shared.snapshot.lock() {
            s.0 += 1;
            s.1 = snapshot.to_string();
        }
    }

    pub fn set_ship(&self, picture: Option<(Vec<u8>, &'static str)>) {
        if let Ok(mut s) = self.shared.ship.lock() {
            *s = picture;
        }
    }

    fn start(&mut self) {
        if self.running() {
            return;
        }
        let listener = match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(l) => l,
            Err(e) => {
                if let Ok(mut x) = self.shared.error.lock() {
                    *x = Some(format!("Port {PORT} is taken ({e}). Is another Star-Panel open?"));
                }
                return;
            }
        };
        let _ = listener.set_nonblocking(true);
        if let Ok(mut x) = self.shared.error.lock() {
            *x = None;
        }
        self.shared.stop.store(false, Ordering::Relaxed);
        self.shared.running.store(true, Ordering::Relaxed);
        let shared = Arc::clone(&self.shared);
        std::thread::Builder::new()
            .name("web".into())
            .spawn(move || {
                while !shared.stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let sh = Arc::clone(&shared);
                            std::thread::spawn(move || handle(stream, &sh));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(150)),
                    }
                }
                shared.running.store(false, Ordering::Relaxed);
            })
            .ok();
    }

    fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }

    /// This PC's address on the home network, for the device to type in.
    pub fn address() -> Option<String> {
        // a UDP socket "connected" to an outside address only picks the route: nothing is sent
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect("192.0.2.1:9").ok()?;
        let ip = s.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then(|| format!("http://{ip}:{PORT}"))
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------- one request

struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.split('?').next()?.to_string();
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? <= 2 {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
        if headers.len() > 60 {
            return None;
        }
    }
    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0).min(4096);
    let mut body = vec![0; len];
    if len > 0 {
        r.read_exact(&mut body).ok()?;
    }
    Some(Request { method, path, headers, body })
}

fn reply(mut s: &TcpStream, status: &str, ctype: &str, body: &[u8], extra: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n{extra}Connection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn json_reply(s: &TcpStream, status: &str, v: Value) {
    reply(s, status, "application/json", v.to_string().as_bytes(), "");
}

/// The device key the request carries (cookie sp=...), if it's a paired one.
fn device(req: &Request, sh: &Shared) -> Option<String> {
    let cookie = req.headers.get("cookie")?;
    let key = cookie.split(';').filter_map(|c| c.trim().strip_prefix("sp=")).next()?.to_string();
    let mut s = sh.settings.lock().ok()?;
    let d = s.devices.iter_mut().find(|d| d.key.len() == 32 && d.key == key)?;
    d.seen = now_secs();
    Some(key)
}

/// A device's name from its browser's description, e.g. "iPad", "Android".
fn device_name(ua: &str) -> String {
    for (k, n) in [("iPad", "iPad"), ("iPhone", "iPhone"), ("Android", "Android"), ("Windows", "Windows PC"), ("Macintosh", "Mac"), ("Linux", "Linux PC"), ("CrOS", "Chromebook")] {
        if ua.contains(k) {
            return n.to_string();
        }
    }
    "Device".into()
}

fn handle(stream: TcpStream, sh: &Shared) {
    let Some(req) = read_request(&stream) else { return };
    let paired = device(&req, sh).is_some();
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => reply(&stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes(), "Content-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; img-src 'self'\r\n"),
        ("GET", "/carbon.png") => reply(&stream, "200 OK", "image/png", CARBON, ""),
        ("GET", "/character.png") => reply(&stream, "200 OK", "image/png", CHARACTER, ""),
        ("GET", "/manifest.json") => reply(
            &stream,
            "200 OK",
            "application/manifest+json",
            json!({ "name": "Star-Panel", "short_name": "Star-Panel", "display": "standalone", "background_color": "#070b11", "theme_color": "#070b11", "start_url": "/" }).to_string().as_bytes(),
            "",
        ),
        ("GET", "/api/me") => json_reply(&stream, "200 OK", json!({ "paired": paired })),
        ("POST", "/api/pair") => pair(&stream, &req, sh),
        _ if !paired => json_reply(&stream, "401 Unauthorized", json!({ "error": "not paired" })),
        ("GET", "/ship") => match sh.ship.lock().ok().and_then(|s| s.clone()) {
            Some((b, t)) => reply(&stream, "200 OK", t, &b, ""),
            None => reply(&stream, "404 Not Found", "text/plain", b"no picture", ""),
        },
        ("GET", "/api/live") => live(stream, sh),
        ("POST", "/api/action") => action(&stream, &req, sh),
        _ => reply(&stream, "404 Not Found", "text/plain", b"not found", ""),
    }
}

fn pair(s: &TcpStream, req: &Request, sh: &Shared) {
    // JSON only: a page elsewhere can't send that without asking first (CORS)
    if !req.headers.get("content-type").is_some_and(|c| c.starts_with("application/json")) {
        return json_reply(s, "415 Unsupported Media Type", json!({ "error": "json only" }));
    }
    {
        let t = sh.tries.lock().map(|t| *t).unwrap_or((0, None));
        if t.1.is_some_and(|until| Instant::now() < until) {
            return json_reply(s, "429 Too Many Requests", json!({ "error": "Too many wrong codes: try again in a minute." }));
        }
    }
    let got: Value = serde_json::from_slice(&req.body).unwrap_or_default();
    let code = got["code"].as_str().unwrap_or("").trim().to_string();
    let right = sh.code.lock().map(|c| *c == code && code.len() == 4).unwrap_or(false);
    if !right {
        if let Ok(mut t) = sh.tries.lock() {
            t.0 += 1;
            if t.0 >= TRIES {
                *t = (0, Some(Instant::now() + Duration::from_secs(60)));
            }
        }
        return json_reply(s, "403 Forbidden", json!({ "error": "That's not the code Star-Panel shows." }));
    }
    let key = random_hex();
    if let Ok(mut st) = sh.settings.lock() {
        st.devices.push(Device { key: key.clone(), name: device_name(req.headers.get("user-agent").map(String::as_str).unwrap_or("")), added: now_secs(), seen: now_secs() });
        st.save();
    }
    if let Ok(mut t) = sh.tries.lock() {
        *t = (0, None);
    }
    if let Ok(mut c) = sh.code.lock() {
        *c = new_code(); // each code pairs one device
    }
    let cookie = format!("Set-Cookie: sp={key}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict\r\n");
    reply(s, "200 OK", "application/json", json!({ "ok": true }).to_string().as_bytes(), &cookie);
}

/// The live stream: the window's snapshot whenever it changes, as server-sent events.
fn live(mut s: TcpStream, sh: &Shared) {
    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n");
    let mut last = 0u64;
    let mut quiet = Instant::now();
    while !sh.stop.load(Ordering::Relaxed) {
        let (n, body) = sh.snapshot.lock().map(|x| x.clone()).unwrap_or_default();
        if n != last {
            last = n;
            quiet = Instant::now();
            if s.write_all(format!("data: {body}\n\n").as_bytes()).is_err() {
                return;
            }
        } else if quiet.elapsed() > Duration::from_secs(15) {
            quiet = Instant::now();
            if s.write_all(b": keep-alive\n\n").is_err() {
                return; // the device went away
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn action(s: &TcpStream, req: &Request, sh: &Shared) {
    if !req.headers.get("content-type").is_some_and(|c| c.starts_with("application/json")) {
        return json_reply(s, "415 Unsupported Media Type", json!({ "error": "json only" }));
    }
    let got: Value = serde_json::from_slice(&req.body).unwrap_or_default();
    let id = got["button"].as_str().unwrap_or("");
    let shown = sh.settings.lock().map(|st| st.buttons.iter().any(|b| b == id)).unwrap_or(false);
    let Some(&(_, label, game, press)) = button(id).filter(|_| shown) else {
        return json_reply(s, "404 Not Found", json!({ "error": "no such button" }));
    };
    let actions = crate::actions::shared();
    if actions.offers(game).is_none() {
        return json_reply(s, "409 Conflict", json!({ "ok": false, "said": "Game actions are off, or the game doesn't offer this one" }));
    }
    let hold = match press {
        Press::Hold(ms) => Some(Duration::from_millis(ms as u64)),
        _ => None,
    };
    if !actions.trigger("web", game, hold) {
        return json_reply(s, "409 Conflict", json!({ "ok": false, "said": "The game doesn't offer this one" }));
    }
    use crate::actions::Answer;
    let (ok, said) = match actions.answer_for("web", game) {
        Some(Answer::Done) => (true, "Done".to_string()),
        Some(Answer::Busy) => (true, "Done".to_string()),
        Some(Answer::Refused(why)) => (false, why.to_string()),
        Some(Answer::NotTaken) => (false, "The game didn't take it".to_string()),
        None => (false, "The game didn't answer".to_string()),
    };
    json_reply(s, "200 OK", json!({ "ok": ok, "said": said, "label": label }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_states_from_the_ship() {
        let live = json!({ "sections": {
            "vehicle": { "stale": false, "data": { "state": { "flight": { "state": { "gear": 3, "vtol": 1 } }, "lights_enabled": true,
                "doors": { "open_state": 2, "lock_state": 2 }, "power": { "powerplants": false }, "quantum_travel": { "state": 4 } } } },
            "actor": { "stale": false, "data": { "state": { "operator_mode": 7 } } } } });
        assert_eq!(button_state("gear", &live), ("Down".into(), true));
        assert_eq!(button_state("lights", &live), ("On".into(), true));
        assert_eq!(button_state("doors", &live), ("Closed".into(), false));
        assert_eq!(button_state("locks", &live), ("Locked".into(), true));
        assert_eq!(button_state("vtol", &live), ("Off".into(), false));
        assert_eq!(button_state("ready", &live), ("Ship off".into(), false));
        assert_eq!(button_state("mode", &live).0, "Mining");
        assert_eq!(button_state("quantum", &live), ("Traveling".into(), true));
        assert_eq!(button_state("gear", &json!({})), (String::new(), false), "no ship: nothing");
        for id in DEFAULT_BUTTONS {
            assert!(button(id).is_some(), "{id}");
        }
        let ids: std::collections::HashSet<&str> = BUTTONS.iter().map(|b| b.0).collect();
        assert_eq!(ids.len(), BUTTONS.len(), "an id twice");
    }

    #[test]
    fn codes_and_keys() {
        let c = new_code();
        assert_eq!(c.len(), 4);
        assert!(c.chars().all(|x| x.is_ascii_digit()));
        let (a, b) = (random_hex(), random_hex());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert_eq!(device_name("Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)"), "iPad");
        assert_eq!(device_name("Mozilla/5.0 (Linux; Android 15; Pixel 9)"), "Android");
    }

    /// The whole way through on a real socket: the page, refused without a key, pairing (a wrong
    /// code, then the right one), the stream with the key, a button that isn't shown.
    #[test]
    #[ignore] // binds port 7942 on all interfaces: cargo test --release -- --ignored web_round_trip
    fn web_round_trip() {
        // its own settings folder: the test pairs a device and must not touch yours
        let dir = std::env::temp_dir().join(format!("sp-web-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        std::env::set_var("APPDATA", &dir);
        let mut w = Web::new();
        w.set_settings(Settings { on: true, devices: vec![], buttons: default_buttons() });
        std::thread::sleep(Duration::from_millis(300));
        assert!(w.running(), "{:?}", w.error());
        let ask = |raw: String| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
            s.set_read_timeout(Some(Duration::from_millis(800))).unwrap();
            s.write_all(raw.as_bytes()).unwrap();
            let mut out = Vec::new();
            let _ = s.read_to_end(&mut out);
            String::from_utf8_lossy(&out).to_string()
        };
        let get = |p: &str, cookie: &str| ask(format!("GET {p} HTTP/1.1\r\nHost: x\r\n{cookie}\r\n"));
        let post = |p: &str, body: &str, cookie: &str| ask(format!("POST {p} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{cookie}\r\n{body}", body.len()));
        assert!(get("/", "").contains("Star-Panel"));
        assert!(get("/api/live", "").starts_with("HTTP/1.1 401"));
        assert!(post("/api/pair", r#"{"code":"0000x"}"#, "").starts_with("HTTP/1.1 403"));
        let code = w.code();
        let r = post("/api/pair", &format!(r#"{{"code":"{code}"}}"#), "");
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
        let key = r.split("sp=").nth(1).unwrap().split(';').next().unwrap().to_string();
        assert_ne!(w.code(), code, "a code pairs one device");
        let cookie = format!("Cookie: sp={key}\r\n");
        w.publish(json!({ "hello": 1 }));
        let stream = get("/api/live", &cookie);
        assert!(stream.contains("text/event-stream") && stream.contains(r#"data: {"hello":1}"#), "{stream}");
        assert!(post("/api/action", r#"{"button":"poweroff"}"#, &cookie).starts_with("HTTP/1.1 404"), "not a shown button");
        let mut off = w.settings();
        off.on = false;
        off.devices.clear();
        w.set_settings(off);
        let _ = std::fs::remove_dir_all(dir);
    }
}
