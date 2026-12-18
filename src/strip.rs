//! The Stream Deck + / + XL touch strip: one 200 x 100 picture per dial, drawn from the game's
//! telemetry (5.0 sections), in the lettering and colours of the deck styles (keyface.rs). Sent to OpenDeck as one full-segment pixmap
//!. Values the game doesn't report are never shown as numbers: a dial for
//! those shows its function, the last step you turned and what pressing does.
//!
//! `star-panel --strip-preview <dir>` draws the preset strips (from `telemetry::sample_50`).

use ab_glyph::{Font, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};

use crate::keyface::{theme, Level as Bar, Rgb, Theme, BLUE, GREEN as OK, GREY as DIM, RED as BAD, VIOLET, WHITE as TEXT, YELLOW as WARN};
use crate::session::Session;
use crate::smart::{Insights, Level};

pub const W: u32 = 200;
pub const H: u32 = 100;

/// Unlit parts (an empty bar): each style has its own.
const TRACK: Rgb = [0x1a, 0x24, 0x31];

/// What the readouts are worked out from: the telemetry, and what the plugin has made of it so far
/// (time left, threat, money earned).
#[derive(Clone, Copy)]
pub struct Src<'a> {
    pub live: &'a Value,
    pub ins: Option<&'a Insights>,
    pub sess: Option<&'a Session>,
}

impl<'a> From<&'a Value> for Src<'a> {
    fn from(live: &'a Value) -> Self {
        Src { live, ins: None, sess: None }
    }
}

/// Which of a dial's controls have a key in the game.
#[derive(Clone, Copy, Debug)]
pub struct Bound {
    pub left: bool,
    pub right: bool,
    pub press: bool,
}

/// One strip segment, ready to draw.
#[derive(Clone, Debug)]
pub enum Seg {
    /// a live value: title, value, unit, bar (0..1), colour, line under it, readout n of m
    Readout { title: String, value: String, unit: String, bar: Option<f64>, col: Rgb, sub: String, page: (usize, usize), low: bool },
    /// a dial that sends game keys; the game doesn't report its value
    Func { title: String, step: Option<i32>, hint: String, value: Option<(String, Rgb)>, bound: Bound },
    /// shield faces round a ship mark, nose up: front, back, left, right (0..1)
    Shields { level: f64, faces: [Option<f64>; 4] },
    /// landing assist: radar altitude (m), vertical speed (m/s, + up), gear down?, sink too fast?
    Landing { alt: f64, vsi: f64, gear: Option<bool>, danger: bool, page: (usize, usize) },
    /// the ship's warning lights: name and state (as the game sends it, 1..6)
    Lights { title: String, lights: Vec<(&'static str, i64)>, page: (usize, usize) },
    /// a sentence, over up to three lines
    Words { title: String, words: String, page: (usize, usize) },
    Empty,
}

// ---------------------------------------------------------------- telemetry -> segment

fn sec<'a>(live: &'a Value, k: &str) -> Option<&'a Value> {
    let x = live.pointer(&format!("/sections/{k}"))?;
    (!x["stale"].as_bool().unwrap_or(true)).then(|| &x["data"])
}
fn num(v: Option<&Value>, p: &str) -> Option<f64> {
    v?.pointer(p)?.as_f64()
}
fn gauge(v: Option<&Value>, p: &str) -> Option<f64> {
    let (c, m) = (num(v, &format!("{p}/current"))?, num(v, &format!("{p}/max"))?);
    (m > 0.0).then(|| (c / m).clamp(0.0, 1.0))
}
fn level_col(x: f64) -> Rgb {
    if x < 0.25 {
        BAD
    } else if x < 0.4 {
        WARN
    } else {
        BLUE
    }
}
fn pct(x: f64) -> String {
    format!("{:.0}", x * 100.0)
}
fn readout(title: &str, value: String, unit: &str, bar: Option<f64>, col: Rgb, sub: String, page: (usize, usize)) -> Seg {
    Seg::Readout { title: title.into(), value, unit: unit.into(), bar, col, sub, page, low: false }
}
/// Something that runs out (0..1): blinks when it's nearly gone.
fn tank(title: &str, x: f64, sub: String, page: (usize, usize)) -> Seg {
    Seg::Readout { title: title.into(), value: pct(x), unit: "%".into(), bar: Some(x), col: level_col(x), sub, page, low: x <= 0.15 }
}
fn no_data(title: &str, page: (usize, usize)) -> Seg {
    readout(title, "—".into(), "", None, DIM, "no data".into(), page)
}

/// The readouts a Readout dial steps through, by group.
pub const READOUTS: &[(&str, &[&str])] = &[
    ("fuel", &["hydrogen", "quantum", "boost"]),
    ("flight", &["speed", "altitude", "heading", "gforce"]),
    // travel: "auto" follows what you're doing (quantum jump, landing, else speed)
    ("travel", &["auto", "qt", "landing"]),
    ("vitals", &["oxygen", "bodytemp", "radiation"]),
    ("needs", &["food", "water"]),
    ("defence", &["shields", "decoys", "noise"]),
    ("hull", &["hull", "threat", "guns", "gungroup"]),
    ("status", &["status"]),
    ("health", &["health", "heart"]),
    ("surroundings", &["outside", "air", "gravity", "pressure"]),
    ("place", &["location", "armistice", "crime"]),
    ("contract", &["timeleft", "objectives", "step"]),
    ("wallet", &["balance", "earned"]),
    ("connection", &["ping", "loss", "serverfps", "fps", "gpu"]),
];

/// The group a Readout dial steps through (the first one if its setting isn't known).
pub fn readouts(group: &str) -> &'static [&'static str] {
    READOUTS.iter().find(|(g, _)| *g == group).unwrap_or(&READOUTS[0]).1
}

