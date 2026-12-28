//! Derived insight from the raw telemetry: time-left predictions, a threat level, and states
//! the game doesn't send directly on LIVE (combat, landing, landed, quantum).
//!
//! Everything here is worked out from values the stream already carries, watched over time.
//! The window and the OpenDeck plugin each keep one `Insights` and feed it every frame.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::Value;

/// How urgent a prediction or the threat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    Calm,
    Amber,
    Red,
}

/// A time-left prediction, e.g. hydrogen "~6 min".
#[derive(Clone, Debug, PartialEq)]
pub struct Eta {
    pub secs: f64,
    pub level: Level,
    /// Short text for keys and the window, e.g. "~6 min" or "~40 s".
    pub text: String,
    /// What runs out / is reached, e.g. "empty" or "39 °C".
    pub what: &'static str,
}

/// Values sampled over a time window, with a fitted rate of change.
#[derive(Default)]
struct Trend {
    pts: VecDeque<(f64, f64)>,
}

impl Trend {
    const WINDOW: f64 = 30.0; // seconds of history kept
    const MIN_SPAN: f64 = 8.0; // need at least this much history for a rate

    /// Add a sample. A jump against the trend (refuel, fresh oxygen tank, respawn) restarts it.
    fn push(&mut self, t: f64, v: f64, reset_on_rise: Option<f64>) {
        if let (Some(th), Some(&(_, last))) = (reset_on_rise, self.pts.back()) {
            if v - last > th {
                self.pts.clear();
            }
        }
        if self.pts.back().map(|(lt, _)| t - lt < 0.2).unwrap_or(false) {
            return; // ~5 samples a second is plenty
        }
        self.pts.push_back((t, v));
        while self.pts.front().map(|(ft, _)| t - ft > Self::WINDOW).unwrap_or(false) {
            self.pts.pop_front();
        }
    }

    fn clear(&mut self) {
        self.pts.clear();
    }

    /// Rate per second (least-squares slope), once there's enough history.
    fn rate(&self) -> Option<f64> {
        let (first, last) = (self.pts.front()?, self.pts.back()?);
        if last.0 - first.0 < Self::MIN_SPAN || self.pts.len() < 10 {
            return None;
        }
        let n = self.pts.len() as f64;
        let (mt, mv) = self.pts.iter().fold((0.0, 0.0), |(a, b), (t, v)| (a + t / n, b + v / n));
        let (mut num, mut den) = (0.0, 0.0);
        for (t, v) in &self.pts {
            num += (t - mt) * (v - mv);
            den += (t - mt) * (t - mt);
        }
        (den > 0.0).then(|| num / den)
    }

    /// Rate per second over just the last `secs` seconds (quick changes: shields, hull), once
    /// there are 2 s and 4 samples of it.
    fn rate_recent(&self, now: f64, secs: f64) -> Option<f64> {
        let pts: Vec<(f64, f64)> = self.pts.iter().copied().filter(|(t, _)| now - t <= secs).collect();
        let (first, last) = (pts.first()?, pts.last()?);
        if last.0 - first.0 < 2.0 || pts.len() < 4 {
            return None;
        }
        let n = pts.len() as f64;
        let (mt, mv) = pts.iter().fold((0.0, 0.0), |(a, b), (t, v)| (a + t / n, b + v / n));
        let (mut num, mut den) = (0.0, 0.0);
        for (t, v) in &pts {
            num += (t - mt) * (v - mv);
            den += (t - mt) * (t - mt);
        }
        (den > 0.0).then(|| num / den)
    }

    /// Largest value in the last `secs` seconds.
    fn recent_max(&self, now: f64, secs: f64) -> Option<f64> {
        self.pts.iter().filter(|(t, _)| now - t <= secs).map(|(_, v)| *v).reduce(f64::max)
    }
}

fn fmt_secs(s: f64) -> String {
    if s < 90.0 {
        format!("~{:.0} s", s.max(1.0))
    } else {
        format!("~{:.0} min", (s / 60.0).round())
    }
}

fn eta(secs: f64, amber: f64, red: f64, what: &'static str) -> Eta {
    let level = if secs <= red {
        Level::Red
    } else if secs <= amber {
        Level::Amber
    } else {
        Level::Calm
    };
    Eta { secs, level, text: fmt_secs(secs), what }
}

// body temperature band used for predictions (°C); outside it the game starts hurting you
pub const TEMP_LOW: f64 = 35.0;
pub const TEMP_HIGH: f64 = 39.0;

/// Where the game is (5.0): main menu, loading, in the verse; None when it doesn't say (4.10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Where {
    MainMenu,
    Loading,
    InGame,
}

pub fn game_where(live: &Value) -> Option<Where> {
    match sec(live, "game")?.get("state")?.as_i64()? {
        1 => Some(Where::MainMenu),
        2 => Some(Where::Loading),
        3 => Some(Where::InGame),
        _ => None,
    }
}

/// A menu is open over the game, or you're not in the verse: time that isn't play.
pub fn not_playing(live: &Value) -> bool {
    matches!(game_where(live), Some(Where::MainMenu | Where::Loading)) || sec(live, "game").and_then(|g| g.get("menu_open")).and_then(Value::as_bool).unwrap_or(false)
}

/// The game is sending this section (5.0 sends "game"; LIVE 4.10 doesn't).
pub fn sec_present(live: &Value, k: &str) -> bool {
    sec(live, k).is_some()
}

fn sec<'a>(live: &'a Value, k: &str) -> Option<&'a Value> {
    let x = live.pointer(&format!("/sections/{k}"))?;
    (!x["stale"].as_bool().unwrap_or(true)).then(|| &x["data"])
}
fn num(v: &Value, p: &str) -> Option<f64> {
    v.pointer(p).and_then(Value::as_f64)
}
/// Present and not null: the decoder writes `null` for 5.0 blocks the game doesn't send.
pub fn present(v: &Value, p: &str) -> bool {
    v.pointer(p).map(|x| !x.is_null()).unwrap_or(false)
}
fn flag(v: &Value, p: &str) -> bool {
    v.pointer(p).and_then(Value::as_bool).unwrap_or(false)
}
/// 0..1 from either a fraction or a percentage.
fn unit(x: f64) -> f64 {
    if x > 1.5 { (x / 100.0).clamp(0.0, 1.0) } else { x.clamp(0.0, 1.0) }
}
fn gauge(v: &Value, p: &str) -> Option<f64> {
    let cur = num(v, &format!("{p}/current"))?;
    let max = num(v, &format!("{p}/max")).unwrap_or(0.0);
    Some(if max > 0.0 { (cur / max).clamp(0.0, 1.0) } else { unit(cur) })
}
/// Warning light state (0 off … 6 major), dark when the power plant is off.
fn light(vs: &Value, key: &str) -> i64 {
    let powered = !present(vs, "/power") || flag(vs, "/power/powerplants");
    if !powered {
        return 2;
    }
    vs.pointer(&format!("/annunciators/{key}")).and_then(Value::as_i64).unwrap_or(0)
}
fn lit(vs: &Value, key: &str) -> bool {
    matches!(light(vs, key), 3..=6)
}