/// One readout from the live telemetry. `page` = its place in the dial's list.
pub fn readout_seg<'a>(which: &str, src: impl Into<Src<'a>>, page: (usize, usize)) -> Seg {
    let src = src.into();
    let live = src.live;
    let veh = sec(live, "vehicle").map(|v| &v["state"]);
    let act = sec(live, "actor");
    let wpn = sec(live, "weapons");
    let ins = |p: &str| num(veh, &format!("/flight/instruments/{p}"));
    let time_left = |e: Option<&crate::smart::Eta>| e.map(|e| e.text.clone()).unwrap_or_default();
    match which {
        "hydrogen" => match ins("hydrogen_fuel") {
            Some(x) => tank("H2 FUEL", x, time_left(src.ins.and_then(|i| i.hydrogen.as_ref())), page),
            None => no_data("H2 FUEL", page),
        },
        "quantum" => match ins("quantum_fuel") {
            Some(x) => tank("QT FUEL", x, String::new(), page),
            None => no_data("QT FUEL", page),
        },
        "boost" => match ins("boost/reserves") {
            Some(x) => {
                let engaged = veh.and_then(|v| v.pointer("/flight/instruments/boost/engaged")).and_then(Value::as_bool).unwrap_or(false);
                let mut seg = tank("BOOST", x, if engaged { "boosting".into() } else { String::new() }, page);
                if let Seg::Readout { col, .. } = &mut seg {
                    if x >= 0.995 {
                        *col = OK;
                    }
                }
                seg
            }
            None => no_data("BOOST", page),
        },
        "speed" => match ins("speed") {
            Some(s) => {
                let (v, u) = if s >= 1.0e5 { (format!("{:.0}", s / 1000.0), "km/s") } else { (format!("{s:.0}"), "m/s") };
                let vsi = ins("vertical_speed_indicator").unwrap_or(0.0);
                readout("SPEED", v, u, None, TEXT, format!("climb {vsi:+.0} m/s").replace('-', "−"), page)
            }
            None => no_data("SPEED", page),
        },
        "altitude" => match (ins("radar_altitude"), ins("altitude")) {
            (Some(r), a) if r > 0.0 => {
                let (v, u) = if r >= 10_000.0 { (format!("{:.1}", r / 1000.0), "km") } else { (format!("{r:.0}"), "m") };
                let col = if r < 30.0 { WARN } else { TEXT };
                readout("RADAR ALT", v, u, None, col, a.map(|a| format!("sea level {:.1} km", a / 1000.0)).unwrap_or_default(), page)
            }
            (_, Some(a)) => readout("ALTITUDE", format!("{:.1}", a / 1000.0), "km", None, TEXT, "no radar return".into(), page),
            _ => no_data("ALTITUDE", page),
        },
        "heading" => match ins("heading") {
            Some(h) => readout("HEADING", format!("{:03.0}", h.rem_euclid(360.0)), "°", None, TEXT, compass(h).into(), page),
            None => no_data("HEADING", page),
        },
        "oxygen" => match gauge(act, "/vitals/oxygen") {
            Some(x) => tank("OXYGEN", x, time_left(src.ins.and_then(|i| i.oxygen.as_ref())), page),
            None => no_data("OXYGEN", page),
        },
        "bodytemp" => match num(act, "/vitals/body_temperature/current") {
            Some(t) => {
                let col = if (35.0..=38.5).contains(&t) { OK } else if (33.0..=40.0).contains(&t) { WARN } else { BAD };
                let out = num(act, "/environment/external_temperature").map(|o| format!("outside {o:.0} °C").replace('-', "−")).unwrap_or_default();
                readout("BODY TEMP", format!("{t:.1}"), "°C", None, col, out, page)
            }
            None => no_data("BODY TEMP", page),
        },
        "radiation" => match num(act, "/environment/ambient_radiation_rate") {
            Some(r) => readout("RADIATION", format!("{r:.1}"), "REM/s", None, if r > 0.0 { WARN } else { OK }, if r > 0.0 { "exposed".into() } else { "clear".into() }, page),
            None => no_data("RADIATION", page),
        },
        "food" | "water" => {
            let (t, p) = if which == "food" { ("FOOD", "/vitals/hunger") } else { ("WATER", "/vitals/thirst") };
            match gauge(act, p) {
                Some(x) => tank(t, x, String::new(), page),
                None => no_data(t, page),
            }
        }
        "shields" => match veh.filter(|v| v.pointer("/shields").is_some()) {
            Some(v) => {
                let side = |n: &str| crate::shields::level(v, n);
                Seg::Shields { level: num(Some(v), "/shields/level").unwrap_or(0.0), faces: [side("front"), side("back"), side("left"), side("right")] }
            }
            None => no_data("SHIELDS", page),
        },
        "decoys" | "noise" => {
            let ty = if which == "decoys" { 1 } else { 2 };
            let n = wpn.and_then(|w| w["countermeasures"].as_array()).and_then(|a| a.iter().find(|c| c["type"].as_i64() == Some(ty))).and_then(|c| c["amount"].as_i64());
            let t = if which == "decoys" { "DECOYS" } else { "NOISE" };
            match n {
                Some(n) => readout(t, n.to_string(), "left", None, if n == 0 { BAD } else if n < 6 { WARN } else { TEXT }, String::new(), page),
                None => no_data(t, page),
            }
        }
        "gforce" => match num(veh, "/flight/instruments/g_meter/current") {
            Some(g) => {
                let peak = num(veh, "/flight/instruments/g_meter/max").filter(|m| *m > 0.0).map(|m| format!("max {m:.1} G")).unwrap_or_default();
                let a = g.abs();
                readout("G-FORCE", format!("{g:.1}").replace('-', "−"), "G", None, if a >= 8.0 { BAD } else if a >= 5.0 { WARN } else { TEXT }, peak, page)
            }
            None => no_data("G-FORCE", page),
        },
        "hull" => match num(veh, "/health") {
            Some(x) => tank("HULL", x.clamp(0.0, 1.0), String::new(), page),
            None => no_data("HULL", page),
        },
        "threat" => match src.ins.filter(|_| veh.is_some() || act.is_some()) {
            Some(i) => {
                let (word, col) = match i.threat {
                    Level::Calm => ("CALM", OK),
                    Level::Amber => ("ALERT", WARN),
                    Level::Red => ("DANGER", BAD),
                };
                readout("THREAT", word.into(), "", None, col, i.threat_reason.clone(), page)
            }
            None => no_data("THREAT", page),
        },
        "guns" => match wpn.and_then(|w| w["weapons"].as_array()).filter(|a| !a.is_empty()) {
            Some(all) => {
                let count = |k: &str| all.iter().filter(|g| g[k].as_bool() == Some(true)).count();
                let (ready, powered) = (count("ready_to_fire"), count("is_powered"));
                let col = if ready == all.len() { OK } else if ready == 0 { BAD } else { WARN };
                let sub = if powered < all.len() { format!("{} without power", all.len() - powered) } else if ready == all.len() { "all powered".into() } else { "reloading or hot".into() };
                readout("GUNS READY", format!("{ready}/{}", all.len()), "", None, col, sub, page)
            }
            None => no_data("GUNS READY", page),
        },
        "gungroup" => match gun_group(wpn) {
            Some((name, n)) => readout("WEAPON GROUP", name, "", None, TEXT, if n > 0 { format!("{n} weapon{}", if n == 1 { "" } else { "s" }) } else { String::new() }, page),
            None => no_data("WEAPON GROUP", page),
        },
        "status" => match veh.filter(|v| v.pointer("/annunciators").is_some_and(|a| !a.is_null())) {
            Some(v) => Seg::Lights { title: "SHIP STATUS".into(), lights: LIGHTS.iter().map(|k| (*k, crate::opendeck::annunciator(v, k))).collect(), page },
            None => no_data("SHIP STATUS", page),
        },
        "health" => match gauge(act, "/vitals/health") {
            Some(x) => tank("HEALTH", x, String::new(), page),
            None => no_data("HEALTH", page),
        },
        "heart" => match num(act, "/vitals/heart_rate").filter(|r| *r > 0.0) {
            Some(r) => readout("HEART RATE", format!("{r:.0}"), "bpm", None, if r >= 170.0 { BAD } else if r >= 130.0 { WARN } else { TEXT }, String::new(), page),
            None => no_data("HEART RATE", page),
        },
        "outside" => match num(act, "/environment/external_temperature") {
            Some(t) => {
                let (col, sub) = if t > 45.0 { (BAD, "hot") } else if t < -20.0 { (BLUE, "freezing") } else if (10.0..=30.0).contains(&t) { (OK, "comfortable") } else { (TEXT, "") };
                readout("OUTSIDE", format!("{t:.0}").replace('-', "−"), "°C", None, col, sub.into(), page)
            }
            None => no_data("OUTSIDE", page),
        },
        "air" => match act.and_then(|a| a.pointer("/environment/breathable_atmosphere")).and_then(Value::as_bool) {
            Some(ok) => readout("AIR", if ok { "AIR OK" } else { "NO AIR" }.into(), "", None, if ok { OK } else { BAD }, if ok { "breathable" } else { "keep your helmet on" }.into(), page),
            None => no_data("AIR", page),
        },
        "gravity" => match num(act, "/vitals/gravity") {
            Some(g) => readout("GRAVITY", format!("{g:.2}"), "g", None, TEXT, if g < 0.05 { "weightless".into() } else { String::new() }, page),
            None => no_data("GRAVITY", page),
        },
        "pressure" => match num(act, "/vitals/pressure") {
            Some(p) => readout("PRESSURE", format!("{p:.2}"), "", None, TEXT, if p < 0.05 { "vacuum".into() } else { String::new() }, page),
            None => no_data("PRESSURE", page),
        },
        // where you are, and the law there, come as one block: without it there's nothing to say
        "location" | "armistice" | "crime" => {
            let t = match which {
                "location" => "LOCATION",
                "armistice" => "ARMISTICE",
                _ => "CRIME STAT",
            };
            let Some(a) = act.filter(|a| a.pointer("/state/location").is_some_and(|l| !l.is_null())) else { return no_data(t, page) };
            let safe = a.pointer("/state/location/armistice_zone").and_then(Value::as_bool).unwrap_or(false);
            let crime = a.pointer("/state/crime_stat").and_then(Value::as_i64).unwrap_or(0);
            let law = a.pointer("/state/location/jurisdiction/display_name").and_then(Value::as_str).unwrap_or("").to_string();
            let places: Vec<&str> = a
                .pointer("/state/location/hierarchy")
                .and_then(Value::as_array)
                .map(|h| h.iter().filter_map(|p| p["display_name"].as_str()).filter(|n| !n.is_empty()).collect())
                .unwrap_or_default();
            match which {
                "location" => readout(t, places.last().copied().unwrap_or("unknown").into(), "", None, TEXT, places.iter().rev().nth(1).copied().unwrap_or("").into(), page),
                "armistice" => readout(t, if safe { "YES" } else { "NO" }.into(), "", None, if safe { OK } else { TEXT }, if safe { "weapons locked".into() } else { law }, page),
                _ => readout(t, crime.to_string(), "", None, if crime > 0 { BAD } else { OK }, law, page),
            }
        }
        "timeleft" | "objectives" | "step" => {
            let t = match which {
                "timeleft" => "CONTRACT",
                "objectives" => "OBJECTIVES",
                _ => "NEXT STEP",
            };
            if act.is_none() {
                return no_data(t, page);
            }
            let Some(c) = act.and_then(|a| a.pointer("/state/tracked_contract/details")).filter(|c| !c.is_null()) else {
                return readout(t, "none".into(), "", None, DIM, "no contract tracked".into(), page);
            };
            let title = c["title"].as_str().unwrap_or("").to_string();
            let (done, total) = (num(Some(c), "/objectives_completed").unwrap_or(0.0), num(Some(c), "/objectives_total").unwrap_or(0.0));
            match which {
                "timeleft" => match c["ends_at_unix_ms"].as_i64() {
                    Some(end) => {
                        let left = end / 1000 - crate::now_secs() as i64;
                        let col = if left < 120 { BAD } else if left < 600 { WARN } else { OK };
                        readout(t, if left <= 0 { "TIME UP".into() } else { crate::session::dur(left as f64) }, "", None, col, title, page)
                    }
                    None => readout(t, "no limit".into(), "", None, TEXT, title, page),
                },
                "objectives" if total > 0.0 => readout(t, format!("{done:.0}/{total:.0}"), "", Some(done / total), BLUE, "done".into(), page),
                "objectives" => readout(t, "—".into(), "", None, DIM, title, page),
                _ => Seg::Words { title: t.into(), words: c.pointer("/current_objective/text").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or(title), page },
            }
        }
        "balance" => match num(act, "/state/uec_balance").map(|b| b as i64).filter(|b| *b != 0).or(src.sess.and_then(|s| s.wallet)) {
            Some(b) => readout("WALLET", crate::opendeck::short_money(b), "", None, TEXT, format!("{} aUEC", crate::session::thousands(b)), page),
            None => no_data("WALLET", page),
        },
        "earned" => match src.sess.filter(|s| s.wallet.is_some()) {
            Some(s) => {
                let e = s.earned();
                let (v, col) = match e {
                    0 => ("0".into(), TEXT),
                    e if e > 0 => (format!("+{}", crate::opendeck::short_money(e)), OK),
                    e => (crate::opendeck::short_money(e).replace('-', "−"), BAD),
                };
                readout("THIS SESSION", v, "", None, col, s.per_hour().map(|h| format!("{} an hour", crate::opendeck::short_money(h as i64)).replace('-', "−")).unwrap_or_default(), page)
            }
            None => no_data("THIS SESSION", page),
        },
        "ping" | "loss" | "serverfps" | "fps" | "gpu" => {
            let t = match which {
                "ping" => "PING",
                "loss" => "PACKET LOSS",
                "serverfps" => "SERVER FPS",
                "fps" => "FPS",
                _ => "GPU",
            };
            let d = crate::smart::perf_block(live);
            let by = |bad: bool, warn: bool| if bad { BAD } else if warn { WARN } else { OK };
            let shown = match which {
                "ping" => num(d, "/network/ping_ms").map(|x| (format!("{x:.0}"), "ms", by(x >= 150.0, x >= 80.0), String::new())),
                "loss" => num(d, "/network/packet_loss_percent").map(|x| (format!("{x:.1}"), "%", by(x > 0.0, false), String::new())),
                "serverfps" => num(d, "/server/fps").map(|x| (format!("{x:.0}"), "", by(x < 10.0, x < 20.0), num(d, "/server/hitch_count").map(|h| format!("{h:.0} hitches")).unwrap_or_default())),
                "fps" => num(d, "/fps").map(|x| (format!("{x:.0}"), "", by(x < 25.0, x < 45.0), num(d, "/frame_time_ms").map(|m| format!("{m:.1} ms a frame")).unwrap_or_default())),
                _ => num(d, "/gpu_ms").map(|x| {
                    let gb = |p: &str| num(d, p).unwrap_or(0.0) / 1024.0;
                    let (used, all) = (gb("/vram/used_mb"), gb("/vram/budget_mb"));
                    (format!("{x:.1}"), "ms", by(false, all > 0.0 && used / all > 0.9), if all > 0.0 { format!("memory {used:.1} / {all:.0} GB") } else { String::new() })
                }),
            };
            match shown {
                Some((v, u, col, sub)) => readout(t, v, u, None, col, sub, page),
                None => no_data(t, page),
            }
        }
        "qt" => qt_seg(veh, page),
        "landing" => landing_seg(veh, page),
        "auto" => {
            // quantum while aligning / travelling, landing when low and not landed, else speed
            let qt = num(veh, "/quantum_travel/state").map(|s| s as i64);
            let low = ins("radar_altitude").map(|r| r > 0.0 && r < 300.0).unwrap_or(false);
            let landed = veh.and_then(|v| v.pointer("/flight/state/is_landed")).and_then(Value::as_bool).unwrap_or(false);
            if matches!(qt, Some(3 | 4)) {
                qt_seg(veh, page)
            } else if low && !landed {
                landing_seg(veh, page)
            } else {
                readout_seg("speed", src, page)
            }
        }
        _ => Seg::Empty,
    }
}