/// After the shields are switched back on, their level is no sign of a fight for this long.
const SHIELDS_SETTLE: Duration = Duration::from_secs(6);
/// Shields have to be falling this long to be the sign of a fight.
const SHIELDS_SURE: Duration = Duration::from_millis(500);
const COMBAT_HOLD: Duration = Duration::from_secs(60); // "In combat" lasts this long after the last sign
const SHORT_HOLD: Duration = Duration::from_secs(3);
const TAKEOFF_WINDOW: Duration = Duration::from_secs(60); // landed this recently
const TAKEOFF_HOLD: Duration = Duration::from_secs(5); // ends ~5 s after the climb stops
const TAKEOFF_TOP: f64 = 1000.0; // m above ground (or flown from a station pad): takeoff is over
const SETTLE: Duration = Duration::from_secs(2); // gear down and still this long counts as landed
const NO_AIR: f64 = 1.0e-4; // atmospheric density at or below this: no atmosphere
/// Radar altitude callout heights, metres, said once each while descending.
pub const RADAR_CALLOUTS: [u32; 9] = [500, 400, 300, 200, 100, 50, 20, 10, 5];
pub const QUANTUM_SPEED: f64 = 20_000.0; // m/s; far above any SCM/NAV speed
/// "Arriving" this many seconds before the end of a quantum jump (from the game's ETA).
const ARRIVE_LEAD: f64 = 10.0;

#[derive(Default)]
pub struct Insights {
    start: Option<Instant>,
    vehicle: String,
    h2: Trend,
    o2: Trend,
    temp: Trend,
    shield: Trend,
    hull: Trend,
    health: Trend,
    combat_until: Option<Instant>,
    /// when the shields (or the ship) were last seen switched off: their fall then is no fight
    shields_off_at: Option<Instant>,
    /// since when they've been falling with nothing switched off
    shields_fall_at: Option<Instant>,
    landing_until: Option<Instant>,
    quantum_until: Option<Instant>,
    last_landed: Option<Instant>,
    takeoff_until: Option<Instant>,
    settled_since: Option<Instant>,
    last_tick: Option<Instant>,
    /// metres flown since leaving the pad (takeoff from a station has no altitude to climb)
    takeoff_dist: f64,

    pub hydrogen: Option<Eta>,
    pub oxygen: Option<Eta>,
    /// how fast oxygen is falling, a fraction of a full suit a second (with `oxygen`)
    pub o2_rate: Option<f64>,
    /// while shields are dropping (and 5 s after): time until they're down, and the rate a second
    pub shields_eta: Option<(Eta, f64)>,
    /// the same for the hull: time until it's gone
    pub hull_eta: Option<(Eta, f64)>,
    shields_eta_at: Option<f64>,
    hull_eta_at: Option<f64>,
    pub body_temp: Option<Eta>,
    pub threat: Level,
    pub threat_reason: String,
    pub combat: bool,
    /// what the last sign of combat was
    pub combat_sign: &'static str,
    pub landing: bool,
    /// On a pad: the game's landed flag, or (station pads, where the flag may not be set) gear
    /// down, standing still and a ground reading under 5 m for 2 s.
    pub landed: bool,
    /// Not landed and no atmosphere, with no ground below in radar range.
    pub space: bool,
    pub quantum: bool,
    /// Say "Arriving" this frame: the jump's ETA just dropped to 10 s (or, on builds that send no
    /// ETA, the jump just ended with the ship's data still live).
    pub arriving: bool,
    /// this jump: longest ETA seen, whether "Arriving" was said
    jump_eta_max: Option<f64>,
    arrive_said: bool,
    /// Lifting off: was landed in the last minute, now climbing, still low.
    pub takeoff: bool,
    /// Seated in a ship whose power plant is off.
    pub powered_off: bool,
    /// Threat went up this frame (for the escalation beep).
    pub threat_rose: bool,
    /// Oxygen time-left turned red this frame (for its beep).
    pub eta_turned_red: bool,
    /// Oxygen time-left turned amber this frame (for "oxygen low").
    pub o2_turned_amber: bool,

    // ---- performance (5.0 GameFrame; LIVE may send part of it)
    /// The last minute, one sample a second: ping ms, packet loss %, server fps, client fps.
    pub perf: PerfHist,
    pub server_degraded: bool,
    pub connection_poor: bool,
    degraded_since: Option<Instant>,
    poor_since: Option<Instant>,
    // ---- crime stat and shields
    crime: Option<i64>,
    crime_until: Option<Instant>,
    prev_faces: Vec<f64>,
    /// The face index that last dropped (for checking the face map), and when.
    pub last_hit_face: Option<(usize, Instant)>,
    /// Faces below 20 %: their names (e.g. "back").
    pub faces_down: Vec<String>,

    // ---- flight near the ground
    /// How fast the ground is coming up, m/s (+ = closing), from radar altitude changes.
    pub closure: Option<f64>,
    last_radar: Option<(f64, f64)>, // (time, radar altitude)
    /// Landing cue: below 50 m, closure over 5 m/s amber, over 10 m/s red.
    pub landing_cue: Level,
    /// Below 200 m above the ground and faster than 100 m/s, for at least 1.25 s (the warning-light hold).
    pub too_low_fast: bool,
    low_fast_since: Option<Instant>,
    /// Coming down faster than 100 m/s below 600 m: true on the one frame it starts ("Check
    /// altitude" once); re-arms only after a climb above 600 m or a slower descent.
    pub check_altitude: bool,
    check_alt_armed_off: bool,
    /// Radar altitude callout to say this frame (metres: 500, 400 … 5), while descending.
    pub radar_callout: Option<u32>,
    /// callout heights already said on this descent (re-armed once back above them)
    radar_said: Vec<u32>,
    prev_radar: Option<f64>,
}

#[derive(Default, Clone)]
pub struct PerfHist {
    pub ping: VecDeque<f32>,
    pub loss: VecDeque<f32>,
    pub server_fps: VecDeque<f32>,
    pub client_fps: VecDeque<f32>,
    last: Option<Instant>,
}

impl PerfHist {
    const LEN: usize = 60;
    fn push(q: &mut VecDeque<f32>, v: Option<f64>) {
        if let Some(v) = v {
            q.push_back(v as f32);
            while q.len() > Self::LEN {
                q.pop_front();
            }
        }
    }
}

/// The game's debug block (performance, network, server), if it's being sent.
pub fn perf_block(live: &Value) -> Option<&Value> {
    sec(live, "game").and_then(|g| g.get("debug")).filter(|d| !d.is_null())
}

impl Insights {
    pub fn update(&mut self, live: &Value) {
        self.update_at(live, Instant::now());
    }

    pub fn update_at(&mut self, live: &Value, now: Instant) {
        let t = now.duration_since(*self.start.get_or_insert(now)).as_secs_f64();
        let before = (self.threat, [&self.hydrogen, &self.oxygen, &self.body_temp].map(|e| e.as_ref().map(|e| e.level)));
        let actor = sec(live, "actor");
        let vs = sec(live, "vehicle").map(|v| &v["state"]);

        // a different ship (or none) starts every ship trend afresh
        let vkey = vs.and_then(|v| v.pointer("/class_name")).and_then(Value::as_str).unwrap_or("").to_string();
        if vkey != self.vehicle {
            self.vehicle = vkey;
            self.h2.clear();
            self.shield.clear();
            self.hull.clear();
        }

        // ---- hydrogen
        self.hydrogen = None;
        // Only while the engines run: switched off, the game reports the tank as 0%, which
        // would look like burning the whole tank at once.
        let engines_on = vs.map(|v| !present(v, "/power") || (flag(v, "/power/powerplants") && flag(v, "/power/engines"))).unwrap_or(false);
        let reading = vs.and_then(|v| num(v, "/flight/instruments/hydrogen_fuel")).map(unit);
        if !engines_on {
            self.h2.clear();
        }
        if let Some(x) = reading.filter(|_| engines_on) {
            // a sudden drop (more than 5% between samples) is a reading glitch or the engines
            // cutting out, not fuel burn: start the trend again
            if self.h2.pts.back().map(|(_, last)| last - x > 0.05).unwrap_or(false) {
                self.h2.clear();
            }
            self.h2.push(t, x, Some(0.01));
            if let Some(r) = self.h2.rate() {
                if r < -1e-5 {
                    let s = x / -r;
                    if s < 30.0 * 60.0 {
                        self.hydrogen = Some(eta(s, 5.0 * 60.0, 2.0 * 60.0, "empty"));
                    }
                }
            }
        }

        // ---- oxygen and body temperature
        self.oxygen = None;
        self.o2_rate = None;
        self.body_temp = None;
        if let Some(a) = actor {
            if let Some(x) = gauge(a, "/vitals/oxygen") {
                self.o2.push(t, x, Some(0.02));
                if let Some(r) = self.o2.rate() {
                    if r < -1e-4 {
                        let s = x / -r;
                        if s < 15.0 * 60.0 {
                            self.oxygen = Some(eta(s, 3.0 * 60.0, 60.0, "empty"));
                            self.o2_rate = Some(-r);
                        }
                    }
                }
            }
            if let Some(c) = num(a, "/vitals/body_temperature/current").filter(|c| *c > 1.0) {
                self.temp.push(t, c, None);
                let r = self.temp.rate().unwrap_or(0.0);
                if c >= TEMP_HIGH {
                    self.body_temp = Some(Eta { secs: 0.0, level: Level::Red, text: "too hot".into(), what: "39 °C" });
                } else if c <= TEMP_LOW {
                    self.body_temp = Some(Eta { secs: 0.0, level: Level::Red, text: "too cold".into(), what: "35 °C" });
                } else if r > 0.002 {
                    let s = (TEMP_HIGH - c) / r;
                    if s < 5.0 * 60.0 {
                        self.body_temp = Some(eta(s, 5.0 * 60.0, 60.0, "39 °C"));
                    }
                } else if r < -0.002 {
                    let s = (c - TEMP_LOW) / -r;
                    if s < 5.0 * 60.0 {
                        self.body_temp = Some(eta(s, 5.0 * 60.0, 60.0, "35 °C"));
                    }
                }
            }
        } else {
            self.o2.clear();
            self.temp.clear();
        }

        // ---- shields, hull, health over the last few seconds
        let shield = vs.and_then(|v| num(v, "/shields/level")).map(unit);
        let hull = vs.and_then(|v| num(v, "/health")).map(unit);
        let health = actor.and_then(|a| gauge(a, "/vitals/health"));
        if let Some(x) = shield {
            self.shield.push(t, x, None);
        }
        if let Some(x) = hull {
            self.hull.push(t, x, None);
        }
        if let Some(x) = health {
            self.health.push(t, x, Some(0.3));
        }
        let dropping = |tr: &Trend, now_v: Option<f64>, by: f64| match now_v {
            Some(x) => tr.recent_max(t, 5.0).map(|m| m - x > by).unwrap_or(false),
            None => false,
        };
        // shields switched off on purpose (generators, emitters or the whole ship) fade by
        // themselves: that isn't a sign of a fight, then or for a few seconds after they're back on
        let off = |k: &str| vs.and_then(|v| v.pointer(&format!("/power/{k}"))).and_then(Value::as_bool) == Some(false);
        // in NAV (chosen to quantum travel) the ship takes them down itself, whatever the switches say
        let nav = vs.is_some_and(|v| v.pointer("/master_mode/mode").and_then(Value::as_i64) == Some(1) || matches!(v.pointer("/quantum_travel/state").and_then(Value::as_i64), Some(3 | 4)));
        if nav || off("shield_generators") || off("shield_emitters") || off("powerplants") {
            self.shields_off_at = Some(now);
        }
        let switched_off = self.shields_off_at.is_some_and(|at| now.duration_since(at) < SHIELDS_SETTLE);
        // (for a moment first: their level can fall a frame or two before the mode or switch is said)
        let falling = !switched_off && dropping(&self.shield, shield, 0.03);
        if !falling {
            self.shields_fall_at = None;
        }
        let shields_dropping = falling && now.duration_since(*self.shields_fall_at.get_or_insert(now)) >= SHIELDS_SURE;
        let hull_dropping = dropping(&self.hull, hull, 0.01);
        let hurt = dropping(&self.health, health, 0.02);
        // time until shields / hull are gone, over the last 10 s; kept 5 s after the fall stops
        let left = |tr: &Trend, now_v: Option<f64>| -> Option<(Eta, f64)> {
            let (x, r) = (now_v?, tr.rate_recent(t, 10.0)?);
            // still falling: lower now than at some point in the last 3 s
            let falling = tr.recent_max(t, 3.0).is_some_and(|m| m - x > 0.002);
            (falling && r < -0.002 && x > 0.0).then(|| (eta(x / -r, 20.0, 8.0, "down"), -r))
        };
        let (s_now, h_now) = (if switched_off { None } else { left(&self.shield, shield) }, left(&self.hull, hull));
        match s_now {
            Some(e) => {
                self.shields_eta = Some(e);
                self.shields_eta_at = Some(t);
            }
            None if self.shields_eta_at.is_some_and(|a| t - a > 5.0) || shield.is_none() => self.shields_eta = None,
            None => {}
        }
        match h_now {
            Some(e) => {
                self.hull_eta = Some(e);
                self.hull_eta_at = Some(t);
            }
            None if self.hull_eta_at.is_some_and(|a| t - a > 5.0) || hull.is_none() => self.hull_eta = None,
            None => {}
        }

        // ---- inferred states
        let firing = sec(live, "force_feedback").and_then(|f| num(f, "/gunfire")).unwrap_or(0.0) > 0.0;
        let warned = |n: &str| vs.is_some_and(|v| lit(v, n));
        let sign = [
            (warned("misl"), "missile warning"),
            (warned("radr"), "radar lock warning"),
            (warned("hit"), "hit warning"),
            (firing, "guns firing"),
            (shields_dropping, "shields dropping"),
            (hull_dropping, "hull dropping"),
        ];
        if let Some((_, what)) = sign.iter().find(|(on, _)| *on) {
            self.combat_sign = what;
            self.combat_until = Some(now + COMBAT_HOLD);
        }
        self.combat = vs.is_some() && self.combat_until.map(|u| now < u).unwrap_or(false);

        let (mut landing_now, mut quantum_now, mut takeoff_now) = (false, false, false);
        let mut above_takeoff = false;
        self.landed = false;
        self.space = false;
        self.powered_off = false;
        let dt = self.last_tick.map(|t| now.saturating_duration_since(t).as_secs_f64().min(2.0)).unwrap_or(0.0);
        self.last_tick = Some(now);
        if let Some(v) = vs {
            let speed = num(v, "/flight/instruments/speed").unwrap_or(0.0).abs();
            let qt = v.pointer("/quantum_travel/state").and_then(Value::as_i64);
            quantum_now = matches!(qt, Some(3 | 4)) || speed > QUANTUM_SPEED;
            let gear = v.pointer("/flight/state/gear").and_then(Value::as_i64).unwrap_or(0);
            let alt = num(v, "/flight/instruments/radar_altitude").filter(|a| *a > 0.0 && *a < 1e30);
            // the landed flag, or settled on a pad (gear down, still, ground just below)
            let still = gear == 3 && speed < 0.5 && alt.map(|a| a < 5.0).unwrap_or(false);
            if !still {
                self.settled_since = None;
            } else if self.settled_since.is_none() {
                self.settled_since = Some(now);
            }
            let settled = self.settled_since.map(|t| now.saturating_duration_since(t) >= SETTLE).unwrap_or(false);
            let landed = flag(v, "/flight/state/is_landed") || settled;
            let density = num(v, "/flight/instruments/atmospheric_density").unwrap_or(0.0);
            self.space = !landed && density <= NO_AIR && alt.is_none();
            landing_now = !landed && matches!(gear, 2 | 3) && alt.map(|a| a < 500.0).unwrap_or(false) && speed < 80.0;
            self.landed = landed;
            let power = present(v, "/power");
            let plant = flag(v, "/power/powerplants");
            self.powered_off = power && !plant;
            if landed {
                self.last_landed = Some(now);
                self.takeoff_dist = 0.0;
            } else {
                self.takeoff_dist += speed * dt;
            }
            let vsi = num(v, "/flight/instruments/vertical_speed_indicator").unwrap_or(0.0);
            let recently_landed = self.last_landed.map(|t| now.duration_since(t) < TAKEOFF_WINDOW).unwrap_or(false);
            above_takeoff = alt.map(|a| a > TAKEOFF_TOP).unwrap_or(false) || (alt.is_none() && self.takeoff_dist > TAKEOFF_TOP);
            // from a planet pad: climbing and still low; from a station there's no ground below,
            // so moving away from the pad counts, until 1 km flown
            let climbing = vsi > 2.0 && alt.map(|a| a <= TAKEOFF_TOP).unwrap_or(false);
            let leaving = alt.is_none() && speed > 2.0 && self.takeoff_dist <= TAKEOFF_TOP;
            takeoff_now = plant && !landed && recently_landed && (climbing || leaving);
        }
        if takeoff_now {
            // keep it through short pauses in the climb
            self.takeoff_until = Some(now + TAKEOFF_HOLD);
        }
        if above_takeoff || self.landed {
            self.takeoff_until = None;
        }
        self.takeoff = vs.is_some() && self.takeoff_until.map(|u| now < u).unwrap_or(false);
        if landing_now {
            self.landing_until = Some(now + SHORT_HOLD);
        }
        if quantum_now {
            self.quantum_until = Some(now + SHORT_HOLD);
        }
        self.landing = vs.is_some() && !self.landed && self.landing_until.map(|u| now < u).unwrap_or(false);
        let was_quantum = self.quantum;
        self.quantum = vs.is_some() && self.quantum_until.map(|u| now < u).unwrap_or(false);
        // "Arriving": 10 s before the planned end of the jump, said once per jump
        self.arriving = false;
        if self.quantum && !was_quantum {
            self.jump_eta_max = None;
            self.arrive_said = false;
        }
        if self.quantum {
            let eta = vs.and_then(|v| num(v, "/quantum_travel/eta_seconds")).filter(|e| e.is_finite() && *e > 0.0);
            if let Some(e) = eta {
                let max = self.jump_eta_max.map_or(e, |m| m.max(e));
                self.jump_eta_max = Some(max);
                // only when the countdown passes 10 s: a jump shorter than that gets no warning
                if !self.arrive_said && max > ARRIVE_LEAD && e <= ARRIVE_LEAD {
                    self.arriving = true;
                    self.arrive_said = true;
                }
            }
        } else if was_quantum && vs.is_some() && self.jump_eta_max.is_none() && !self.arrive_said {
            // no ETA from this game build: say it as the jump ends, as before (but not when the
            // ship's data went away, e.g. leaving the seat mid-jump)
            self.arriving = true;
            self.arrive_said = true;
        }

        // ---- threat
        let (mut level, mut reason) = (Level::Calm, String::new());
        let mut raise = |l: Level, why: String| {
            if l > level {
                level = l;
                reason = why;
            }
        };
        if let Some(v) = vs {
            if matches!(light(v, "misl"), 5 | 6) {
                raise(Level::Red, "Missile warning".into());
            } else if lit(v, "misl") {
                raise(Level::Amber, "Missile lock".into());
            }
            if let Some(h) = hull {
                if h < 0.25 {
                    raise(Level::Red, format!("Hull {:.0}%", h * 100.0));
                } else if h < 0.5 {
                    raise(Level::Amber, format!("Hull {:.0}%", h * 100.0));
                }
            }
            if lit(v, "hit") {
                let weak = shield.map(|s| s < 0.25).unwrap_or(false) || hull.map(|h| h < 0.5).unwrap_or(false);
                raise(if weak { Level::Red } else { Level::Amber }, if weak { "Taking hits, shields down".into() } else { "Taking hits".into() });
            }
            if hull_dropping {
                raise(Level::Amber, "Hull damage".into());
            }
            if shields_dropping {
                raise(Level::Amber, "Shields dropping".into());
            }
            if lit(v, "radr") {
                raise(Level::Amber, "Radar warning".into());
            }
            if lit(v, "prox") {
                raise(Level::Amber, "Proximity".into());
            }
        }
        if let Some(h) = health {
            if h < 0.4 {
                raise(Level::Red, format!("Health {:.0}%", h * 100.0));
            } else if hurt {
                raise(Level::Amber, "Taking damage".into());
            }
        }
        // running out of oxygen is a threat; hydrogen and body temperature only warn on their
        // own keys and cards (no threat change, so no tone)
        if let Some(e) = self.oxygen.as_ref().filter(|e| e.level == Level::Red) {
            raise(Level::Amber, format!("Oxygen {}", e.text));
        }
        if level == Level::Calm && self.combat {
            level = Level::Amber;
            reason = "Recent combat".into();
        }
        // crime stat went up: amber for 30 s
        let cs = actor.filter(|a| present(a, "/state/location")).and_then(|a| a.pointer("/state/crime_stat")).and_then(Value::as_i64);
        if let (Some(now_cs), Some(prev)) = (cs, self.crime) {
            if now_cs > prev {
                self.crime_until = Some(now + Duration::from_secs(30));
            }
        }
        if cs.is_some() {
            self.crime = cs;
        }
        if self.crime_until.map(|u| now < u).unwrap_or(false) && level < Level::Amber {
            level = Level::Amber;
            reason = "Crime stat increased".into();
        }
        // shield faces: which one just dropped (for the face map check), which are down
        self.faces_down.clear();
        if let Some(v) = vs {
            let f = crate::shields::faces(v);
            if f.len() == self.prev_faces.len() {
                if let Some((i, d)) = f.iter().zip(&self.prev_faces).map(|(a, b)| b - a).enumerate().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()) {
                    if d > 0.02 {
                        self.last_hit_face = Some((i, now));
                    }
                }
            }
            if f.len() > 1 {
                let names = crate::shields::map(f.len());
                let all_down = f.iter().all(|x| *x < 0.2);
                for (x, n) in f.iter().zip(names.iter()) {
                    if *x < 0.2 && !all_down && !self.faces_down.contains(n) {
                        self.faces_down.push(n.clone());
                    }
                }
                if let Some(n) = self.faces_down.first() {
                    if level < Level::Amber {
                        level = Level::Amber;
                        reason = format!("{} shields down", crate::shields::label(n));
                    }
                }
            }
            self.prev_faces = f;
        } else {
            self.prev_faces.clear();
        }
        // ground closure rate, landing cue, too low and too fast
        // exactly 0 counts as "no reading" too (an unset field), like the game's 3.4e38 marker
        let radar = vs.and_then(|v| num(v, "/flight/instruments/radar_altitude")).filter(|a| *a > 0.0 && *a < 1e30);
        let landed_now = vs.map(|v| flag(v, "/flight/state/is_landed")).unwrap_or(false);
        match (radar, self.last_radar) {
            (Some(a), Some((pt, pa))) if t - pt >= 0.05 => {
                let dt = t - pt;
                let rate = (pa - a) / dt; // + = ground getting closer
                if rate.abs() < 2000.0 {
                    // ease it so one noisy reading doesn't flash the cue
                    let k = (dt / 0.6).min(1.0);
                    self.closure = Some(self.closure.unwrap_or(rate) * (1.0 - k) + rate * k);
                } else {
                    self.closure = None; // a jump (cliff edge, terrain switch): start again
                }
                self.last_radar = Some((t, a));
            }
            (Some(a), None) => self.last_radar = Some((t, a)),
            (Some(_), Some(_)) => {}
            (None, _) => {
                self.last_radar = None;
                self.closure = None;
            }
        }
        self.landing_cue = match (radar, self.closure) {
            (Some(a), Some(c)) if a < 50.0 && !landed_now && c > 10.0 => Level::Red,
            (Some(a), Some(c)) if a < 50.0 && !landed_now && c > 5.0 => Level::Amber,
            _ => Level::Calm,
        };
        let vsi = vs.and_then(|v| num(v, "/flight/instruments/vertical_speed_indicator")).unwrap_or(0.0);
        let steep = radar.map(|a| a < 600.0).unwrap_or(false) && vsi < -100.0 && !landed_now;
        self.check_altitude = steep && !self.check_alt_armed_off;
        self.check_alt_armed_off = steep;
        // radar altitude callouts: each height once as you descend through it; said again only
        // after climbing back well above it (so terrain bumps don't repeat it)
        self.radar_callout = None;
        let descending = self.closure.map(|c| c > 0.3).unwrap_or(false) || vsi < -0.3;
        let qt = vs.map(|v| matches!(v.pointer("/quantum_travel/state").and_then(Value::as_i64), Some(3 | 4))).unwrap_or(false);
        if let Some(a) = radar {
            self.radar_said.retain(|&h| a <= h as f64 * 1.2 + 3.0);
            if let Some(p) = self.prev_radar {
                if descending && !landed_now && !qt {
                    // the lowest height crossed since the last reading
                    let crossed = RADAR_CALLOUTS.iter().copied().filter(|&h| p > h as f64 && a <= h as f64 && !self.radar_said.contains(&h)).min();
                    if let Some(h) = crossed {
                        // the ones skipped on a fast drop count as said
                        self.radar_said.extend(RADAR_CALLOUTS.iter().copied().filter(|&x| x >= h && p > x as f64));
                        self.radar_callout = Some(h);
                    }
                }
            }
        } else {
            self.radar_said.clear();
        }
        self.prev_radar = radar;
        let speed = vs.and_then(|v| num(v, "/flight/instruments/speed")).unwrap_or(0.0).abs();
        let low_fast = radar.map(|a| a < 200.0).unwrap_or(false) && speed > 100.0 && !landed_now;
        if low_fast {
            let since = *self.low_fast_since.get_or_insert(now);
            self.too_low_fast = now.duration_since(since) >= Duration::from_millis(1250);
        } else {
            self.low_fast_since = None;
            self.too_low_fast = false;
        }