/// The ship's warning lights, as its own panel lays them out.
const LIGHTS: [&str; 10] = ["pwr", "wpn", "thr", "shld", "cool", "qdrv", "radr", "prox", "hit", "misl"];

/// The weapon group in use: its name (or number) and how many weapons are in it.
fn gun_group(wpn: Option<&Value>) -> Option<(String, usize)> {
    let w = wpn?;
    let n = w["weapons"].as_array().map(|a| a.iter().filter(|g| g["contained_in_preset"].as_bool() == Some(true)).count()).unwrap_or(0);
    let name = w["preset_name"].as_str().unwrap_or("").trim();
    // an untranslated name ("@ui_...") says less than the number
    if !name.is_empty() && !name.starts_with('@') {
        return Some((name.replace('_', " "), n));
    }
    (n > 0).then(|| (format!("Group {}", w["preset_index"].as_i64().unwrap_or(0) + 1), n))
}

/// Quantum travel: state, ETA, destination, spool.
fn qt_seg(veh: Option<&Value>, page: (usize, usize)) -> Seg {
    use crate::session::{dist, dur};
    let Some(q) = veh.and_then(|v| v.pointer("/quantum_travel")).filter(|q| !q.is_null()) else {
        return no_data("QUANTUM", page);
    };
    let n = |p: &str| q.pointer(p).and_then(Value::as_f64);
    let dest = q.pointer("/destination/display_name").and_then(Value::as_str).unwrap_or("");
    let to = |extra: String| {
        let mut s = if dest.is_empty() { String::new() } else { format!("to {dest}") };
        if !extra.is_empty() {
            s = if s.is_empty() { extra } else { format!("{s} · {extra}") };
        }
        s
    };
    let left = n("/remaining_distance_m").map(dist).unwrap_or_default();
    match n("/state").map(|s| s as i64) {
        Some(4) => {
            let eta = n("/eta_seconds").map(dur).unwrap_or_else(|| "—".into());
            readout("QUANTUM", eta, "", None, VIOLET, to(left), page)
        }
        Some(3) => {
            let cal = n("/calibration_ratio").unwrap_or(0.0);
            readout("ALIGNING", if dest.is_empty() { "—".into() } else { dest.to_string() }, "", Some(cal), WARN, String::new(), page)
        }
        Some(2) => {
            let spool = n("/spool_ratio").unwrap_or(0.0);
            let ready = spool >= 0.995;
            readout(if ready { "QUANTUM" } else { "QT SPOOL" }, if ready { "READY".into() } else { pct(spool) }, if ready { "" } else { "%" }, Some(spool), if ready { OK } else { BLUE }, String::new(), page)
        }
        Some(5) => readout("QUANTUM", "COOLDOWN".into(), "", None, DIM, String::new(), page),
        _ => readout("QUANTUM", "OFF".into(), "", None, DIM, String::new(), page),
    }
}

/// Safe sink rate (m/s) for a radar altitude: generous high up, 3 m/s at touchdown.
pub fn safe_sink(alt: f64) -> f64 {
    (alt / 4.0).clamp(3.0, 25.0)
}

/// Landing assist: radar altitude, vertical speed against the safe sink rate, gear.
fn landing_seg(veh: Option<&Value>, page: (usize, usize)) -> Seg {
    let ins = |p: &str| num(veh, &format!("/flight/instruments/{p}"));
    let Some(alt) = ins("radar_altitude").filter(|r| *r > 0.0) else {
        return readout("LANDING", "—".into(), "", None, DIM, "no radar return".into(), page);
    };
    let vsi = ins("vertical_speed_indicator").unwrap_or(0.0);
    let gear = num(veh, "/flight/state/gear").map(|g| g as i64).filter(|g| *g > 0).map(|g| g == 3 || g == 2);
    let danger = -vsi > safe_sink(alt) && alt < 300.0;
    Seg::Landing { alt, vsi, gear, danger, page }
}

/// A warning shown over a dial's strip segment: label and colour.
pub type Alert = (&'static str, Rgb);

/// The ship's warning lights that matter to a dial: shields and defence react to HIT, counter-
/// measures and targeting to MISL and RADR. None when nothing relevant is lit.
pub fn alert_for(which: &str, readout: bool, live: &Value) -> Option<Alert> {
    let veh = sec(live, "vehicle").map(|v| &v["state"]);
    let powered = veh.and_then(|v| v.pointer("/power/powerplants")).and_then(Value::as_bool).unwrap_or(true);
    let lit = |k: &str| powered && num(veh, &format!("/annunciators/{k}")).map(|x| x as i64 >= 3).unwrap_or(false);
    let shields = matches!(which, "pips_shields") || (readout && matches!(which, "defence" | "hull"));
    let counter = matches!(which, "decoyburst" | "target" | "missiles" | "missiletype" | "subtarget") || (readout && which == "defence");
    if shields && lit("hit") {
        Some(("TAKING HITS", BAD)) // on the shields display, hits come first
    } else if counter && lit("misl") {
        Some(("MISSILE", BAD))
    } else if counter && lit("radr") {
        Some(("LOCKED ON", WARN))
    } else {
        None
    }
}

fn compass(h: f64) -> &'static str {
    const P: [&str; 8] = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"];
    P[(((h.rem_euclid(360.0) + 22.5) / 45.0) as usize) % 8]
}

/// A dial that sends game keys: which, strip title, game action for a left tick, for a right
/// tick, for a press (None = a press does nothing), and the press label.
pub struct DialFunc {
    pub which: &'static str,
    pub title: &'static str,
    pub left: &'static str,
    pub right: &'static str,
    pub press: Option<&'static str>,
    pub press_label: &'static str,
    /// What a left tick does while `left` has no key in the game, and what the strip says then.
    /// The game ships its "previous target" controls without one.
    pub instead: Option<(&'static str, &'static str)>,
}

const fn df(which: &'static str, title: &'static str, left: &'static str, right: &'static str, press: Option<&'static str>, press_label: &'static str) -> DialFunc {
    DialFunc { which, title, left, right, press, press_label, instead: None }
}

impl DialFunc {
    const fn or(mut self, action: &'static str, says: &'static str) -> Self {
        self.instead = Some((action, says));
        self
    }
}

/// What tapping a dial's screen section does, where it does more than a Readout's page turn:
/// (game action held, how long, label). The power dials: all power to that pool ("max" in the
/// game is the increase key held a quarter second).
pub fn dial_tap(which: &str) -> Option<(&'static str, std::time::Duration, &'static str)> {
    let hold = std::time::Duration::from_millis(400);
    match which {
        "pips_weapons" => Some(("v_engineering_assignment_weapons_max", hold, "max")),
        "pips_engines" => Some(("v_engineering_assignment_engine_max", hold, "max")),
        "pips_shields" => Some(("v_engineering_assignment_shields_max", hold, "max")),
        _ => None,
    }
}