        // performance history and server / connection health
        let perf = perf_block(live);
        if self.perf.last.map(|t| now.duration_since(t) >= Duration::from_secs(1)).unwrap_or(true) {
            self.perf.last = Some(now);
            if let Some(d) = perf {
                PerfHist::push(&mut self.perf.ping, d.pointer("/network/ping_ms").and_then(Value::as_f64));
                PerfHist::push(&mut self.perf.loss, d.pointer("/network/packet_loss_percent").and_then(Value::as_f64));
                PerfHist::push(&mut self.perf.server_fps, d.pointer("/server/fps").and_then(Value::as_f64).filter(|x| *x > 0.0));
                PerfHist::push(&mut self.perf.client_fps, num(d, "/fps").filter(|x| *x > 0.0));
            }
        }
        let held = |since: &mut Option<Instant>, bad: bool| -> bool {
            if bad {
                now.duration_since(*since.get_or_insert(now)) >= Duration::from_secs(10)
            } else {
                *since = None;
                false
            }
        };
        let sfps = perf.and_then(|d| d.pointer("/server/fps")).and_then(Value::as_f64).unwrap_or(0.0);
        self.server_degraded = held(&mut self.degraded_since, sfps > 0.0 && sfps < 10.0);
        let ping = perf.and_then(|d| d.pointer("/network/ping_ms")).and_then(Value::as_f64).unwrap_or(0.0);
        let loss = perf.and_then(|d| d.pointer("/network/packet_loss_percent")).and_then(Value::as_f64).unwrap_or(0.0);
        self.connection_poor = held(&mut self.poor_since, loss > 2.0 || ping > 250.0);