/// Every key-sending dial. A press never switches a system off (a press while turning would):
/// the power dials' press resets the power distribution (all pools: the game has no per-pool
/// reset); tapping their screen section gives that pool all the power (dial_tap).
pub const DIAL_FUNCS: &[DialFunc] = &[
    df("pips_engines", "ENGINE POWER", "v_engineering_assignment_engine_decrease", "v_engineering_assignment_engine_increase", Some("v_engineering_assignment_reset"), "reset"),
    df("pips_shields", "SHIELD POWER", "v_engineering_assignment_shields_decrease", "v_engineering_assignment_shields_increase", Some("v_engineering_assignment_reset"), "reset"),
    df("pips_weapons", "WEAPON POWER", "v_engineering_assignment_weapons_decrease", "v_engineering_assignment_weapons_increase", Some("v_engineering_assignment_reset"), "reset"),
    df("laserpower", "LASER POWER", "v_decrease_mining_throttle", "v_increase_mining_throttle", Some("v_toggle_mining_laser_type"), "laser switch"),
    df("spacing", "BEAM SPACING", "v_salvage_decrease_beam_spacing", "v_salvage_increase_beam_spacing", Some("v_salvage_focus_all_heads"), "focus all"),
    df("modifiers", "MODIFIERS", "v_salvage_cycle_modifiers_left", "v_salvage_cycle_modifiers_right", None, ""),
    df("focus", "FOCUS", "v_salvage_focus_left", "v_salvage_focus_right", Some("v_salvage_focus_all_heads"), "focus all"),
    df("zoom", "ZOOM", "v_view_zoom_out", "v_view_zoom_in", None, ""),
    df("convergence", "CONVERGENCE", "v_weapon_convergence_distance_rel_decrease", "v_weapon_convergence_distance_rel_increase", None, ""),
    df("decoyburst", "DECOY BURST", "v_weapon_countermeasure_decoy_burst_decrease", "v_weapon_countermeasure_decoy_burst_increase", Some("v_weapon_countermeasure_decoy_launch"), "launch decoy"),
    df("missiles", "MISSILES", "v_weapon_decrease_max_missiles", "v_weapon_increase_max_missiles", Some("v_weapon_cycle_missile_fwd"), "next type"),
    df("target", "TARGET", "v_target_cycle_hostile_back", "v_target_cycle_hostile_fwd", Some("v_target_unlock"), "clear lock").or("v_target_cycle_attacker_fwd", "left: attackers"),
    df("subtarget", "SUB-TARGET", "v_target_cycle_subitem_back", "v_target_cycle_subitem_fwd", Some("v_target_cycle_subitem_reset"), "main target").or("v_target_cycle_subitem_fwd", "both ways: next"),
    df("friendlies", "FRIENDLIES", "v_target_cycle_friendly_back", "v_target_cycle_friendly_fwd", Some("v_target_unlock"), "clear lock").or("v_target_cycle_friendly_fwd", "both ways: next"),
    df("speedlimit", "SPEED LIMITER", "v_ifcs_speed_limiter_decrement", "v_ifcs_speed_limiter_increment", Some("v_ifcs_speed_limiter_toggle"), "on/off"),
    df("accel", "ACCEL LIMIT", "v_accel_range_decrement", "v_accel_range_increment", None, ""),
    df("weapongroup", "WEAPON GROUP", "v_weapon_preset_prev", "v_weapon_preset_next", None, ""),
    df("missiletype", "MISSILE TYPE", "v_weapon_cycle_missile_back", "v_weapon_cycle_missile_fwd", Some("v_toggle_missile_mode"), "missile mode"),
    df("screens", "SHIP SCREENS", "v_mfd_interact_cycle_backwards_short", "v_mfd_interact_cycle_forwards_short", Some("v_mfd_soft_select_mfd_primary_short"), "main screen"),
    df("walkspeed", "WALK SPEED", "fixed_speed_decrement", "fixed_speed_increment", Some("walk"), "walk/run"),
    df("weapon", "WEAPON", "prevweapon", "nextweapon", Some("reload"), "reload"),
    df("handtractor", "HAND TRACTOR", "tractor_beam_decrease_distance", "tractor_beam_increase_distance", Some("tractor_beam_detach"), "let go"),
    df("bombrange", "BOMB RANGE", "v_weapon_bombing_hud_range_decrease", "v_weapon_bombing_hud_range_increase", Some("v_weapon_bombing_hud_range_reset"), "reset range"),
    df("tractor", "TRACTOR", "tractor_beam_vehicle_decrease_distance", "tractor_beam_vehicle_increase_distance", None, ""),
    df("turret", "TURRET", "turret_remote_cycle_prev", "turret_remote_cycle_next", Some("turret_remote_exit"), "exit turret"),
    df("tlimiter", "LIMITER", "turret_limiter_rel_decrease", "turret_limiter_rel_increase", Some("turret_limiter_toggle"), "limiter on/off"),
    df("zeroing", "ZEROING", "weapon_zeroing_decrease", "weapon_zeroing_increase", None, ""),
    df("power", "POWER", "v_power_throttle_down", "v_power_throttle_up", None, ""),
];

pub fn dial_func(which: &str) -> &'static DialFunc {
    DIAL_FUNCS.iter().find(|d| d.which == which).unwrap_or(&DIAL_FUNCS[0])
}

/// A key-sending dial. `step` = the ticks of the last turn (shown briefly, then None). A few
/// functions have a related live value (decoy burst: decoys left).
pub fn func_seg<'a>(which: &str, src: impl Into<Src<'a>>, step: Option<i32>, bound: Bound) -> Seg {
    let src = src.into();
    let d = dial_func(which);
    let value = match which {
        "decoyburst" => match readout_seg("decoys", src, (1, 1)) {
            Seg::Readout { value, col, .. } if value != "—" => Some((format!("{value} decoys"), col)),
            _ => None,
        },
        "weapongroup" => gun_group(sec(src.live, "weapons")).map(|(name, _)| (name, TEXT)),
        "speedlimit" => sec(src.live, "vehicle")
            .and_then(|v| v.pointer("/state/flight/settings/ifcs_speed_limiter"))
            .filter(|l| l["enabled"].as_bool() == Some(true))
            .map(|l| if l["active"].as_bool() == Some(true) { ("ON".into(), OK) } else { ("OFF".into(), DIM) }),
        _ => None,
    };
    let mut hints = Vec::new();
    if let Some((_, says)) = d.instead.filter(|_| !bound.left) {
        hints.push(says.to_string());
    }
    if d.press.is_some() {
        hints.push(format!("press: {}", if bound.press { d.press_label } else { "not bound" }));
    }
    if let Some((_, _, tap)) = dial_tap(which) {
        hints.push(format!("tap: {tap}"));
    }
    let bound = Bound { left: bound.left || d.instead.is_some() && bound.right, ..bound };
    Seg::Func { title: d.title.into(), step, hint: hints.join(" · "), value, bound }
}

// ---------------------------------------------------------------- drawing

fn put(img: &mut RgbaImage, x: i32, y: i32, c: Rgb, a: f32) {
    if x < 0 || y < 0 || x as u32 >= img.width() || y as u32 >= img.height() || a <= 0.0 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    for k in 0..3 {
        p.0[k] = (p.0[k] as f32 * (1.0 - a) + c[k] as f32 * a).round() as u8;
    }
}

fn rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, c: Rgb, a: f32) {
    for yy in y..y + h {
        for xx in x..x + w {
            put(img, xx, yy, c, a);
        }
    }
}

/// A picture being drawn in a style's lettering and colours. Sizes are in Modern's terms (the
/// other styles' lettering runs wider or narrower: `Theme::text`).
struct Pen {
    img: RgbaImage,
    t: &'static Theme,
}

/// Where text sits from its x.
#[derive(Clone, Copy)]
enum At {
    Left,
    Middle,
    Right,
}

impl Pen {
    fn tone(&self, c: Rgb) -> Rgb {
        if c == TRACK { self.t.dark[0] } else { self.t.tone(c) }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb, a: f32) {
        let c = self.tone(c);
        rect(&mut self.img, x, y, w, h, c, a);
    }

    fn width(&self, s: &str, size: f32) -> f32 {
        let f = self.t.lettering();
        let sf = f.as_scaled(PxScale::from(size * self.t.text));
        s.chars().map(|ch| sf.h_advance(f.glyph_id(ch))).sum()
    }

    /// The largest size up to `size` at which `s` fits `max`.
    fn fitting(&self, s: &str, size: f32, max: f32) -> f32 {
        let w = self.width(s, size);
        if w > max { size * max / w } else { size }
    }

    /// Height of a capital at this size.
    fn cap(&self, size: f32) -> f32 {
        let (f, px) = (self.t.lettering(), size * self.t.text);
        f.outline_glyph(f.glyph_id('H').with_scale(PxScale::from(px))).map(|g| g.px_bounds().height()).unwrap_or(px * 0.6)
    }

    /// Text with its capitals centred on cy, shrunk to fit `max`. Returns its size and width.
    fn text(&mut self, s: &str, size: f32, (x, cy): (f32, f32), at: At, c: Rgb, max: f32) -> (f32, f32) {
        let size = self.fitting(s, size, max);
        let w = self.width(s, size);
        let x = match at {
            At::Left => x,
            At::Middle => x - w / 2.0,
            At::Right => x - w,
        };
        let (c, base) = (self.tone(c), cy + self.cap(size) / 2.0);
        if self.t.glow > 0.0 {
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                self.glyphs(s, size, x + dx, base + dy, c, 0.3 * self.t.glow);
            }
        }
        self.glyphs(s, size, x, base, c, 1.0);
        (size, w)
    }

    fn glyphs(&mut self, s: &str, size: f32, mut x: f32, base: f32, c: Rgb, a: f32) {
        let f = self.t.lettering();
        let px = PxScale::from(size * self.t.text);
        let sf = f.as_scaled(px);
        for ch in s.chars() {
            let id = f.glyph_id(ch);
            if let Some(g) = f.outline_glyph(id.with_scale_and_position(px, ab_glyph::point(x, base))) {
                let b = g.px_bounds();
                g.draw(|ox, oy, cov| put(&mut self.img, b.min.x as i32 + ox as i32, b.min.y as i32 + oy as i32, c, cov.min(1.0) * a));
            }
            x += sf.h_advance(id);
        }
    }

    /// The segment's title, and for a Readout dial which of its readouts this is (dots, top right).
    fn title(&mut self, s: &str, page: (usize, usize)) {
        let dots = if page.1 > 1 { page.1 as i32 } else { 0 };
        self.text(s, 21.0, (14.0, 18.0), At::Left, TEXT, (W as i32 - 28 - dots * 9) as f32 - if dots > 0 { 6.0 } else { 0.0 });
        for k in 0..dots {
            let on = k as usize + 1 == page.0;
            self.rect(W as i32 - 11 - (dots - k) * 9, 15, 5, 5, if on { TEXT } else { DIM }, if on { 1.0 } else { 0.45 });
        }
    }

    /// A big value with its unit on the same line; returns where it ends.
    fn value(&mut self, v: &str, unit: &str, size: f32, cy: f32, c: Rgb, max: f32) -> f32 {
        const UNIT: f32 = 22.0;
        let uw = if unit.is_empty() { 0.0 } else { self.width(unit, UNIT) + 5.0 };
        let (size, w) = self.text(v, size, (14.0, cy), At::Left, c, max - uw);
        if !unit.is_empty() {
            let y = cy + (self.cap(size) - self.cap(UNIT)) / 2.0; // on the same line
            self.text(unit, UNIT, (14.0 + w + 5.0, y), At::Left, DIM, 70.0);
        }
        14.0 + w + uw
    }

    /// A level along the bottom, drawn as the style draws levels on its keys.
    fn bar(&mut self, b: f64, c: Rgb) {
        let (x, y, w, h) = (14, 75, W as i32 - 28, 11);
        let full = (w as f64 * b.clamp(0.0, 1.0)).round() as i32;
        match self.t.level {
            Bar::Blocks => {
                // lit blocks; any level at all lights the first
                let n = 18;
                let lit = if b > 0.0 { ((b * n as f64).round() as i32).clamp(1, n) } else { 0 };
                for k in 0..n {
                    let (x0, x1) = (x + k * (w + 2) / n, x + (k + 1) * (w + 2) / n - 2);
                    self.rect(x0, y, x1 - x0, h, if k < lit { c } else { TRACK }, 1.0);
                }
            }
            Bar::Slot => {
                // a machined slot: dark edge above, light edge below
                self.rect(x - 2, y - 2, w + 4, h + 4, [0, 0, 0], 0.7);
                self.rect(x - 2, y + h + 1, w + 4, 1, [0xc8, 0xd0, 0xd8], 0.4);
                self.rect(x, y, w, h, TRACK, 1.0);
                self.rect(x, y, full, h, c, 1.0);
                self.rect(x, y, full, 3, [255, 255, 255], 0.22);
            }
            _ => {
                self.rect(x, y, w, h, TRACK, 1.0);
                self.rect(x, y, full, h, c, 1.0);
            }
        }
    }
}

/// Words over up to `rows` lines no wider than `max`; what doesn't fit ends in "…".
fn wrap(pen: &Pen, s: &str, size: f32, max: f32, rows: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for word in s.split_whitespace() {
        let full = out.len() == rows;
        let last = out.last_mut().unwrap();
        let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if last.is_empty() || pen.width(&longer, size) <= max {
            *last = longer;
        } else if full {
            while !last.is_empty() && pen.width(&format!("{last}…"), size) > max {
                last.pop();
            }
            *last = format!("{}…", last.trim_end());
            break;
        } else {
            out.push(word.to_string());
        }
    }
    out
}

/// Draw one segment in a deck style. `flash_on` = the blink is in its lit phase; `alert` = a
/// warning over the segment (blinking frame and a banner along the bottom).
pub fn render(seg: &Seg, style: &str, flash_on: bool, alert: Option<Alert>) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(W, H, Rgba([0, 0, 0, 255]));
    background(&mut img, style);
    let mut p = Pen { img, t: theme(style) };
    let (wide, mid) = (W as f32 - 28.0, W as f32 / 2.0);
    match seg {
        Seg::Empty => {}
        Seg::Readout { title, value, unit, bar, col, sub, page, low } => {
            let flash = *low && flash_on;
            if flash {
                frame(&mut p, BAD, 4);
            }
            let c = if flash { BAD } else { *col };
            p.title(title, *page);
            let end = p.value(value, unit, 48.0, 48.0, c, wide);
            match bar {
                Some(b) => {
                    p.bar(*b, c);
                    if !sub.is_empty() {
                        p.text(sub, 20.0, (W as f32 - 14.0, 56.0), At::Right, DIM, W as f32 - 14.0 - end - 8.0);
                    }
                }
                None => {
                    p.text(sub, 20.0, (14.0, 81.0), At::Left, DIM, wide);
                }
            }
        }
        Seg::Words { title, words, page } => {
            p.title(title, *page);
            for (k, line) in wrap(&p, words, 20.0, wide, 3).iter().enumerate() {
                p.text(line, 20.0, (14.0, 41.0 + 20.0 * k as f32), At::Left, TEXT, wide);
            }
        }
        Seg::Lights { title, lights, page } => {
            p.title(title, *page);
            let (cols, w, h) = (5, 33, 25);
            for (k, (name, state)) in lights.iter().enumerate() {
                let (x, y) = (14 + (k % cols) as i32 * (w + 2), 33 + (k / cols) as i32 * (h + 3));
                let lit = match state {
                    3 | 5 if !flash_on => None,
                    3 | 4 => Some(WARN),
                    5 | 6 => Some(BAD),
                    _ => None,
                };
                // as the warning keys: lit fills the tile; calm is a dark tile with a green word
                p.rect(x, y, w, h, lit.unwrap_or(TRACK), 1.0);
                let c = match lit {
                    Some(_) => [18, 14, 12],
                    None if *state == 1 => OK,
                    None => DIM,
                };
                p.text(&name.to_uppercase(), 16.0, (x as f32 + w as f32 / 2.0, y as f32 + h as f32 / 2.0), At::Middle, c, w as f32 - 4.0);
            }
        }
        Seg::Func { title, step, hint, value, bound } => {
            p.title(title, (1, 1));
            // the turn hint: minus on the left, plus on the right, the last step in the middle
            p.text("−", 38.0, (23.0, 50.0), At::Middle, if bound.left { DIM } else { TRACK }, 30.0);
            p.text("+", 38.0, (W as f32 - 23.0, 50.0), At::Middle, if bound.right { DIM } else { TRACK }, 30.0);
            match (step, value) {
                _ if !bound.left && !bound.right => {
                    p.text("not bound", 21.0, (mid, 42.0), At::Middle, WARN, 120.0);
                    p.text("in game", 21.0, (mid, 60.0), At::Middle, WARN, 120.0);
                }
                (Some(s), _) if *s != 0 => {
                    let s = if *s > 0 { format!("+{s}") } else { format!("−{}", -s) };
                    p.text(&s, 44.0, (mid, 50.0), At::Middle, BLUE, 110.0);
                }
                (_, Some((v, c))) => {
                    p.text(v, 32.0, (mid, 50.0), At::Middle, *c, 122.0);
                }
                _ => {
                    p.text("turn", 22.0, (mid, 50.0), At::Middle, DIM, 110.0);
                }
            }
            p.text(hint, 18.0, (mid, 82.0), At::Middle, DIM, wide);
        }
        Seg::Landing { alt, vsi, gear, danger, page } => {
            if *danger && flash_on {
                frame(&mut p, BAD, 4);
            }
            p.title("LANDING", *page);
            let (v, u) = if *alt >= 1000.0 { (format!("{:.1}", alt / 1000.0), "km") } else { (format!("{alt:.0}"), "m") };
            p.value(&v, u, 42.0, 45.0, if *danger { BAD } else if *alt < 30.0 { WARN } else { TEXT }, 125.0);
            let sink = -vsi;
            let sc = if *danger { BAD } else if sink > safe_sink(*alt) * 0.7 { WARN } else { OK };
            let line = if sink > 0.05 { format!("sink {sink:.1} m/s") } else { format!("climb {:.1} m/s", vsi.max(0.0)) };
            p.text(&line, 18.0, (14.0, 70.0), At::Left, sc, 125.0);
            match gear {
                Some(true) => p.text("GEAR DOWN", 16.0, (14.0, 87.0), At::Left, OK, 125.0),
                Some(false) => p.text("GEAR UP", 16.0, (14.0, 87.0), At::Left, if *alt < 100.0 && sink > 0.0 { BAD } else { DIM }, 125.0),
                None => (0.0, 0.0),
            };
            // vertical speed tape on the right: +10 (top) .. -30 m/s (bottom), safe band in green
            let (tx, ty, tw, th) = (152, 26, 16, 64);
            let y_of = |v: f64| ty as f64 + (10.0 - v.clamp(-30.0, 10.0)) / 40.0 * th as f64;
            p.rect(tx, ty, tw, th, TRACK, 1.0);
            let safe = safe_sink(*alt);
            let (y0, y1) = (y_of(0.0) as i32, y_of(-safe) as i32);
            p.rect(tx, y0, tw, (y1 - y0).max(1), OK, 0.35);
            p.rect(tx, y1, tw, ty + th - y1, BAD, 0.25);
            p.rect(tx - 3, y0, tw + 6, 1, DIM, 0.9);
            p.rect(tx - 5, y_of(*vsi) as i32 - 2, tw + 10, 4, if *danger { BAD } else { TEXT }, 1.0);
        }
        Seg::Shields { level, faces } => {
            p.title("SHIELDS", (1, 1));
            p.value(&format!("{:.0}", level * 100.0), "%", 42.0, 56.0, level_col(*level), 82.0);
            // a ring of four independent quadrants, nose up: front top, right, back bottom, left.
            // Each fills from its middle outward with its own level, in its own colour.
            let (cx, cy, r_out, r_in) = (146.0f64, 52.0f64, 40.0f64, 29.0f64);
            // a bubble shield (one face, the game's FaceType Bubble): one ring, filling from the nose
            let bubble = faces[0].is_some() && faces[1..].iter().all(Option::is_none);
            // ships with only two faces (front / back): two halves, front top, back bottom
            let two = !bubble && faces[2].is_none() && faces[3].is_none() && (faces[0].is_some() || faces[1].is_some());
            let quads: Vec<(Option<f64>, f64, &str)> = if bubble {
                vec![(faces[0], -90.0, "")]
            } else if two {
                vec![(faces[0], -90.0, "F"), (faces[1], 90.0, "B")]
            } else {
                vec![(faces[0], -90.0, "F"), (faces[3], 0.0, "R"), (faces[1], 90.0, "B"), (faces[2], 180.0, "L")]
            };
            let half = if bubble { 180.0 } else if two { 90.0 - 4.0 } else { 45.0 - 4.0 }; // degrees each side of a part's middle, minus the gap
            for y in 0..H as i32 {
                for x in 0..W as i32 {
                    let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                    let d = (dx * dx + dy * dy).sqrt();
                    let cov_r = ((d - r_in + 0.5).clamp(0.0, 1.0)) * ((r_out - d + 0.5).clamp(0.0, 1.0));
                    if cov_r <= 0.0 {
                        continue;
                    }
                    let ang = dy.atan2(dx).to_degrees(); // 0 = right, 90 = down (screen)
                    for &(f, mid, _) in &quads {
                        let off = (ang - mid + 540.0).rem_euclid(360.0) - 180.0; // -180..180 from the middle
                        if off.abs() > half + 0.6 {
                            continue;
                        }
                        let edge = ((half - off.abs()) * d.to_radians() + 0.5).clamp(0.0, 1.0); // soft quadrant ends
                        let lit = f.map(|v| off.abs() <= half * v.clamp(0.0, 1.0)).unwrap_or(false);
                        let c = p.tone(if lit { level_col(f.unwrap_or(0.0)) } else { TRACK });
                        put(&mut p.img, x, y, c, (cov_r * edge) as f32);
                    }
                }
            }
            for &(f, mid, l) in &quads {
                let r = (r_in - 9.0).max(8.0);
                let (lx, ly) = (cx + r * mid.to_radians().cos(), cy + r * mid.to_radians().sin());
                p.text(l, 16.0, (lx as f32, ly as f32), At::Middle, if f.is_some() { DIM } else { TRACK }, 14.0);
            }
        }
    }
    if let Some((label, c)) = alert {
        if flash_on {
            frame(&mut p, c, 5);
        }
        let (w, h) = (W as i32, H as i32);
        p.rect(5, h - 23, w - 10, 18, [0, 0, 0], 1.0);
        p.rect(5, h - 23, w - 10, 18, c, if flash_on { 0.95 } else { 0.55 });
        p.text(label, 19.0, (mid, h as f32 - 14.0), At::Middle, [0x0b, 0x0f, 0x14], wide);
    }
    finish(&mut p.img, style);
    p.img
}