        self.threat_rose = level > before.0;
        self.threat = level;
        self.threat_reason = reason;
        // only oxygen beeps; hydrogen and body temperature warn silently (colour and text)
        let o2 = self.oxygen.as_ref().map(|e| e.level);
        self.eta_turned_red = o2 == Some(Level::Red) && before.1[1] != Some(Level::Red);
        self.o2_turned_amber = o2 == Some(Level::Amber) && !matches!(before.1[1], Some(Level::Amber | Level::Red));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn performance_needs_debug_info() {
        // 5.0 with Debug Info on, then off (the game block comes without its debug part)
        let mut live = crate::telemetry::sample_50(true);
        assert!(super::sec_present(&live, "game") && super::perf_block(&live).is_some());
        live["sections"]["game"]["data"]["debug"] = serde_json::Value::Null;
        assert!(super::sec_present(&live, "game") && super::perf_block(&live).is_none());
        // LIVE 4.10 sends no game block at all: nothing to say about Debug Info
        live["sections"].as_object_mut().unwrap().remove("game");
        assert!(!super::sec_present(&live, "game"));
    }

    use super::*;
    use serde_json::json;

    fn frame(actor: Value, vehicle: Option<Value>, ff: Option<Value>) -> Value {
        let mut s = json!({ "actor": { "stale": false, "data": actor } });
        if let Some(v) = vehicle {
            s["vehicle"] = json!({ "stale": false, "data": { "state": v } });
        }
        if let Some(f) = ff {
            s["force_feedback"] = json!({ "stale": false, "data": f });
        }
        json!({ "sections": s })
    }