fn frame(p: &mut Pen, c: Rgb, t: i32) {
    let (w, h) = (W as i32, H as i32);
    for (x, y, w, h) in [(0, 0, w, t), (0, h - t, w, t), (0, 0, t, h), (w - t, 0, t, h)] {
        p.rect(x, y, w, h, c, 1.0);
    }
}

/// The style's panel under the content.
fn background(img: &mut RgbaImage, style: &str) {
    let (w, h) = (W as i32, H as i32);
    match style {
        "steel" => {
            // brushed steel bezel round a dark glass window
            for y in 0..h {
                for x in 0..w {
                    let n = ((x * 7919 + y * 104_729) % 97) as f32 / 97.0;
                    let streak = (((y * 31) % 17) as f32 / 17.0) * 10.0;
                    let v = (70.0 + streak + n * 8.0 - (y as f32 - 50.0).abs() * 0.25) as u8;
                    put(img, x, y, [v, v.saturating_add(3), v.saturating_add(8)], 1.0);
                }
            }
            rect(img, 5, 5, w - 10, h - 10, [0x10, 0x14, 0x1a], 1.0);
            rect(img, 5, 5, w - 10, 1, [0, 0, 0], 0.6);
            rect(img, 5, h - 6, w - 10, 1, [0xc8, 0xd0, 0xd8], 0.35);
        }
        "hud" => {
            rect(img, 0, 0, w, h, [0x05, 0x10, 0x1c], 1.0);
            // glass: faint vertical gradient, thin cyan frame with corner ticks
            for y in 0..h {
                rect(img, 0, y, w, 1, [0x10, 0x30, 0x48], 0.25 * (1.0 - y as f32 / h as f32));
            }
            let c = [0x3a, 0xa8, 0xe8];
            rect(img, 2, 2, w - 4, 1, c, 0.35);
            rect(img, 2, h - 3, w - 4, 1, c, 0.35);
            for (x, y) in [(2, 2), (w - 14, 2), (2, h - 3), (w - 14, h - 3)] {
                rect(img, x, y, 12, 1, c, 0.9);
            }
            for (x, y) in [(2, 2), (w - 3, 2), (2, h - 14), (w - 3, h - 14)] {
                rect(img, x, y, 1, 12, c, 0.9);
            }
        }
        "crt" => rect(img, 0, 0, w, h, [0x03, 0x0a, 0x05], 1.0),
        "modern" => {
            // the keys' face: dark anodised rim, recessed panel a little lighter at the top
            rect(img, 0, 0, w, h, [0x2c, 0x30, 0x35], 1.0);
            rect(img, 0, 0, w, 1, [0x4a, 0x4f, 0x56], 1.0);
            rect(img, 4, 4, w - 8, h - 8, [0, 0, 0], 1.0);
            for y in 5..h - 5 {
                let t = y as f32 / h as f32;
                let c = [0x22, 0x2c, 0x37].map(|v| (v as f32 * (1.0 - 0.62 * t)) as u8);
                rect(img, 5, y, w - 10, 1, c, 1.0);
            }
        }
        _ => {
            // Industrial: dark panel, orange edge line and a hazard stripe along the bottom
            rect(img, 0, 0, w, h, [0x0b, 0x11, 0x19], 1.0);
            rect(img, 0, 0, w, 1, [0xff, 0x87, 0x16], 0.5);
            for x in 0..w {
                for y in h - 5..h {
                    if ((x + (h - y)) / 6) % 2 == 0 {
                        put(img, x, y, [0xf5, 0xb9, 0x42], 0.55);
                    }
                }
            }
        }
    }
}

/// After the content: CRT scan lines and vignette; the segment edge for every style.
fn finish(img: &mut RgbaImage, style: &str) {
    let (w, h) = (W as i32, H as i32);
    if style == "crt" {
        for y in (0..h).step_by(2) {
            rect(img, 0, y, w, 1, [0, 0, 0], 0.35);
        }
        for y in 0..h {
            for x in 0..w {
                let dx = (x as f32 / w as f32 - 0.5) * 2.0;
                let dy = (y as f32 / h as f32 - 0.5) * 2.0;
                put(img, x, y, [0, 0, 0], ((dx * dx + dy * dy) * 0.18).min(0.5));
            }
        }
    }
    // a hairline between dials
    rect(img, w - 1, 0, 1, h, [0, 0, 0], 0.8);
}

/// Six (or four) segments side by side, as the + XL (or +) shows them.
#[cfg(test)]
fn strip(segs: &[Seg], style: &str, flash_on: bool) -> RgbaImage {
    strip_alerts(segs, &vec![None; segs.len()], style, flash_on)
}

pub fn strip_alerts(segs: &[Seg], alerts: &[Option<Alert>], style: &str, flash_on: bool) -> RgbaImage {
    let mut out = RgbaImage::new(W * segs.len() as u32, H);
    for (k, s) in segs.iter().enumerate() {
        image::imageops::replace(&mut out, &render(s, style, flash_on, alerts.get(k).copied().flatten()), (k as u32 * W) as i64, 0);
    }
    out
}

// ---------------------------------------------------------------- presets and preview

/// A dial on a preset strip: a readout (group, index) or a key function (which, last step).
/// Every control bound, as in the previews.
const ALL: Bound = Bound { left: true, right: true, press: true };