    #[test]
    fn shields_down_in_and_it_fades_after_the_fall_stops() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let ship = |sh: f64| frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow", "shields": { "level": sh }, "health": 0.9 })), None);
        // 5% a second from 60%: down in about 12 s at 3 s in (45% left)
        for k in 0..=30 {
            ins.update_at(&ship(0.60 - 0.05 * k as f64 * 0.1), t0 + Duration::from_millis(k * 100));
        }
        let (e, r) = ins.shields_eta.clone().expect("dropping");
        assert!((r - 0.05).abs() < 0.005, "{r}");
        assert!((e.secs - 9.0).abs() < 1.0, "{}", e.secs);
        assert!(ins.hull_eta.is_none(), "the hull isn't falling");
        // steady from here: kept for 5 s, then gone
        for k in 31..=60 {
            ins.update_at(&ship(0.45), t0 + Duration::from_millis(k * 100));
        }
        assert!(ins.shields_eta.is_some(), "still shown 3 s after");
        for k in 61..=120 {
            ins.update_at(&ship(0.45), t0 + Duration::from_millis(k * 100));
        }
        assert!(ins.shields_eta.is_none(), "gone 5 s after the fall stopped");
    }

    #[test]
    fn hydrogen_time_left() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        // 1% a second from 60%: about a minute left
        for k in 0..=150 {
            let x = 0.60 - 0.01 * (k as f64 * 0.1);
            let f = frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow", "flight": { "instruments": { "hydrogen_fuel": x } } })), None);
            ins.update_at(&f, t0 + Duration::from_millis(k * 100));
        }
        let e = ins.hydrogen.clone().expect("prediction");
        assert!((e.secs - 45.0).abs() < 5.0, "{e:?}");
        assert_eq!(e.level, Level::Red);
        assert!(!ins.eta_turned_red, "hydrogen warns without a beep");
        assert_eq!(ins.threat, Level::Calm, "low hydrogen doesn't raise the threat (no tone)");
        // refuel: the prediction goes away
        for k in 151..=260 {
            let f = frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow", "flight": { "instruments": { "hydrogen_fuel": 1.0 } } })), None);
            ins.update_at(&f, t0 + Duration::from_millis(k * 100));
        }
        assert!(ins.hydrogen.is_none());
    }

    #[test]
    fn combat_and_threat() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let calm = frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow", "health": 1.0, "annunciators": { "radr": 1 } })), None);
        ins.update_at(&calm, t0);
        assert!(!ins.combat);
        assert_eq!(ins.threat, Level::Calm);
        let missile = frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow", "health": 1.0, "annunciators": { "misl": 6 } })), None);
        ins.update_at(&missile, t0 + Duration::from_secs(1));
        assert!(ins.combat && ins.threat_rose);
        assert_eq!(ins.threat, Level::Red);
        // lights go out: still "combat" (amber) for 60 s, then calm
        ins.update_at(&calm, t0 + Duration::from_secs(5));
        assert!(ins.combat);
        assert_eq!(ins.threat, Level::Amber);
        assert!(!ins.threat_rose);
        ins.update_at(&calm, t0 + Duration::from_secs(55));
        assert!(ins.combat, "still in combat 54 s after the last sign");
        ins.update_at(&calm, t0 + Duration::from_secs(62));
        assert!(!ins.combat);
        assert_eq!(ins.threat, Level::Calm);
        // shields switched off on purpose fade by themselves: no fight
        let mut quiet = Insights::default();
        let shields = |level: f64, on: bool| frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow", "health": 1.0, "shields": { "level": level, "faces": [level] },
            "power": { "powerplants": true, "shield_generators": on, "shield_emitters": true } })), None);
        quiet.update_at(&shields(1.0, true), t0);
        for (k, level) in [0.8, 0.5, 0.2, 0.0].into_iter().enumerate() {
            quiet.update_at(&shields(level, false), t0 + Duration::from_secs(1 + k as u64));
            assert!(!quiet.combat, "shields off, falling to {level}");
        }
        quiet.update_at(&shields(0.1, true), t0 + Duration::from_secs(6));
        assert!(!quiet.combat, "back on, rising");
        // the same fall with the shields on is taking fire
        let mut hit = Insights::default();
        hit.update_at(&shields(1.0, true), t0);
        hit.update_at(&shields(0.8, true), t0 + Duration::from_secs(1));
        assert!(!hit.combat, "not on the first look");
        hit.update_at(&shields(0.7, true), t0 + Duration::from_millis(1600));
        assert!(hit.combat && hit.combat_sign == "shields dropping");
        // choosing quantum mode takes the shields down (MOLE at MIC-L2, 28 Dec 2026): no fight, not even
        // if the level falls before the mode changes, or the switches say they're on
        for switches in [true, false] {
            let mut nav = Insights::default();
            let ship = |level: f64, mode: i64, on: bool| frame(json!({}), Some(json!({ "class_name": "ARGO_MOLE", "health": 1.0, "shields": { "level": level, "faces": [level] },
                "power": { "powerplants": true, "shield_generators": on, "shield_emitters": on }, "master_mode": { "mode": mode, "spooled": false }, "quantum_travel": { "state": 2 } })), None);
            let at = |ms: u64| t0 + Duration::from_millis(ms);
            nav.update_at(&ship(1.0, 2, true), at(0));
            for (ms, level, mode) in [(50, 0.99, 2), (300, 0.96, 2), (350, 0.95, 1), (1300, 0.86, 1), (3300, 0.62, 1), (6400, 0.25, 1), (8400, 0.0, 1), (20_000, 0.0, 1)] {
                nav.update_at(&ship(level, mode, mode == 2 || switches), at(ms));
                assert!(!nav.combat && nav.threat == Level::Calm && nav.shields_eta.is_none(), "{ms} ms: {} {}", nav.combat_sign, nav.threat_reason);
            }
            // back to SCM: they come up again
            for (ms, level) in [(21_000, 0.05), (24_000, 0.4), (29_000, 0.9), (31_000, 1.0)] {
                nav.update_at(&ship(level, 2, true), at(ms));
                assert!(!nav.combat, "{ms} ms");
            }
            // being shot at in NAV still counts
            let mut v = ship(0.0, 1, false);
            v["sections"]["vehicle"]["data"]["state"]["annunciators"] = json!({ "hit": 6 });
            nav.update_at(&v, at(32_000));
            assert!(nav.combat);
        }
        // firing your own guns counts as combat
        let firing = frame(json!({}), Some(json!({ "class_name": "ANVL_Arrow" })), Some(json!({ "gunfire": 0.4 })));
        ins.update_at(&firing, t0 + Duration::from_secs(63));
        assert!(ins.combat);
    }

    #[test]
    fn landing_and_quantum() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let approach = frame(json!({}), Some(json!({ "class_name": "X", "flight": { "state": { "gear": 3 }, "instruments": { "speed": 20.0, "radar_altitude": 80.0 } } })), None);
        ins.update_at(&approach, t0);
        assert!(ins.landing && !ins.landed);
        let down = frame(json!({}), Some(json!({ "class_name": "X", "flight": { "state": { "gear": 3, "is_landed": true }, "instruments": { "radar_altitude": 1.0 } } })), None);
        ins.update_at(&down, t0 + Duration::from_secs(1));
        assert!(ins.landed && !ins.landing);
        let qt = frame(json!({}), Some(json!({ "class_name": "X", "flight": { "instruments": { "speed": 2.0e7 } } })), None);
        ins.update_at(&qt, t0 + Duration::from_secs(2));
        assert!(ins.quantum);
    }

    #[test]
    fn body_temperature_rising() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        for k in 0..=120 {
            let c = 37.0 + 0.01 * (k as f64 * 0.1); // 0.01 °C/s
            let f = frame(json!({ "vitals": { "body_temperature": { "current": c, "max": 100.0 } } }), None, None);
            ins.update_at(&f, t0 + Duration::from_millis(k * 100));
        }
        let e = ins.body_temp.clone().expect("prediction");
        assert_eq!(e.what, "39 °C");
        assert!(e.secs > 150.0 && e.secs < 210.0, "{e:?}");
    }

    #[test]
    fn takeoff_and_powered_off() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let ship = |plant: bool, landed: bool, alt: f64, vsi: f64| {
            frame(json!({}), Some(json!({ "class_name": "X", "power": { "powerplants": plant },
                "flight": { "state": { "is_landed": landed }, "instruments": { "radar_altitude": alt, "vertical_speed_indicator": vsi } } })), None)
        };
        ins.update_at(&ship(false, true, 1.0, 0.0), at(0));
        assert!(ins.powered_off && !ins.takeoff);
        ins.update_at(&ship(true, true, 1.0, 0.0), at(5_000));
        assert!(!ins.powered_off && !ins.takeoff);
        ins.update_at(&ship(true, false, 20.0, 6.0), at(10_000));
        assert!(ins.takeoff);
        ins.update_at(&ship(true, false, 60.0, 0.0), at(12_000)); // brief hover: still taking off
        assert!(ins.takeoff);
        ins.update_at(&ship(true, false, 60.0, 0.0), at(16_000)); // stopped climbing 5 s+
        assert!(!ins.takeoff);
        ins.update_at(&ship(true, false, 200.0, 8.0), at(17_000));
        assert!(ins.takeoff);
        ins.update_at(&ship(true, false, 1500.0, 8.0), at(30_000)); // above 1 km: over
        assert!(!ins.takeoff);
        // climbing long after leaving the pad isn't a takeoff
        ins.update_at(&ship(true, false, 300.0, 8.0), at(200_000));
        assert!(!ins.takeoff);
    }

    /// A station pad: the landed flag may not be set, there's no atmosphere outside, and no
    /// ground below once clear of the station.
    #[test]
    fn station_pad_takeoff_and_space() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // landed flag, gear, radar altitude (0 = no reading), speed, density
        let ship = |landed: bool, gear: i64, alt: f64, speed: f64, density: f64| {
            frame(json!({}), Some(json!({ "class_name": "X", "power": { "powerplants": true },
                "flight": { "state": { "is_landed": landed, "gear": gear },
                    "instruments": { "radar_altitude": alt, "speed": speed, "atmospheric_density": density } } })), None)
        };
        // settled on the pad without the landed flag: landed after 2 s
        ins.update_at(&ship(false, 3, 1.2, 0.0, 1.0), at(0));
        assert!(!ins.landed && !ins.space);
        ins.update_at(&ship(false, 3, 1.2, 0.0, 1.0), at(2_100));
        assert!(ins.landed && !ins.space && !ins.takeoff);
        // lift off and fly out of the hangar: taking off
        ins.update_at(&ship(false, 3, 6.0, 4.0, 1.0), at(3_000));
        assert!(!ins.landed && !ins.space);
        ins.update_at(&ship(false, 1, 0.0, 30.0, 0.0), at(4_000));
        assert!(ins.takeoff && ins.space, "outside: no air, no ground");
        // 1 km flown from the pad: takeoff is over, still in space
        for k in 0..40 {
            ins.update_at(&ship(false, 1, 0.0, 60.0, 0.0), at(5_000 + k * 1_000));
        }
        assert!(!ins.takeoff && ins.space);
        // gear down and hovering still in space isn't landed (no ground below)
        for k in 0..4 {
            ins.update_at(&ship(false, 3, 0.0, 0.0, 0.0), at(50_000 + k * 1_000));
        }
        assert!(!ins.landed && ins.space);
        // low over an airless moon: ground below, so not space
        ins.update_at(&ship(false, 1, 300.0, 80.0, 0.0), at(60_000));
        assert!(!ins.space);
        // the game's own flag still works on its own
        ins.update_at(&ship(true, 3, 1.0, 0.0, 0.0), at(61_000));
        assert!(ins.landed && !ins.space);
    }

    #[test]
    fn engines_off_is_not_running_out() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let ship = |engines: bool, h2: f64| frame(json!({}), Some(json!({ "class_name": "X",
            "power": { "powerplants": true, "engines": engines },
            "flight": { "instruments": { "hydrogen_fuel": h2 } } })), None);
        for k in 0..=100 {
            ins.update_at(&ship(true, 0.80), t0 + Duration::from_millis(k * 100));
        }
        // engines off: the game reports 0%
        for k in 101..=250 {
            ins.update_at(&ship(false, 0.0), t0 + Duration::from_millis(k * 100));
            assert!(ins.hydrogen.is_none() && !ins.threat_rose && !ins.eta_turned_red, "at {k}");
        }
        // and back on: no false alarm from the jump either
        for k in 251..=400 {
            ins.update_at(&ship(true, 0.80), t0 + Duration::from_millis(k * 100));
            assert!(ins.hydrogen.is_none() && !ins.threat_rose, "at {k}");
        }
        assert_eq!(ins.threat, Level::Calm);
    }

    #[test]
    fn closure_cue_and_too_low_fast() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let ship = |alt: f64, speed: f64| frame(json!({}), Some(json!({ "class_name": "X",
            "flight": { "state": { "is_landed": false }, "instruments": { "radar_altitude": alt, "speed": speed } } })), None);
        // descending at 12 m/s through 60..35 m: closure ~12, red cue once below 50 m
        for k in 0..=20 {
            let alt = 60.0 - 12.0 * k as f64 * 0.1;
            ins.update_at(&ship(alt, 12.0), t0 + Duration::from_millis(k * 100));
        }
        let c = ins.closure.expect("closure");
        assert!((c - 12.0).abs() < 1.5, "{c}");
        assert_eq!(ins.landing_cue, Level::Red);
        assert!(!ins.too_low_fast);
        // skimming at 20 m and 120 m/s: too low and fast after 1.25 s
        let mut t = 2100;
        for _ in 0..30 {
            ins.update_at(&ship(20.0, 120.0), t0 + Duration::from_millis(t));
            t += 100;
        }
        assert!(ins.too_low_fast);
        assert_eq!(ins.landing_cue, Level::Calm, "level flight: no closure");
        // the "no reading" value clears it all
        ins.update_at(&ship(3.4028234663852886e38, 60.0), t0 + Duration::from_millis(t));
        assert!(ins.closure.is_none() && !ins.too_low_fast);
    }

    #[test]
    fn arriving_ten_seconds_before_the_end_of_a_jump() {
        // one jump: (qt state, eta) per 500 ms tick, then 5 s of normal flight (or no ship data)
        let run = |steps: &[(i64, Option<f64>)], then_ship: bool| -> Vec<usize> {
            let mut ins = Insights::default();
            let t0 = Instant::now();
            let ship = |state: i64, eta: Option<f64>| {
                let mut qt = json!({ "state": state });
                if let Some(e) = eta {
                    qt["eta_seconds"] = json!(e);
                }
                frame(json!({}), Some(json!({ "class_name": "X", "quantum_travel": qt })), None)
            };
            let mut said = Vec::new();
            let mut t = 0u64;
            for (i, (st, eta)) in steps.iter().enumerate() {
                ins.update_at(&ship(*st, *eta), t0 + Duration::from_millis(t));
                t += 500;
                if ins.arriving {
                    said.push(i);
                }
            }
            for k in 0..10 {
                let f = if then_ship { ship(0, None) } else { frame(json!({}), None, None) };
                ins.update_at(&f, t0 + Duration::from_millis(t));
                t += 500;
                if ins.arriving {
                    said.push(steps.len() + k);
                }
            }
            said
        };
        // a 30 s jump counting down: said once, on the first reading at or under 10 s
        let jump: Vec<(i64, Option<f64>)> = (0..=60).map(|k| (3, Some(30.0 - k as f64 * 0.5))).collect();
        assert_eq!(run(&jump, true), vec![40]);
        // pulled out early (interdiction) with 20 s still to go: nothing
        let cut: Vec<(i64, Option<f64>)> = (0..=20).map(|k| (3, Some(30.0 - k as f64 * 0.5))).collect();
        assert!(run(&cut, true).is_empty());
        // a jump shorter than 10 s: no warning
        let short: Vec<(i64, Option<f64>)> = (0..=16).map(|k| (3, Some(8.0 - k as f64 * 0.5))).collect();
        assert!(run(&short, true).is_empty());
        // no ETA from the game: said as the jump ends (after the 3 s hold), once
        let blind = vec![(3, None); 10];
        assert_eq!(run(&blind, true).len(), 1);
        // no ETA and the ship's data goes away (left the seat): nothing
        assert!(run(&blind, false).is_empty());
    }

    #[test]
    fn radar_callouts_on_descent() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let mut t = 0u64;
        let ship = |alt: f64, vsi: f64| frame(json!({}), Some(json!({ "class_name": "X",
            "flight": { "state": { "is_landed": false }, "instruments": { "radar_altitude": alt, "vertical_speed_indicator": vsi } } })), None);
        let mut said = Vec::new();
        let mut fly = |ins: &mut Insights, alt: f64, vsi: f64, said: &mut Vec<u32>| {
            ins.update_at(&ship(alt, vsi), t0 + Duration::from_millis(t));
            t += 200;
            if let Some(h) = ins.radar_callout {
                said.push(h);
            }
        };
        // a steady descent from 600 m to 3 m: every height once, in order
        let mut a = 600.0;
        while a > 3.0 {
            fly(&mut ins, a, -10.0, &mut said);
            a -= if a > 60.0 { 7.0 } else { 1.0 };
        }
        assert_eq!(said, RADAR_CALLOUTS.to_vec());
        // hovering up and down a little at 9-11 m doesn't repeat "ten"
        said.clear();
        for k in 0..20 {
            let alt = if k % 2 == 0 { 11.0 } else { 9.0 };
            fly(&mut ins, alt, if k % 2 == 0 { 2.0 } else { -2.0 }, &mut said);
        }
        assert!(said.is_empty(), "{said:?}");
        // climbing doesn't call; after climbing well above 100 m, coming down calls "one hundred" again
        said.clear();
        for alt in [30.0, 60.0, 90.0, 125.0, 140.0] {
            fly(&mut ins, alt, 10.0, &mut said);
        }
        assert!(said.is_empty());
        for alt in [120.0, 105.0, 98.0, 80.0] {
            fly(&mut ins, alt, -8.0, &mut said);
        }
        assert_eq!(said, vec![100]);
        // a fast drop past several heights says only the lowest
        let mut ins = Insights::default();
        said.clear();
        for alt in [700.0, 650.0, 180.0] {
            fly(&mut ins, alt, -200.0, &mut said);
        }
        assert_eq!(said, vec![200]);
    }

    #[test]
    fn check_altitude_once_then_rearms() {
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let ship = |alt: f64, vsi: f64| frame(json!({}), Some(json!({ "class_name": "X",
            "flight": { "state": { "is_landed": false }, "instruments": { "radar_altitude": alt, "vertical_speed_indicator": vsi } } })), None);
        let mut fired = 0;
        let mut t = 0;
        let mut step = |ins: &mut Insights, alt: f64, vsi: f64| { ins.update_at(&ship(alt, vsi), t0 + Duration::from_millis(t)); t += 100; ins.check_altitude };
        // diving at 120 m/s from 700 m down to 300 m: fires once, crossing 600 m
        for k in 0..34 {
            if step(&mut ins, 700.0 - 12.0 * k as f64, -120.0) { fired += 1; }
        }
        assert_eq!(fired, 1);
        // still diving lower: no repeat
        assert!(!step(&mut ins, 290.0, -120.0));
        // slow the descent, then dive again: fires again
        assert!(!step(&mut ins, 285.0, -40.0));
        assert!(step(&mut ins, 280.0, -130.0));
        // fast descent above 600 m never fires
        let mut high = Insights::default();
        high.update_at(&ship(900.0, -150.0), t0);
        assert!(!high.check_altitude);
    }
}