#[derive(Clone, Copy)]
enum D {
    R(&'static str, usize),
    F(&'static str, Option<i32>),
}

fn seg_of(d: D, src: Src) -> Seg {
    match d {
        D::R(group, i) => readout_seg(readouts(group)[i], src, (i + 1, readouts(group).len())),
        D::F(w, step) => func_seg(w, src, step, ALL),
    }
}

/// Telemetry for the presets: the 5.0 sample with each scene's values written in.
fn scene(name: &str) -> Value {
    let mut live = crate::telemetry::sample_50(name == "systems");
    let set = |live: &mut Value, p: &str, v: Value| {
        if let Some(x) = live.pointer_mut(p) {
            *x = v;
        } else {
            // create the path
            let mut cur = &mut *live;
            for part in p.trim_start_matches('/').split('/') {
                if !cur.is_object() {
                    *cur = json!({});
                }
                cur = cur.as_object_mut().unwrap().entry(part.to_string()).or_insert(Value::Null);
            }
            *cur = v;
        }
    };
    let v = "/sections/vehicle/data/state";
    let a = "/sections/actor/data";
    set(&mut live, "/sections/weapons", json!({ "stale": false, "data": { "countermeasures": [ { "type": 1, "amount": 24 }, { "type": 2, "amount": 6 } ] } }));
    match name {
        "flight" => {
            set(&mut live, &format!("{v}/flight/instruments/speed"), json!(212.0));
            set(&mut live, &format!("{v}/flight/instruments/vertical_speed_indicator"), json!(-14.0));
            set(&mut live, &format!("{v}/flight/instruments/radar_altitude"), json!(1840.0));
            set(&mut live, &format!("{v}/flight/instruments/altitude"), json!(2410.0));
            set(&mut live, &format!("{v}/flight/instruments/heading"), json!(274.0));
            set(&mut live, &format!("{v}/flight/instruments/quantum_fuel"), json!(0.62));
            set(&mut live, &format!("{v}/flight/instruments/boost"), json!({ "engaged": false, "output": 0.0, "reserves": 0.78, "critical": false }));
        }
        "combat" => {
            set(&mut live, &format!("{v}/shields/faces"), json!([0.92, 0.31, 0.74, 0.55]));
            set(&mut live, &format!("{v}/shields/level"), json!(0.63));
            set(&mut live, &format!("{v}/flight/instruments/speed"), json!(186.0));
            set(&mut live, "/sections/weapons/data/countermeasures", json!([ { "type": 1, "amount": 4 }, { "type": 2, "amount": 0 } ]));
        }
        "mining" => {
            set(&mut live, &format!("{v}/flight/instruments/hydrogen_fuel"), json!(0.12));
            set(&mut live, &format!("{v}/flight/instruments/quantum_fuel"), json!(0.44));
            set(&mut live, &format!("{v}/flight/instruments/speed"), json!(0.4));
            set(&mut live, &format!("{v}/flight/instruments/radar_altitude"), json!(18.0));
            set(&mut live, &format!("{v}/flight/instruments/altitude"), json!(640.0));
        }
        "bubble" => {
            // a bubble shield: one face (the C1 Spirit, 5.0)
            set(&mut live, &format!("{v}/shields/faces"), json!([0.71]));
            set(&mut live, &format!("{v}/shields/level"), json!(0.71));
        }
        "twoface" => {
            // a small ship whose shield has two faces (front / back)
            set(&mut live, &format!("{v}/shields/faces"), json!([0.86, 0.22]));
            set(&mut live, &format!("{v}/shields/level"), json!(0.54));
            set(&mut live, &format!("{v}/flight/instruments/speed"), json!(240.0));
            set(&mut live, "/sections/weapons/data/countermeasures", json!([ { "type": 1, "amount": 10 }, { "type": 2, "amount": 2 } ]));
        }
        "quantum_align" => {
            set(&mut live, &format!("{v}/quantum_travel/state"), json!(3));
            set(&mut live, &format!("{v}/quantum_travel/calibration_ratio"), json!(0.64));
            set(&mut live, &format!("{v}/flight/instruments/quantum_fuel"), json!(0.71));
        }
        "landing" | "landing_ok" => {
            let ok = name == "landing_ok";
            set(&mut live, &format!("{v}/quantum_travel/state"), json!(2));
            set(&mut live, &format!("{v}/quantum_travel/spool_ratio"), json!(0.0));
            set(&mut live, &format!("{v}/flight/instruments/radar_altitude"), json!(if ok { 12.0 } else { 38.0 }));
            set(&mut live, &format!("{v}/flight/instruments/vertical_speed_indicator"), json!(if ok { -1.8 } else { -14.0 }));
            set(&mut live, &format!("{v}/flight/instruments/speed"), json!(if ok { 3.2 } else { 22.0 }));
            set(&mut live, &format!("{v}/flight/state/gear"), json!(if ok { 3 } else { 1 }));
        }
        "combat_alert" => {
            set(&mut live, &format!("{v}/shields/faces"), json!([0.66, 0.12, 0.48, 0.35]));
            set(&mut live, &format!("{v}/shields/level"), json!(0.40));
            set(&mut live, &format!("{v}/annunciators"), json!({ "misl": 5, "hit": 6, "radr": 6, "pwr": 1 }));
            set(&mut live, "/sections/weapons/data/countermeasures", json!([ { "type": 1, "amount": 7 }, { "type": 2, "amount": 1 } ]));
        }
        "systems" => {
            set(&mut live, &format!("{v}/health"), json!(0.64));
            set(&mut live, &format!("{v}/flight/instruments/g_meter"), json!({ "current": 5.4, "max": 7.9 }));
            set(&mut live, &format!("{v}/flight/settings/ifcs_speed_limiter"), json!({ "enabled": true, "active": true }));
            set(&mut live, &format!("{v}/annunciators"), json!({ "pwr": 1, "wpn": 1, "thr": 1, "shld": 4, "cool": 1, "qdrv": 2, "radr": 1, "prox": 4, "hit": 1, "misl": 1 }));
            let gun = |ready: bool| json!({ "name": "M5A", "is_powered": true, "ready_to_fire": ready, "contained_in_preset": ready });
            set(&mut live, "/sections/weapons/data/weapons", json!([gun(true), gun(true), gun(true), gun(false)]));
            set(&mut live, "/sections/weapons/data/preset_name", json!("Nose guns"));
            set(&mut live, &format!("{a}/vitals/heart_rate"), json!(94.0));
            set(&mut live, &format!("{a}/vitals/gravity"), json!(0.62));
            set(&mut live, &format!("{a}/vitals/pressure"), json!(0.18));
        }
        "onfoot" => {
            set(&mut live, &format!("{a}/vitals/oxygen"), json!({ "current": 0.11, "max": 1.0 }));
            set(&mut live, &format!("{a}/vitals/body_temperature"), json!({ "current": 34.1, "max": 100.0 }));
            set(&mut live, &format!("{a}/vitals/hunger"), json!({ "current": 64.0, "max": 100.0 }));
            set(&mut live, &format!("{a}/vitals/thirst"), json!({ "current": 31.0, "max": 100.0 }));
            set(&mut live, &format!("{a}/environment/external_temperature"), json!(-48.0));
            set(&mut live, &format!("{a}/environment/ambient_radiation_rate"), json!(0.6));
        }
        _ => {}
    }
    live
}

/// The preset strips: (name, scene, six dials).
const PRESETS: &[(&str, &str, [D; 6])] = &[
    ("Flight", "flight", [D::F("pips_weapons", None), D::F("pips_engines", None), D::F("pips_shields", Some(2)), D::F("zoom", None), D::R("flight", 0), D::R("fuel", 2)]),
    ("Flight · readouts", "flight", [D::R("flight", 0), D::R("flight", 1), D::R("flight", 2), D::R("fuel", 0), D::R("fuel", 1), D::R("fuel", 2)]),
    ("Combat", "combat", [D::F("pips_weapons", Some(-1)), D::R("defence", 0), D::F("convergence", None), D::F("decoyburst", None), D::F("missiles", Some(1)), D::F("target", None)]),
    ("Combat · bubble shield", "bubble", [D::F("pips_weapons", None), D::R("defence", 0), D::F("convergence", None), D::F("decoyburst", None), D::F("missiles", None), D::F("target", Some(1))]),
    ("Combat · two-face shield", "twoface", [D::F("pips_weapons", None), D::R("defence", 0), D::F("convergence", None), D::F("decoyburst", None), D::F("missiles", None), D::F("target", Some(1))]),
    ("Mining", "mining", [D::F("laserpower", Some(3)), D::F("zoom", None), D::F("pips_engines", None), D::R("defence", 0), D::R("fuel", 0), D::R("flight", 1)]),
    ("Travel · in quantum (auto readout)", "flight", [D::R("travel", 0), D::R("travel", 1), D::F("zoom", None), D::R("fuel", 1), D::R("flight", 0), D::R("fuel", 0)]),
    ("Travel · aligning", "quantum_align", [D::R("travel", 0), D::R("travel", 1), D::F("zoom", None), D::R("fuel", 1), D::R("flight", 0), D::R("fuel", 0)]),
    ("Landing · sinking too fast, gear up", "landing", [D::R("travel", 0), D::R("travel", 2), D::F("pips_engines", None), D::R("flight", 1), D::R("flight", 0), D::R("fuel", 0)]),
    ("Landing · safe", "landing_ok", [D::R("travel", 0), D::R("travel", 2), D::F("pips_engines", None), D::R("flight", 1), D::R("flight", 0), D::R("fuel", 0)]),
    ("Combat · warning lights on", "combat_alert", [D::F("pips_weapons", None), D::R("defence", 0), D::F("convergence", None), D::F("decoyburst", Some(2)), D::F("missiles", None), D::F("target", None)]),
    ("Ship · hull, guns, warning lights", "systems", [D::R("hull", 0), D::R("hull", 1), D::R("hull", 2), D::R("hull", 3), D::R("status", 0), D::R("flight", 3)]),
    ("You and your surroundings", "systems", [D::R("health", 0), D::R("health", 1), D::R("surroundings", 0), D::R("surroundings", 1), D::R("surroundings", 2), D::R("surroundings", 3)]),
    ("Place and contract", "systems", [D::R("place", 0), D::R("place", 1), D::R("place", 2), D::R("contract", 0), D::R("contract", 1), D::R("contract", 2)]),
    ("Wallet and connection", "systems", [D::R("wallet", 0), D::R("wallet", 1), D::R("connection", 0), D::R("connection", 1), D::R("connection", 2), D::R("connection", 4)]),
    ("Flight and weapon dials", "systems", [D::F("speedlimit", None), D::F("accel", Some(-3)), D::F("weapongroup", None), D::F("missiletype", Some(1)), D::F("friendlies", None), D::F("screens", None)]),
    ("On foot dials", "onfoot", [D::F("walkspeed", Some(2)), D::F("weapon", None), D::F("handtractor", None), D::F("zeroing", None), D::R("health", 0), D::R("needs", 0)]),
    ("On foot", "onfoot", [D::F("zeroing", None), D::R("vitals", 0), D::R("vitals", 1), D::R("vitals", 2), D::R("needs", 0), D::R("needs", 1)]),
];

#[cfg(test)]
pub fn preset_strips() -> Vec<(&'static str, Vec<Seg>)> {
    preset_strips_alerts().into_iter().map(|(n, s, _)| (n, s)).collect()
}

/// The presets with each dial's warning (as the plugin works them out).
pub fn preset_strips_alerts() -> Vec<(&'static str, Vec<Seg>, Vec<Option<Alert>>)> {
    let left = |text: &str, level| Some(crate::smart::Eta { secs: 0.0, level, text: text.into(), what: "empty" });
    let mut ins = Insights::default();
    (ins.hydrogen, ins.oxygen) = (left("~6 min", Level::Calm), left("~40 s", Level::Red));
    (ins.threat, ins.threat_reason) = (Level::Amber, "radar lock".into());
    let mut sess = Session::new(false);
    (sess.wallet_start, sess.wallet) = (Some(79_800), Some(125_000));
    PRESETS
        .iter()
        .map(|(name, sc, dials)| {
            let live = scene(sc);
            let alerts = dials
                .iter()
                .map(|d| match d {
                    D::R(g, _) => alert_for(g, true, &live),
                    D::F(w, _) => alert_for(w, false, &live),
                })
                .collect();
            (*name, dials.iter().map(|d| seg_of(*d, Src { live: &live, ins: Some(&ins), sess: Some(&sess) })).collect(), alerts)
        })
        .collect()
}

/// `--strip-preview <dir>`: every preset strip in every style, and one sheet per style.
pub fn preview(dir: &str) {
    let _ = std::fs::create_dir_all(dir);
    let presets = preset_strips_alerts();
    for (style, name) in crate::deckstyle::STYLES {
        let label_h = 26;
        let sheet = RgbaImage::from_pixel(W * 6 + 40, (H + label_h + 14) * presets.len() as u32 + 50, Rgba([24, 26, 30, 255]));
        let mut sheet = Pen { img: sheet, t: theme("modern") };
        sheet.text(&format!("Touch strip presets · {name} · Stream Deck + XL (6 dials, 1200 x 100)"), 24.0, (20.0, 22.0), At::Left, TEXT, 1100.0);
        for (k, (title, segs, alerts)) in presets.iter().enumerate() {
            let y = 50 + k as u32 * (H + label_h + 14);
            sheet.text(title, 20.0, (20.0, y as f32 + 12.0), At::Left, TEXT, 600.0);
            let img = strip_alerts(segs, alerts, style, true);
            image::imageops::replace(&mut sheet.img, &img, 20, (y + label_h) as i64);
            let _ = img.save(format!("{dir}/strip_{style}_{}.png", title.to_lowercase().replace([' ', '·', ',', '(', ')'], "")));
        }
        let _ = sheet.img.save(format!("{dir}/strip_sheet_{style}.png"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readouts_come_from_the_telemetry() {
        let live = scene("mining");
        match readout_seg("hydrogen", &live, (1, 3)) {
            Seg::Readout { value, low, col, .. } => {
                assert_eq!(value, "12");
                assert!(low && col == BAD, "12 % H2 is low and red");
            }
            s => panic!("{s:?}"),
        }
        // no vehicle -> no number made up
        let mut none = live.clone();
        none["sections"]["vehicle"]["stale"] = json!(true);
        assert!(matches!(readout_seg("speed", &none, (1, 1)), Seg::Readout { ref value, .. } if value == "—"));
        // decoy burst shows decoys left; laser power shows no value (the game doesn't send it)
        assert!(matches!(func_seg("decoyburst", &scene("combat"), None, ALL), Seg::Func { value: Some(_), .. }));
        assert!(matches!(func_seg("laserpower", &live, None, ALL), Seg::Func { value: None, .. }));
    }

    #[test]
    fn two_face_ships_get_front_and_back_only() {
        let live = scene("twoface");
        match readout_seg("shields", &live, (1, 1)) {
            Seg::Shields { faces, .. } => {
                assert!(faces[0].is_some() && faces[1].is_some(), "front and back");
                assert!(faces[2].is_none() && faces[3].is_none(), "no sides");
            }
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn a_bubble_shield_is_one_ring() {
        match readout_seg("shields", &scene("bubble"), (1, 1)) {
            Seg::Shields { faces, level } => {
                assert_eq!(faces[0], Some(0.71));
                assert!(faces[1..].iter().all(Option::is_none), "no back or sides: one ring");
                assert!((level - 0.71).abs() < 1e-9);
            }
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn travel_readout_follows_what_you_do() {
        // in quantum: the auto readout shows the jump
        assert!(matches!(readout_seg("auto", &scene("flight"), (1, 3)), Seg::Readout { ref title, .. } if title == "QUANTUM"));
        // low and sinking fast with the gear up: landing, danger
        match readout_seg("auto", &scene("landing"), (1, 3)) {
            Seg::Landing { danger, gear, .. } => assert!(danger && gear == Some(false)),
            s => panic!("{s:?}"),
        }
        match readout_seg("landing", &scene("landing_ok"), (3, 3)) {
            Seg::Landing { danger, gear, .. } => assert!(!danger && gear == Some(true)),
            s => panic!("{s:?}"),
        }
        assert_eq!(safe_sink(4.0), 3.0);
    }

    #[test]
    fn warnings_reach_the_right_dials() {
        let live = scene("combat_alert");
        assert_eq!(alert_for("decoyburst", false, &live).map(|a| a.0), Some("MISSILE"));
        assert_eq!(alert_for("pips_shields", false, &live).map(|a| a.0), Some("TAKING HITS"));
        assert_eq!(alert_for("zoom", false, &live), None);
        assert_eq!(alert_for("fuel", true, &live), None);
        assert_eq!(alert_for("decoyburst", false, &scene("combat")), None, "nothing lit, no warning");
    }

    #[test]
    fn presets_draw_in_every_style() {
        for (_, segs) in preset_strips() {
            assert_eq!(segs.len(), 6);
            for style in ["mfd", "steel", "hud", "crt", "modern"] {
                let img = strip(&segs, style, true);
                assert_eq!((img.width(), img.height()), (1200, 100));
            }
        }
    }

    fn shows(seg: Seg) -> (String, Rgb) {
        match seg {
            Seg::Readout { value, col, .. } => (value, col),
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn ship_place_and_link_readouts() {
        let live = scene("systems");
        let get = |w: &str| shows(readout_seg(w, &live, (1, 1)));
        assert_eq!(get("hull").0, "64");
        assert_eq!(get("guns"), ("3/4".into(), WARN));
        assert_eq!(get("gungroup").0, "Nose guns");
        assert_eq!(get("gforce"), ("5.4".into(), WARN));
        assert_eq!(get("location").0, "Daymar");
        assert_eq!(get("crime"), ("0".into(), OK));
        assert_eq!(get("objectives").0, "1/3");
        assert_eq!(get("ping"), ("62".into(), OK));
        assert!(matches!(readout_seg("step", &live, (1, 1)), Seg::Words { words, .. } if words == "Mine 10 SCU of Agricium"));
        match readout_seg("status", &live, (1, 1)) {
            Seg::Lights { lights, .. } => assert_eq!((lights.len(), lights[3]), (10, ("shld", 4))),
            s => panic!("{s:?}"),
        }
        // a level that isn't running out never blinks
        assert!(matches!(readout_seg("objectives", &live, (1, 1)), Seg::Readout { low: false, .. }));
    }

    /// 4.10 doesn't send the location block, the performance block or a group name: nothing is
    /// made up from the zeros that stand in their place.
    #[test]
    fn what_live_does_not_send_shows_no_data() {
        let mut live = scene("systems");
        live["sections"]["actor"]["data"]["state"]["location"] = Value::Null;
        live["sections"]["vehicle"]["data"]["state"]["annunciators"] = Value::Null;
        live["sections"]["vehicle"]["data"]["state"]["health"] = Value::Null;
        live["sections"]["actor"]["data"]["vitals"]["heart_rate"] = json!(0.0);
        live["sections"]["actor"]["data"]["state"]["uec_balance"] = json!(0);
        live["sections"]["game"]["stale"] = json!(true);
        for w in ["location", "armistice", "crime", "status", "hull", "heart", "balance", "earned", "threat", "ping", "gpu"] {
            assert_eq!(shows(readout_seg(w, &live, (1, 1))).0, "—", "{w}");
        }
        for (_, list) in READOUTS {
            for w in *list {
                readout_seg(w, &Value::Null, (1, 1)); // and with no telemetry at all nothing breaks
            }
        }
    }

    /// The dials' settings pages offer every readout group and every dial, and nothing else.
    #[test]
    fn the_settings_pages_offer_them_all() {
        let offered = |html: &str| -> Vec<String> {
            let mut v: Vec<String> = html.split("<option value=\"").skip(1).map(|o| o.split('"').next().unwrap().to_string()).collect();
            v.sort();
            v
        };
        fn sorted(mut v: Vec<&str>) -> Vec<&str> {
            v.sort();
            v
        }
        assert_eq!(offered(include_str!("../opendeck/com.scforge.netmon.sdPlugin/pi/readout.html")), sorted(READOUTS.iter().map(|r| r.0).collect()));
        assert_eq!(offered(include_str!("../opendeck/com.scforge.netmon.sdPlugin/pi/dial.html")), sorted(DIAL_FUNCS.iter().map(|d| d.which).collect()));
    }

    /// "Previous target" has no key unless you bind one: the strip says what a left turn does then.
    #[test]
    fn a_dial_says_what_is_not_bound() {
        let live = scene("combat");
        let hint = |w: &str, b: Bound| match func_seg(w, &live, None, b) {
            Seg::Func { hint, bound, .. } => (hint, bound.left),
            s => panic!("{s:?}"),
        };
        assert_eq!(hint("target", ALL), ("press: clear lock".into(), true));
        assert_eq!(hint("target", Bound { left: false, ..ALL }), ("left: attackers · press: clear lock".into(), true));
        assert_eq!(hint("screens", Bound { press: false, ..ALL }), ("press: not bound".into(), true));
        assert_eq!(hint("missiles", Bound { left: false, ..ALL }), ("press: next type".into(), false));
    }
}
