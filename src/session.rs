//! Session log, earnings and trip computer.
//!
//! Fed every frame with the live telemetry and the derived `Insights`. Keeps a timeline of
//! what happened (quantum jumps, flights, deaths, hits, contracts, crime stat, wallet), the
//! session's earnings, and trip figures (hydrogen used, jump times, distance travelled).
//!
//! A session starts with the first character data and ends after SESSION_GAP without any;
//! the window then shows a summary and saves it to ~/.local/share/star-panel/sessions/.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::smart::Insights;

/// No character or ship data for this long = you logged off.
pub const SESSION_GAP: Duration = Duration::from_secs(30);
/// The stream gone and the game's telemetry port closed (game closed) for this long = the session
/// is over. While the port is still open it's only a hiccup, and SESSION_GAP applies.
pub const TELEMETRY_GONE: Duration = Duration::from_secs(2);
/// How often the summary's graphs take a sample.
const SAMPLE_EVERY: f64 = 10.0;

/// What you were doing, for the summary's time and earnings split.
pub const ACTIVITIES: [&str; 7] = ["On foot", "Flying", "Quantum", "Combat", "Mining", "Salvage", "Landed"];

/// One point of the summary's graphs.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub t: f64, // seconds since the session started
    pub wallet: Option<i64>,
    pub h2: Option<f64>,
    pub qt: Option<f64>,
    pub activity: usize,
}
const HIT_GAP: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Flight {
    pub secs: f64,
    pub h2_used: f64, // fraction of a full tank
    pub distance_m: f64,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub secs: f64,
    pub h2_used: f64,
    /// quantum fuel burned, as a fraction of a full tank
    pub qt_used: f64,
    pub distance_m: f64,
    /// worked out from the fuel: the game didn't say how far it was
    pub estimated: bool,
    pub to: String,
}

struct Open {
    at: Instant,
    h2: Option<f64>,
    qt: Option<f64>,
    dist: f64,
    place: String,
    /// a jump: on its way (not just aligning), how far it's come, and what the game last said is left and when
    went: bool,
    covered: f64,
    left: Option<(f64, Instant)>,
}

impl Open {
    fn new(at: Instant, h2: Option<f64>, qt: Option<f64>, dist: f64, place: String) -> Self {
        Open { at, h2, qt, dist, place, went: false, covered: 0.0, left: None }
    }
}

/// Nothing jumps this fast (m/s): a bigger step in the distance left is another leg or place, not travel.
const JUMP_TOP: f64 = 1.0e9;

#[derive(Default)]
pub struct Session {
    save: bool,
    pub active: bool,
    pub started_unix: u64,
    started: Option<Instant>,
    /// when the session ended (the last game data): the summary's numbers stop here
    ended: Option<Instant>,
    pub ended_unix: Option<u64>,
    last_data: Option<Instant>,
    last_tick: Option<Instant>,
    events_seen: Option<u64>,

    pub wallet_start: Option<i64>,
    pub wallet: Option<i64>,
    /// payments in the game's log during this session: (unix time, notification number, aUEC). They
    /// stand in for the balance when the game doesn't send it.
    paid: Vec<(u64, u32, i64)>,
    /// when the first balance came
    balance_since: u64,
    pub timeline: Vec<(u64, String)>,
    pub distance_m: f64,
    pub flights: Vec<Flight>,
    pub jumps: Vec<Jump>,
    pub hits: u32,
    pub deaths: u32,
    pub downed: u32,

    flight: Option<Open>,
    jump: Option<Open>,
    last_qt: Option<f64>,
    /// when the last jump ended, until you land (how long landing after a jump takes)
    arrived: Option<Instant>,
    landed: Option<bool>,
    quantum: bool,
    hit_lit: bool,
    last_hit: Option<Instant>,
    crime: Option<i64>,
    contract: Option<(String, i64, i64)>, // title, completed, total
    contract_warned: (bool, bool),        // 10 min and 2 min warnings given for the current contract
    vehicle: String,
    /// the ship's class name as telemetry sends it ("MISC_Prospector"): whose fuel rate a jump counts for
    pub vehicle_class: String,
    // location intelligence (5.0)
    armistice: Option<bool>,
    jurisdiction: Option<String>,
    trail: Vec<String>,                 // places visited, in order
    trail_pending: Option<(String, Instant)>,
    // server (GameFrame)
    pub shard: Option<String>,
    server_fps: (f64, u32),             // sum, samples
    server_sample_at: Option<Instant>,
    /// Things worth announcing (voice line key, text), taken by the window each frame.
    pub notices: Vec<(&'static str, String)>,
    /// The last law change, for the deck's flash: "armistice_in", "armistice_out", "crime_up",
    /// "crime_down" or "crime_clear", and when.
    pub law: Option<(&'static str, Instant)>,

    /// Set when a session ends: the text summary (the window shows it once).
    pub summary: Option<String>,

    /// The summary's graphs: a sample every SAMPLE_EVERY seconds.
    pub samples: Vec<Sample>,
    /// Seconds and aUEC earned per activity (ACTIVITIES order).
    pub activity_secs: [f64; 7],
    /// in the main menu, loading, or with a menu open (5.0): not play, so not in aUEC per hour
    pub menu_secs: f64,
    pub activity_earned: [i64; 7],
    activity: usize,
    telemetry_lost: Option<Instant>,
    stream_seen: bool, // the telemetry stream was connected (so its going away means the game closed)
    /// seconds of work with something to sell (mining, salvage) since the last sale
    work_since: [f64; 7],
    /// Contracts paid, from the game's log: (title, how many, aUEC), in the order they were first done.
    pub contracts: Vec<(String, u32, i64)>,
    /// balance changes booked to activities that may still turn out to be a contract's pay
    gains: Vec<Gain>,
    /// contract pay the balance hasn't shown yet
    owed: Vec<(Instant, i64)>,
    /// in combat at the last look (for the timeline)
    fighting: bool,
}

/// Activities with something to sell: money that comes in afterwards is theirs. Not combat: that
/// pays by contract, and the log names those.
const WORK: [usize; 2] = [4, 5];
/// Less work than this (seconds) since the last sale doesn't explain a payment.
const WORK_MIN: f64 = 60.0;
/// The balance and the log tell of the same payment at most this far apart.
const SAME_PAYMENT: Duration = Duration::from_secs(60);

/// A balance change booked to activities.
struct Gain {
    at: Instant,
    shares: [i64; 7],
    /// the work it was credited to, given back if it was a contract's pay after all
    work: [f64; 7],
}

/// What you're doing now (ACTIVITIES index).
pub fn activity(live: &Value, ins: &Insights) -> usize {
    let actor = sec(live, "actor");
    let vs = sec(live, "vehicle").map(|v| &v["state"]);
    let mode = actor.and_then(|a| a.pointer("/state/operator_mode")).and_then(Value::as_i64);
    let seated = actor.and_then(|a| a.pointer("/state/locomotion")).and_then(Value::as_i64) == Some(3);
    if vs.is_none() && !seated {
        return 0;
    }
    // combat only from the signs of a fight (smart.rs: hits, firing, warnings, shields or hull
    // dropping). The game's operator modes 3 (guns: all ordinary flying in SCM, landed too), 4
    // (turret) and 5 (missiles) aren't one: refuelling on a pad was booked to combat (21 Dec 2026)
    if ins.combat {
        3
    } else if ins.quantum {
        2
    } else if mode == Some(7) {
        4
    } else if mode == Some(11) {
        5
    } else if ins.landed {
        6
    } else {
        1
    }
}

fn sec<'a>(live: &'a Value, k: &str) -> Option<&'a Value> {
    let x = live.pointer(&format!("/sections/{k}"))?;
    (!x["stale"].as_bool().unwrap_or(true)).then(|| &x["data"])
}
fn num(v: &Value, p: &str) -> Option<f64> {
    v.pointer(p).and_then(Value::as_f64)
}
fn text<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or("")
}

pub fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// A distance in the largest unit up to Gm (never Tm): "2,310 Gm", "38.42 Gm", "4.2 km".
pub fn dist(m: f64) -> String {
    if m >= 1.0e12 {
        format!("{} Gm", thousands((m / 1.0e9).round() as i64))
    } else if m >= 1.0e9 {
        format!("{:.2} Gm", m / 1.0e9)
    } else if m >= 1.0e6 {
        format!("{:.1} Mm", m / 1.0e6)
    } else if m >= 1000.0 {
        format!("{:.1} km", m / 1000.0)
    } else {
        format!("{m:.0} m")
    }
}

pub fn dur(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, s % 3600 / 60)
    } else if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

/// Local wall-clock time (year, month, day, hour, minute) for a unix time.
#[cfg(windows)]
fn local(secs: u64) -> (i32, u32, u32, u32, u32) {
    crate::win::local(secs)
}

#[cfg(not(windows))]
fn local(secs: u64) -> (i32, u32, u32, u32, u32) {
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32)
}

pub fn clock(secs: u64) -> String {
    let (_, _, _, h, m) = local(secs);
    format!("{h:02}:{m:02}")
}

/// Local (year, month, day, hour, minute).
pub fn local_parts(secs: u64) -> (i32, u32, u32, u32, u32) {
    local(secs)
}

/// Local weekday, short ("Mon").
pub fn weekday(secs: u64) -> &'static str {
    let (y, m, d, _, _) = local(secs);
    // Sakamoto's method
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w = (y + y / 4 - y / 100 + y / 400 + t[(m - 1) as usize] + d as i32).rem_euclid(7);
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][w as usize]
}

/// Where you are: the most specific place name, if the game sends it (5.0).
fn place(actor: Option<&Value>) -> String {
    actor
        .and_then(|a| a.pointer("/state/location/hierarchy"))
        .and_then(Value::as_array)
        .and_then(|h| h.iter().rev().map(|p| text(p, "/display_name")).find(|n| !n.is_empty()))
        .unwrap_or("")
        .to_string()
}

impl Session {
    /// `save`: write the summary to disk when the session ends (the window does; the deck
    /// plugin keeps its own copy only for the Wallet key).
    pub fn new(save: bool) -> Self {
        Session { save, ..Default::default() }
    }

    /// Book money that no contract explains to an activity. Earned while mining or salvaging, it's
    /// that work's; earned afterwards (landed, on foot: selling ore) it goes to such work done since
    /// the last sale, split by time. Anything else, and spending, goes to what you're doing.
    fn credit(&mut self, d: i64, now: Instant) {
        let a = self.activity;
        let mut shares = [0i64; 7];
        let mut work = [0.0; 7];
        let total: f64 = self.work_since.iter().sum();
        if d > 0 && WORK.contains(&a) {
            shares[a] = d;
            work[a] = std::mem::take(&mut self.work_since[a]);
        } else if d > 0 && total >= WORK_MIN {
            let mut left = d;
            for k in WORK {
                shares[k] = ((d as f64 * self.work_since[k] / total).round() as i64).min(left);
                left -= shares[k];
            }
            shares[WORK[0]] += left;
            work = std::mem::take(&mut self.work_since);
        } else {
            shares[a] = d;
        }
        for k in 0..7 {
            self.activity_earned[k] += shares[k];
        }
        self.gains.retain(|g| now.saturating_duration_since(g.at) <= SAME_PAYMENT);
        if d > 0 {
            self.gains.push(Gain { at: now, shares, work });
        }
    }

    /// The balance changed by `d`: contract pay the log told of first, then everything else.
    fn balance_change(&mut self, mut d: i64, now: Instant) {
        self.owed.retain(|(at, _)| now.saturating_duration_since(*at) <= SAME_PAYMENT);
        for (_, n) in &mut self.owed {
            let part = (*n).min(d.max(0));
            *n -= part;
            d -= part;
        }
        self.owed.retain(|(_, n)| *n > 0);
        if d != 0 {
            self.credit(d, now);
        }
    }

    /// A contract was paid. With a balance, the same money is in there: taken back from the activity
    /// it was booked to, or waited for.
    fn contract_paid(&mut self, title: &str, n: i64, in_balance: bool, now: Instant) {
        match self.contracts.iter_mut().find(|c| c.0 == title) {
            Some(c) => (c.1, c.2) = (c.1 + 1, c.2 + n),
            None => self.contracts.push((title.to_string(), 1, n)),
        }
        self.log(format!("Contract paid: {title}, {} aUEC", thousands(n)));
        if !in_balance {
            return;
        }
        let mut left = n;
        for g in self.gains.iter_mut().filter(|g| now.saturating_duration_since(g.at) <= SAME_PAYMENT) {
            for k in 0..7 {
                let part = g.shares[k].min(left);
                g.shares[k] -= part;
                self.activity_earned[k] -= part;
                left -= part;
            }
            if g.shares.iter().all(|s| *s == 0) {
                let work = std::mem::take(&mut g.work);
                for k in 0..7 {
                    self.work_since[k] += work[k];
                }
            }
        }
        if left > 0 {
            self.owed.push((now, left));
        }
    }

    /// Log it and pass it on as a notice (toast + voice line in the window).
    fn notice(&mut self, voice: &'static str, s: String) {
        self.log(s.clone());
        self.notices.push((voice, s));
    }

    /// Average server FPS this session (when the game sends it).
    pub fn server_fps(&self) -> Option<f64> {
        (self.server_fps.1 > 0).then(|| self.server_fps.0 / self.server_fps.1 as f64)
    }

    /// The jump in progress: (seconds so far, metres covered so far).
    pub fn jump_now(&self) -> Option<(f64, f64)> {
        self.jump.as_ref().map(|o| (o.at.elapsed().as_secs_f64(), o.covered))
    }

    pub fn trail(&self) -> &[String] {
        &self.trail
    }

    fn log(&mut self, s: String) {
        self.timeline.push((crate::now_secs(), s));
    }

    /// Session length: up to now while it runs, fixed at its end once it's over.
    pub fn elapsed(&self) -> f64 {
        match (self.started, self.ended) {
            (Some(s), Some(e)) => e.saturating_duration_since(s).as_secs_f64(),
            (Some(s), None) => s.elapsed().as_secs_f64(),
            _ => 0.0,
        }
    }

    pub fn earned(&self) -> i64 {
        self.earnings().unwrap_or(0)
    }

    /// What you've earned, or None when there's no telling: no balance from the game, and no payment
    /// in its log.
    pub fn earnings(&self) -> Option<i64> {
        match (self.wallet_start, self.wallet) {
            (Some(a), Some(b)) => Some(b - a),
            _ if self.paid.is_empty() => None,
            _ => Some(self.paid_so_far()),
        }
    }

    /// The earnings are added up from the payments in the game's log: no sales, no spending.
    pub fn payments_only(&self) -> bool {
        self.wallet.is_none() && !self.paid.is_empty()
    }

    fn paid_so_far(&self) -> i64 {
        self.paid.iter().map(|p| p.2).sum()
    }

    /// The payments in the game's log (`snap`: what the monitor knows). Call after `update`.
    pub fn awards(&mut self, snap: &Value) {
        let Some(now) = self.last_data.filter(|_| self.active) else { return };
        for a in snap["awards"].as_array().into_iter().flatten() {
            let (Some(t), Some(id), Some(n)) = (a[0].as_u64(), a[1].as_u64(), a[2].as_i64()) else { continue };
            let p = (t, id as u32, n);
            if t <= self.started_unix || self.paid.contains(&p) {
                continue;
            }
            self.paid.push(p);
            let title = a[3].as_str().unwrap_or("");
            // in the first balance already? the log is only read every few seconds
            let early = t <= self.balance_since + 1;
            if self.wallet.is_some() && early {
                self.wallet_start = self.wallet_start.map(|w| w - n);
            }
            let counted = self.wallet.is_some() && !early; // the balance shows the same payment
            if !title.is_empty() {
                self.contract_paid(title, n, counted, now);
            } else if !counted {
                self.credit(n, now);
                if self.wallet.is_none() {
                    self.log(format!("+{} aUEC (from the game's log)", thousands(n)));
                }
            }
        }
    }

    /// aUEC per hour of play (time in menus left out), once there's at least 3 minutes of it.
    pub fn per_hour(&self) -> Option<f64> {
        let h = (self.elapsed() - self.menu_secs).max(0.0) / 3600.0;
        self.earnings().filter(|_| h >= 0.05).map(|e| e as f64 / h)
    }

    pub fn update(&mut self, live: &Value, ins: &Insights) {
        self.update_at(live, ins, Instant::now());
    }

    pub fn update_at(&mut self, live: &Value, ins: &Insights, now: Instant) {
        let actor = sec(live, "actor");
        let vs = sec(live, "vehicle").map(|v| &v["state"]);
        let dt = self.last_tick.map(|t| now.duration_since(t).as_secs_f64().min(1.0)).unwrap_or(0.0);
        self.last_tick = Some(now);
        let menu = crate::smart::not_playing(live);
        if self.active && menu {
            self.menu_secs += dt;
        }

        // the telemetry stream, connected before, went away. Its port closed too: the game closed,
        // so end the session after TELEMETRY_GONE. Port still open: the stream only dropped, and
        // reconnecting takes 2 s or more, so wait as long as for any other gap
        match live.pointer("/connected").and_then(Value::as_bool) {
            Some(true) => {
                self.stream_seen = true;
                self.telemetry_lost = None;
            }
            Some(false) if self.stream_seen => {
                let since = *self.telemetry_lost.get_or_insert(now);
                let port_up = live.pointer("/port_up").and_then(Value::as_bool).unwrap_or(false);
                let wait = if port_up { SESSION_GAP } else { TELEMETRY_GONE };
                if self.active && now.duration_since(since) >= wait {
                    self.finish();
                    self.stream_seen = false;
                }
                return;
            }
            _ => {}
        }

        if actor.is_none() && vs.is_none() {
            if self.active && self.last_data.map(|t| now.duration_since(t) >= SESSION_GAP).unwrap_or(false) {
                self.finish();
            }
            return;
        }
        self.last_data = Some(now);
        if !self.active {
            *self = Session { save: self.save, summary: self.summary.take(), stream_seen: self.stream_seen, ..Default::default() };
            self.active = true;
            self.started = Some(now);
            self.started_unix = crate::now_secs();
            self.last_tick = Some(now);
            self.last_data = Some(now);
            self.log("Session started".into());
        }
        let here = place(actor);

        // ---- what you're doing: time per activity, and a graph sample every SAMPLE_EVERY s
        self.activity = activity(live, ins);
        if !menu {
            self.activity_secs[self.activity] += dt;
        }
        if !menu && WORK.contains(&self.activity) {
            self.work_since[self.activity] += dt;
        }
        let fighting = self.activity == 3;
        if fighting && !self.fighting {
            self.log(format!("In combat: {}", if ins.combat && !ins.combat_sign.is_empty() { ins.combat_sign } else { "combat mode" }));
        }
        self.fighting = fighting;
        let t = self.started.map(|st| now.duration_since(st).as_secs_f64()).unwrap_or(0.0);
        if self.samples.last().map(|p| t - p.t >= SAMPLE_EVERY).unwrap_or(true) {
            let fuel = |p: &str| vs.and_then(|v| v.pointer(&format!("/flight/instruments/{p}"))).and_then(Value::as_f64);
            self.samples.push(Sample { t, wallet: self.wallet, h2: fuel("hydrogen_fuel"), qt: fuel("quantum_fuel"), activity: self.activity });
        }

        // ---- events from the game (death, downed, respawn)
        let total = live.pointer("/events_total").and_then(Value::as_u64).unwrap_or(0);
        let seen = *self.events_seen.get_or_insert(total);
        if total > seen {
            let evs = live.pointer("/events").and_then(Value::as_array).cloned().unwrap_or_default();
            let new = (total - seen) as usize;
            for e in evs.iter().rev().take(new).rev() {
                match text(e, "/text") {
                    "actor dead" => {
                        self.deaths += 1;
                        self.log("Died".into());
                    }
                    "actor downed" => {
                        self.downed += 1;
                        self.log("Downed".into());
                    }
                    "actor respawn" => self.log("Respawned".into()),
                    _ => {}
                }
            }
            self.events_seen = Some(total);
        }

        // ---- wallet
        if let Some(bal) = actor.and_then(|a| a.pointer("/state/uec_balance")).and_then(Value::as_i64).filter(|b| *b != 0) {
            if self.wallet_start.is_none() {
                // payments before the first balance came were earned too (it stays 0, or away, at first)
                self.wallet_start = Some(bal - self.paid_so_far());
                self.balance_since = crate::now_secs();
            } else if let Some(prev) = self.wallet.filter(|p| *p != bal) {
                let d = bal - prev;
                self.balance_change(d, now);
                self.log(format!("{}{} aUEC (balance {})", if d > 0 { "+" } else { "" }, thousands(d), thousands(bal)));
            }
            self.wallet = Some(bal);
        }

        // ---- crime stat
        if let Some(a) = actor.filter(|a| crate::smart::present(a, "/state/location") || crate::smart::present(a, "/state/crime_stat")) {
            let cs = a.pointer("/state/crime_stat").and_then(Value::as_i64).unwrap_or(0);
            if let Some(prev) = self.crime.filter(|p| *p != cs) {
                if cs > prev {
                    self.notice("crime_stat_increased", format!("Crime stat {prev} to {cs}"));
                    self.law = Some(("crime_up", Instant::now()));
                } else if cs == 0 {
                    self.notice("crime_stat_cleared", format!("Crime stat cleared (was {prev})"));
                    self.law = Some(("crime_clear", Instant::now()));
                } else {
                    self.log(format!("Crime stat {prev} to {cs}"));
                    self.law = Some(("crime_down", Instant::now()));
                }
            }
            self.crime = Some(cs);
        }

        // ---- location intelligence (5.0): armistice, jurisdiction, trail of places
        if let Some(a) = actor.filter(|a| crate::smart::present(a, "/state/location")) {
            let arm = a.pointer("/state/location/armistice_zone").and_then(Value::as_bool).unwrap_or(false);
            match self.armistice {
                Some(prev) if prev != arm => {
                    if arm {
                        self.notice("entering_armistice", "Entering armistice zone".into());
                        self.law = Some(("armistice_in", Instant::now()));
                    } else {
                        self.notice("leaving_armistice", "Leaving armistice zone".into());
                        self.law = Some(("armistice_out", Instant::now()));
                    }
                }
                _ => {}
            }
            self.armistice = Some(arm);
            let jur = text(a, "/state/location/jurisdiction/display_name").to_string();
            if !jur.is_empty() {
                if let Some(prev) = self.jurisdiction.as_ref().filter(|p| **p != jur) {
                    let _ = prev;
                    self.notice("jurisdiction_change", format!("Now in {jur} jurisdiction"));
                }
                self.jurisdiction = Some(jur);
            }
            // a place joins the trail once you've been there 15 s (passing through doesn't count)
            if !here.is_empty() && self.trail.last() != Some(&here) {
                match &self.trail_pending {
                    Some((p, since)) if *p == here => {
                        if now.duration_since(*since) >= Duration::from_secs(15) {
                            self.trail.push(here.clone());
                            self.log(format!("Location: {here}"));
                            self.trail_pending = None;
                        }
                    }
                    _ => self.trail_pending = Some((here.clone(), now)),
                }
            }
        }

        // ---- server (GameFrame): shard and average server fps, sampled once a second
        if let Some(d) = crate::smart::perf_block(live) {
            let shard = text(d, "/shard_name").to_string();
            if !shard.is_empty() && self.shard.as_deref() != Some(shard.as_str()) {
                self.log(format!("Shard: {shard}"));
                self.shard = Some(shard);
            }
            if self.server_sample_at.map(|t| now.duration_since(t) >= Duration::from_secs(1)).unwrap_or(true) {
                self.server_sample_at = Some(now);
                if let Some(f) = num(d, "/server/fps").filter(|f| *f > 0.0) {
                    self.server_fps.0 += f;
                    self.server_fps.1 += 1;
                }
            }
        }

        // ---- contract
        if let Some(a) = actor {
            let c = "/state/tracked_contract/details";
            let now_c = a.pointer(c).filter(|d| !d.is_null()).map(|d| (crate::contracts::shown_title(text(d, "/title")), num(d, "/objectives_completed").unwrap_or(0.0) as i64, num(d, "/objectives_total").unwrap_or(0.0) as i64));
            match (&self.contract, &now_c) {
                (None, Some((t, _, _))) => self.log(format!("Contract: {}", if t.is_empty() { "untitled" } else { t })),
                (Some((pt, _, _)), None) => self.log(format!("Contract ended: {}", if pt.is_empty() { "untitled" } else { pt })),
                (Some((pt, pd, _)), Some((t, d, total))) => {
                    if pt != t {
                        self.log(format!("Contract: {}", if t.is_empty() { "untitled" } else { t }));
                        self.contract_warned = (false, false);
                    } else if d > pd {
                        self.notice("contract_objective", format!("Objective done ({d}/{total})"));
                    }
                }
                _ => {}
            }
            if now_c.is_none() {
                self.contract_warned = (false, false);
            }
            // time warnings: 10 and 2 minutes before the contract ends
            if let Some(end) = a.pointer(&format!("{c}/ends_at_unix_ms")).and_then(Value::as_i64) {
                let left = end / 1000 - crate::now_secs() as i64;
                if left > 0 && left <= 600 && !self.contract_warned.0 {
                    self.contract_warned.0 = true;
                    if left > 120 {
                        self.notice("contract_10min", "Contract: 10 minutes left".into());
                    }
                }
                if left > 0 && left <= 120 && !self.contract_warned.1 {
                    self.contract_warned.1 = true;
                    self.notice("contract_2min", "Contract: 2 minutes left".into());
                }
            }
            self.contract = now_c;
        }

        // ---- ship, distance, hits
        let h2 = vs.and_then(|v| num(v, "/flight/instruments/hydrogen_fuel"));
        let qt = vs.and_then(|v| num(v, "/flight/instruments/quantum_fuel"));
        if let Some(v) = vs {
            let class = text(v, "/class_name");
            if !class.is_empty() {
                self.vehicle_class = class.to_string();
            }
            let name = text(v, "/name");
            if !name.is_empty() && name != self.vehicle {
                self.log(format!("Boarded {name}"));
                self.vehicle = name.to_string();
            }
            self.distance_m += num(v, "/flight/instruments/speed").unwrap_or(0.0).abs() * dt;
            let hit = matches!(v.pointer("/annunciators/hit").and_then(Value::as_i64), Some(3..=6));
            if hit && !self.hit_lit && self.last_hit.map(|t| now.duration_since(t) >= HIT_GAP).unwrap_or(true) {
                self.hits += 1;
                self.last_hit = Some(now);
                self.log("Hit taken".into());
            }
            self.hit_lit = hit;

            // flights: takeoff to landing
            // the landed flag, or settled on a station pad (smart.rs works that out)
            let landed = ins.landed || v.pointer("/flight/state/is_landed").and_then(Value::as_bool).unwrap_or(false);
            match (self.landed, landed) {
                (Some(true), false) => {
                    self.flight = Some(Open::new(now, h2, qt, self.distance_m, here.clone()));
                    self.log(if here.is_empty() { "Took off".into() } else { format!("Took off from {here}") });
                }
                (Some(false), true) => {
                    // landed after a jump: how long the approach took
                    if let Some(at) = self.arrived.take() {
                        crate::landing::record(now.duration_since(at).as_secs_f64(), self.save);
                    }
                    if let Some(o) = self.flight.take() {
                        let f = Flight {
                            secs: now.duration_since(o.at).as_secs_f64(),
                            h2_used: match (o.h2, h2) { (Some(a), Some(b)) => (a - b).max(0.0), _ => 0.0 },
                            distance_m: self.distance_m - o.dist,
                            from: o.place,
                            to: here.clone(),
                        };
                        self.log(format!(
                            "Landed{} after {}: {} flown, H2 {:.0}%",
                            if here.is_empty() { String::new() } else { format!(" at {here}") },
                            dur(f.secs),
                            dist(f.distance_m),
                            f.h2_used * 100.0
                        ));
                        self.flights.push(f);
                    } else {
                        self.log(if here.is_empty() { "Landed".into() } else { format!("Landed at {here}") });
                    }
                }
                _ => {}
            }
            self.landed = Some(landed);
        } else {
            self.landed = None;
            self.hit_lit = false;
        }

        // ---- quantum jumps
        // an arrival not followed by a landing within 20 min wasn't an approach
        if self.arrived.is_some_and(|at| now.duration_since(at).as_secs_f64() > crate::landing::MAX_SECS) {
            self.arrived = None;
        }
        if ins.quantum && !self.quantum {
            self.jump = Some(Open::new(now, h2, qt, self.distance_m, String::new()));
        }
        if let (true, Some(o), Some(v)) = (ins.quantum, &mut self.jump, vs) {
            let state = v.pointer("/quantum_travel/state").and_then(Value::as_i64);
            let going = state.is_none_or(|s| s == 4) || num(v, "/flight/instruments/speed").is_some_and(|s| s.abs() > crate::smart::QUANTUM_SPEED);
            if going && !o.went {
                // the jump starts here, not when it began to align
                (o.went, o.at, o.h2, o.qt, o.dist) = (true, now, h2, qt, self.distance_m);
            }
            let dest = text(v, "/quantum_travel/destination/display_name");
            if !dest.is_empty() {
                o.place = dest.to_string();
            }
            // what the game says is left goes down as you travel. It can come late, start again for
            // the next leg, or miss out: only the way it goes down counts.
            if let Some(left) = num(v, "/quantum_travel/remaining_distance_m").filter(|l| l.is_finite() && *l > 0.0) {
                if let Some((was, at)) = o.left.filter(|_| o.went) {
                    let step = was - left;
                    if step > 0.0 && step <= JUMP_TOP * (now.duration_since(at).as_secs_f64() + 0.1) {
                        o.covered += step;
                    }
                }
                o.left = Some((left, now));
            }
            o.qt = o.qt.or(qt);
        } else if !ins.quantum && self.quantum {
            // (only aligned, then called off: no jump)
            if let Some(o) = self.jump.take().filter(|o| o.went) {
                let mut travelled = (self.distance_m - o.dist).max(o.covered);
                let used = match (o.qt, qt.or(self.last_qt)) { (Some(a), Some(b)) => (a - b).max(0.0), _ => 0.0 };
                // the fuel says it was much further: the game left the distance out
                let by_fuel = crate::fuel::rate(&self.vehicle_class).filter(|_| used > 0.0005).map_or(0.0, |r| used / r.per_gm * 1.0e9);
                let estimated = by_fuel > travelled * 2.0;
                if estimated {
                    travelled = by_fuel;
                }
                let j = Jump {
                    secs: now.duration_since(o.at).as_secs_f64(),
                    h2_used: match (o.h2, h2) { (Some(a), Some(b)) => (a - b).max(0.0), _ => 0.0 },
                    qt_used: used,
                    distance_m: travelled,
                    estimated,
                    to: o.place,
                };
                self.log(format!(
                    "Quantum jump{}: {}, {}{}{}",
                    if j.to.is_empty() { String::new() } else { format!(" to {}", j.to) },
                    dur(j.secs),
                    if j.estimated { "~" } else { "" },
                    dist(j.distance_m),
                    if j.qt_used > 0.0 { format!(", QT {:.0}%", j.qt_used * 100.0) } else { String::new() }
                ));
                if !j.estimated {
                    crate::fuel::record(&self.vehicle_class, crate::fuel::Burn { distance_m: j.distance_m, qt_used: j.qt_used }, self.save);
                }
                self.arrived = Some(now);
                self.jumps.push(j);
            }
        }
        self.quantum = ins.quantum;
        self.last_qt = qt.or(self.last_qt);
    }

    /// Minutes of flying left in the H2 tank at the rate it fell over the last 10 minutes of samples
    /// (from the last refuel, if that was later). None while it isn't falling or there's too little to go on.
    pub fn h2_minutes_left(&self) -> Option<f64> {
        let now = self.samples.last()?.t;
        let recent: Vec<(f64, f64)> = self.samples.iter().filter(|p| now - p.t <= 600.0).filter_map(|p| p.h2.map(|h| (p.t, h))).collect();
        // start after the last refuel (a rise)
        let from = recent.windows(2).rposition(|w| w[1].1 > w[0].1 + 0.01).map(|i| i + 1).unwrap_or(0);
        let r = &recent[from..];
        let (&(t0, h0), &(t1, h1)) = (r.first()?, r.last()?);
        let (dt, drop) = (t1 - t0, h0 - h1);
        if dt < 60.0 || drop < 0.003 || h1 <= 0.0 {
            return None;
        }
        Some(h1 / (drop / dt) / 60.0)
    }

    /// All the quantum jumps together: (seconds, metres, quantum fuel as a fraction of a tank).
    pub fn jump_totals(&self) -> (f64, f64, f64) {
        self.jumps.iter().fold((0.0, 0.0, 0.0), |(t, m, q), j| (t + j.secs, m + j.distance_m, q + j.qt_used))
    }

    /// The summary text (also what's saved).
    pub fn report(&self) -> String {
        let mut r = String::new();
        let end = self.ended_unix.unwrap_or_else(crate::now_secs);
        let (y, mo, d, _, _) = local(self.started_unix);
        r.push_str(&format!("Session {y}-{mo:02}-{d:02} {}–{} ({})\n", clock(self.started_unix), clock(end), dur(self.elapsed())));
        match self.earnings() {
            Some(earned) => r.push_str(&format!(
                "Earnings: {}{} aUEC{}{}\n",
                if earned > 0 { "+" } else { "" },
                thousands(earned),
                self.per_hour().map(|h| format!(" ({} aUEC/h)", thousands(h as i64))).unwrap_or_default(),
                match self.wallet {
                    Some(w) => format!(", balance {}", thousands(w)),
                    None => ", mission payments only: the game didn't send your balance".into(),
                }
            )),
            None => r.push_str("Earnings: unknown, the game didn't send your balance\n"),
        }
        let (jump_time, jump_m, jump_qt) = self.jump_totals();
        let flight_h2: f64 = self.flights.iter().map(|f| f.h2_used).sum();
        r.push_str(&format!(
            "Travel: {} flown, {} flights (H2 {:.0}% of a tank), {} quantum jumps ({}, {}, QT {:.0}% of a tank)\n",
            dist(self.distance_m),
            self.flights.len(),
            flight_h2 * 100.0 + 0.0, // "+ 0.0" turns -0 into 0
            self.jumps.len(),
            dur(jump_time),
            dist(jump_m),
            jump_qt * 100.0 + 0.0
        ));
        r.push_str(&format!("Combat: {} hits taken, {} downed, {} deaths\n", self.hits, self.downed, self.deaths));
        let acts: Vec<String> = (0..ACTIVITIES.len())
            .filter(|&k| self.activity_secs[k] >= 30.0)
            .map(|k| {
                let e = self.activity_earned[k];
                format!("{} {}{}", ACTIVITIES[k], dur(self.activity_secs[k]), if e != 0 { format!(" ({}{} aUEC)", if e > 0 { "+" } else { "" }, thousands(e)) } else { String::new() })
            })
            .collect();
        let mut acts = acts;
        if self.menu_secs >= 30.0 {
            acts.push(format!("In menus {} (not counted per hour)", dur(self.menu_secs)));
        }
        if !acts.is_empty() {
            r.push_str(&format!("Time: {}\n", acts.join(", ")));
        }
        for (title, n, sum) in &self.contracts {
            r.push_str(&format!("Contract: {title}{} (+{} aUEC)\n", if *n > 1 { format!(" x{n}") } else { String::new() }, thousands(*sum)));
        }
        if !self.trail.is_empty() {
            r.push_str(&format!("Route: {}\n", self.trail.join(" › ")));
        }
        if let Some(f) = self.server_fps() {
            r.push_str(&format!("Server: {} · average {:.0} fps\n", self.shard.as_deref().unwrap_or("unknown shard"), f));
        }
        r.push_str("\nTimeline\n");
        for (t, s) in &self.timeline {
            r.push_str(&format!("{}  {s}\n", clock(*t)));
        }
        r
    }

    fn json(&self) -> Value {
        json!({
            "started": self.started_unix,
            "ended": self.ended_unix.unwrap_or_else(crate::now_secs),
            "seconds": self.elapsed(),
            "menu_seconds": self.menu_secs,
            "wallet_start": self.wallet_start, "wallet_end": self.wallet, "earned": self.earnings(), "payments_only": self.payments_only(), "per_hour": self.per_hour(),
            "distance_m": self.distance_m, "hits": self.hits, "downed": self.downed, "deaths": self.deaths,
            "flights": self.flights.iter().map(|f| json!({ "seconds": f.secs, "h2_used": f.h2_used, "distance_m": f.distance_m, "from": f.from, "to": f.to })).collect::<Vec<_>>(),
            "jumps": self.jumps.iter().map(|j| json!({ "seconds": j.secs, "h2_used": j.h2_used, "qt_used": j.qt_used, "distance_m": j.distance_m, "to": j.to })).collect::<Vec<_>>(),
            "timeline": self.timeline.iter().map(|(t, s)| json!({ "time": t, "text": s })).collect::<Vec<_>>(),
            "activities": (0..ACTIVITIES.len()).map(|k| json!({ "name": ACTIVITIES[k], "seconds": self.activity_secs[k], "earned": self.activity_earned[k] })).collect::<Vec<_>>(),
            "contracts": self.contracts.iter().map(|(t, n, sum)| json!({ "title": t, "count": n, "earned": sum })).collect::<Vec<_>>(),
            "samples": self.samples.iter().map(|p| json!({ "t": p.t, "wallet": p.wallet, "h2": p.h2, "qt": p.qt, "activity": ACTIVITIES[p.activity] })).collect::<Vec<_>>(),
        })
    }

    /// End the session: build the summary and (window only) save it.
    pub fn finish(&mut self) {
        if !self.active {
            return;
        }
        // the end is the last moment the game sent data, not when the gap was noticed
        let end = self.last_data.unwrap_or_else(Instant::now);
        self.ended = Some(end);
        self.ended_unix = Some(crate::now_secs().saturating_sub(Instant::now().saturating_duration_since(end).as_secs()));
        self.timeline.push((self.ended_unix.unwrap_or_else(crate::now_secs), "Session ended".into()));
        let text = self.report();
        if self.save && self.elapsed() >= 60.0 {
            if let Some(dir) = sessions_dir() {
                let (y, mo, d, h, mi) = local(self.started_unix);
                let base = dir.join(format!("{y}-{mo:02}-{d:02}_{h:02}{mi:02}"));
                let _ = crate::dirs::save(&base.with_extension("txt"), &text);
                let _ = crate::dirs::save(&base.with_extension("json"), serde_json::to_string_pretty(&self.json()).unwrap_or_default());
            }
        }
        self.summary = Some(text);
        self.active = false;
    }
}

/// A made-up two-hour session that has just ended (SC_NETMON_DEMO=summary): on foot, a flight,
/// a jump, mining and selling, a fight, refuelling; for screenshots of the summary window.
pub fn demo_finished() -> Session {
    let mut s = Session::new(false);
    let mut ins = Insights::default();
    let total = 2.0 * 3600.0;
    let t0 = Instant::now().checked_sub(Duration::from_secs_f64(total)).unwrap_or_else(Instant::now);
    let mut wallet = 412_500i64;
    let (mut h2, mut qt) = (1.0f64, 1.0f64);
    let mut t = 0.0;
    while t <= total {
        let m = t / 60.0;
        // (activity, seated, operator mode, landed, quantum, combat)
        let (seated, mode, landed, quantum, combat) = match m as u32 {
            0..=6 => (false, 1, true, false, false),          // on foot at the station
            7..=16 => (true, 2, false, false, false),         // flying out
            17..=19 => (true, 8, false, true, false),         // quantum
            20..=64 => (true, 7, false, false, false),        // mining
            65..=72 => (true, 3, false, false, true),         // a fight
            73..=75 => (true, 8, false, true, false),         // quantum back
            76..=84 => (true, 2, true, false, false),         // landed, selling, refuelling
            85..=104 => (true, 11, false, false, false),      // salvage
            _ => (false, 1, true, false, false),              // on foot again
        };
        if !seated { /* fuel unchanged on foot */ } else if quantum { qt -= 0.0011; } else if !landed { h2 -= 0.0006; }
        let at = |min: f64| (t - min * 60.0).abs() < 0.5;
        let bounty = at(66.0);
        if bounty { wallet += 18_000; }
        if at(80.0) { wallet += 186_750; } // sold the ore
        if at(82.0) { h2 = 1.0; qt = 1.0; wallet -= 6_200; } // refuelled
        if at(108.0) { wallet += 41_500; } // salvage sold
        ins.quantum = quantum;
        ins.combat = combat;
        ins.landed = landed;
        let actor = json!({ "state": { "uec_balance": wallet, "locomotion": if seated { 3 } else { 1 }, "operator_mode": mode } });
        let mut f = json!({ "connected": true, "sections": { "actor": { "stale": false, "data": actor } } });
        if seated {
            f["sections"]["vehicle"] = json!({ "stale": false, "data": { "state": { "name": "MISC Prospector",
                "flight": { "state": { "is_landed": landed }, "instruments": { "speed": if landed { 0.0 } else { 120.0 }, "hydrogen_fuel": h2, "quantum_fuel": qt } } } } });
        }
        s.update_at(&f, &ins, t0 + Duration::from_secs_f64(t));
        if bounty {
            s.awards(&json!({ "awards": [[s.balance_since + 3960, 1, 18_000, "Verified Bounty: Nic Hale"]] }));
        }
        t += 1.0;
    }
    s.finish();
    s
}

pub fn sessions_dir() -> Option<PathBuf> {
    Some(crate::dirs::data().join("sessions"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Time in the main menu, on loading screens or with a menu open isn't play: it's kept apart
    /// and left out of aUEC per hour.
    #[test]
    fn menu_time_is_not_play() {
        let ins = Insights::default();
        let t0 = Instant::now();
        let mut s = Session::new(false);
        let live = |bal: i64, game: Option<Value>| {
            let mut f = frame(json!({ "state": { "uec_balance": bal, "locomotion": 1 } }), None, &[], 0);
            if let Some(g) = game {
                f["sections"]["game"] = json!({ "stale": false, "data": g });
            }
            f
        };
        let playing = json!({ "state": 3, "menu_open": false });
        let menu = json!({ "state": 3, "menu_open": true });
        // 10 minutes of play, then 10 with the menu open, earning 100,000 in the play
        for k in 0..=600 {
            s.update_at(&live(if k < 600 { 50_000 } else { 150_000 }, Some(playing.clone())), &ins, t0 + Duration::from_secs(k));
        }
        for k in 601..=1200 {
            s.update_at(&live(150_000, Some(menu.clone())), &ins, t0 + Duration::from_secs(k));
        }
        s.finish();
        assert!((s.menu_secs - 600.0).abs() < 2.0, "{}", s.menu_secs);
        assert!(s.activity_secs.iter().sum::<f64>() < 602.0);
        // 100,000 in 10 minutes of play is 600,000 an hour, not 300,000 over the 20 minutes
        let h = s.per_hour().unwrap();
        assert!((h - 600_000.0).abs() < 5_000.0, "{h}");
        assert!(s.report().contains("In menus 10m"), "{}", s.report());
        // 4.10 sends no game block: everything counts, as before
        let mut s = Session::new(false);
        for k in 0..=600 {
            s.update_at(&live(50_000, None), &ins, t0 + Duration::from_secs(k));
        }
        assert_eq!(s.menu_secs, 0.0);
    }

    fn frame(actor: Value, vehicle: Option<Value>, events: &[&str], total: u64) -> Value {
        let mut s = json!({ "actor": { "stale": false, "data": actor } });
        if let Some(v) = vehicle {
            s["vehicle"] = json!({ "stale": false, "data": { "state": v } });
        }
        let evs: Vec<Value> = events.iter().map(|e| json!({ "time": "", "text": e })).collect();
        json!({ "sections": s, "events": evs, "events_total": total })
    }

    /// The game may not send a balance, or only later: then its log says what was paid.
    #[test]
    fn earnings_without_a_balance() {
        let ins = Insights::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let live = |bal: i64| frame(json!({ "state": { "uec_balance": bal, "locomotion": 1 } }), None, &[], 0);
        let mut s = Session::new(false);
        s.update_at(&live(0), &ins, at(0));
        assert_eq!(s.earnings(), None);
        assert!(s.report().contains("Earnings: unknown"));
        let now = s.started_unix;
        // one from before the session, one since; the list is sent again every time
        let log = json!({ "awards": [[now - 500, 3, 9_000], [now + 5, 17, 345_500]] });
        for k in 1..4 {
            s.update_at(&live(0), &ins, at(k));
            s.awards(&log);
        }
        assert_eq!((s.earnings(), s.payments_only()), (Some(345_500), true));
        assert!(s.report().contains("+345,500 aUEC") && s.report().contains("payments only"), "{}", s.report());
        // a new player's first payment: the balance comes up from 0 with it, and nothing counts twice
        s.update_at(&live(345_500), &ins, at(5));
        s.awards(&log);
        assert_eq!((s.earnings(), s.payments_only()), (Some(345_500), false));
        // from here the balance counts, sales and spending too; the log's payments don't add to it
        s.update_at(&live(445_500), &ins, at(6));
        s.awards(&json!({ "awards": [[now + 5, 17, 345_500], [now + 9, 18, 100_000]] }));
        assert_eq!(s.earnings(), Some(445_500));
        // the same, but the balance is seen before the log is read
        let mut s = Session::new(false);
        s.update_at(&live(0), &ins, at(0));
        s.started_unix -= 60;
        s.update_at(&live(500), &ins, at(1));
        assert_eq!(s.earnings(), Some(0));
        s.awards(&json!({ "awards": [[s.started_unix + 59, 1, 500]] }));
        assert_eq!(s.earnings(), Some(500));
        // the ordinary case: a balance from the start
        let mut s = Session::new(false);
        s.update_at(&live(1_000), &ins, at(0));
        assert_eq!(s.earnings(), Some(0));
        s.update_at(&live(1_500), &ins, at(1));
        s.awards(&json!({ "awards": [[s.started_unix + 30, 1, 500]] }));
        assert_eq!(s.earnings(), Some(500));
    }

    /// The game's distance left can be missing at the start, begin again for the next leg, or not be
    /// sent at all: on 24 Dec 2026 five of six jumps in the MOLE were counted as 0 m.
    #[test]
    fn a_jump_is_as_far_as_the_distance_left_goes_down() {
        let t0 = Instant::now();
        // runs (seconds, quantum state, distance left in Gm, fuel) and gives the jumps
        let run = |class: &str, steps: &[(f64, i64, Option<f64>, f64)]| {
            let mut s = Session::new(false);
            let mut ins = crate::smart::Insights::default();
            for (t, state, left, qt) in steps {
                let v = json!({ "name": "X", "class_name": class, "flight": { "state": { "is_landed": false }, "instruments": { "speed": 0.0, "hydrogen_fuel": 0.9, "quantum_fuel": qt } },
                    "quantum_travel": { "state": state, "destination": left.map(|_| json!({ "display_name": "MIC-L5" })), "remaining_distance_m": left.map(|g| g * 1.0e9) } });
                ins.quantum = matches!(state, 3 | 4);
                s.update_at(&frame(json!({}), Some(v), &[], 0), &ins, t0 + Duration::from_secs_f64(*t));
            }
            s.jumps
        };
        // nothing said while it starts; then 75 Gm in two legs, the second starting again
        let mut steps = vec![(0.0, 3, None, 0.80), (4.0, 4, None, 0.80), (5.0, 4, Some(0.0), 0.80)];
        steps.extend((0..=100).map(|k| (6.0 + k as f64, 4, Some(30.0 - 0.3 * k as f64).filter(|g| *g > 0.0), 0.80 - 0.0009 * k as f64)));
        steps.extend((0..=150).map(|k| (107.0 + k as f64, 4, Some(45.001 - 0.3 * k as f64), 0.71 - 0.0009 * k as f64)));
        steps.push((258.0, 2, None, 0.575));
        let j = run("ARGO_MOLE", &steps);
        assert_eq!(j.len(), 1);
        assert!((j[0].distance_m / 1.0e9 - 74.7).abs() < 0.5 && !j[0].estimated, "{:?}", j[0]);
        assert_eq!((j[0].to.as_str(), j[0].secs.round()), ("MIC-L5", 254.0));
        // pulled out halfway: only what was flown
        let j = run("ARGO_MOLE", &[(0.0, 3, Some(6.76), 0.9), (3.0, 4, Some(6.76), 0.9), (4.0, 4, Some(6.5), 0.899), (5.0, 4, Some(6.3), 0.8985), (6.0, 5, None, 0.8985)]);
        assert!((j[0].distance_m / 1.0e9 - 0.46).abs() < 0.01, "{:?}", j[0]);
        // no distance all the way: from the fuel, and marked so (16.1 % of a MOLE's tank is about 52 Gm)
        // (the MOTH has the MOLE's drive and tank, and no jumps of its own from above)
        let j = run("ARGO_MOTH", &[(0.0, 4, None, 0.616), (100.0, 4, None, 0.55), (211.0, 2, None, 0.455)]);
        assert!(j[0].estimated && (j[0].distance_m / 1.0e9 - 51.5).abs() < 0.5, "{:?}", j[0]);
        // aligned and called off: no jump
        assert!(run("ARGO_MOLE", &[(0.0, 3, Some(40.0), 0.6), (5.0, 3, Some(40.0), 0.6), (9.0, 2, None, 0.6)]).is_empty());
    }

    #[test]
    fn h2_minutes_from_the_samples() {
        let mut s = Session::new(false);
        let at = |t: f64, h2: f64| Sample { t, wallet: None, h2: Some(h2), qt: None, activity: 0 };
        // 1% a minute for 5 minutes, at 50%: 50 minutes left
        s.samples = (0..=30).map(|k| at(k as f64 * 10.0, 0.55 - 0.01 * k as f64 / 6.0)).collect();
        let m = s.h2_minutes_left().unwrap();
        assert!((m - 50.0).abs() < 0.5, "{m}");
        // a refuel restarts the window
        s.samples.push(at(310.0, 1.0));
        assert!(s.h2_minutes_left().is_none(), "nothing to go on since the refuel");
        // not falling: nothing
        s.samples = (0..=30).map(|k| at(k as f64 * 10.0, 0.7)).collect();
        assert!(s.h2_minutes_left().is_none());
    }

    #[test]
    fn a_landing_after_a_jump_is_timed_from_the_arrival() {
        let mut s = Session::new(false);
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let at = |secs: f64| t0 + Duration::from_secs_f64(secs);
        let ship = |landed: bool| json!({ "name": "Anvil Arrow", "class_name": "ANVL_Arrow",
            "flight": { "state": { "is_landed": landed }, "instruments": { "speed": if landed { 0.0 } else { 100.0 } } } });
        let actor = json!({ "state": { "uec_balance": 1 } });
        s.update_at(&frame(actor.clone(), Some(ship(true)), &[], 0), &ins, at(0.0));
        s.update_at(&frame(actor.clone(), Some(ship(false)), &[], 0), &ins, at(1.0));
        ins.quantum = true;
        s.update_at(&frame(actor.clone(), Some(ship(false)), &[], 0), &ins, at(10.0));
        ins.quantum = false;
        s.update_at(&frame(actor.clone(), Some(ship(false)), &[], 0), &ins, at(70.0));
        assert!(s.arrived.is_some(), "the jump ended: timing the approach");
        s.update_at(&frame(actor.clone(), Some(ship(true)), &[], 0), &ins, at(310.0));
        assert!(s.arrived.is_none(), "landed: the approach is over");
        // an arrival with no landing for 20 minutes is dropped
        s.update_at(&frame(actor.clone(), Some(ship(false)), &[], 0), &ins, at(320.0));
        ins.quantum = true;
        s.update_at(&frame(actor.clone(), Some(ship(false)), &[], 0), &ins, at(330.0));
        ins.quantum = false;
        s.update_at(&frame(actor.clone(), Some(ship(false)), &[], 0), &ins, at(340.0));
        s.update_at(&frame(actor, Some(ship(false)), &[], 0), &ins, at(340.0 + 21.0 * 60.0));
        assert!(s.arrived.is_none());
    }

    #[test]
    fn distances_stop_at_gm() {
        assert_eq!(dist(2.31e12), "2,310 Gm");
        assert_eq!(dist(38.42e9), "38.42 Gm");
        assert_eq!(dist(4200.0), "4.2 km");
    }

    #[test]
    fn earnings_flights_jumps_and_deaths() {
        let mut s = Session::new(false);
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let at = |secs: f64| t0 + Duration::from_secs_f64(secs);
        let actor = |bal: i64| json!({ "state": { "uec_balance": bal } });
        let ship = |landed: bool, speed: f64, h2: f64| json!({ "name": "Anvil Arrow", "class_name": "ANVL_Arrow",
            "flight": { "state": { "is_landed": landed }, "instruments": { "speed": speed, "hydrogen_fuel": h2, "quantum_fuel": if speed > 1.0e6 { 0.8 } else if h2 < 0.95 { 0.75 } else { 0.8 } } } });

        s.update_at(&frame(actor(10_000), Some(ship(true, 0.0, 1.0)), &[], 0), &ins, at(0.0));
        assert!(s.active);
        // take off, fly 100 m/s for 60 s, burning 10% of the tank, land
        s.update_at(&frame(actor(10_000), Some(ship(false, 100.0, 1.0)), &[], 0), &ins, at(1.0));
        for k in 2..=61 {
            s.update_at(&frame(actor(10_000), Some(ship(false, 100.0, 1.0 - 0.1 * (k - 1) as f64 / 60.0)), &[], 0), &ins, at(k as f64));
        }
        s.update_at(&frame(actor(10_000), Some(ship(true, 0.0, 0.9)), &[], 0), &ins, at(62.0));
        assert_eq!(s.flights.len(), 1);
        let f = &s.flights[0];
        assert!((f.distance_m - 6000.0).abs() < 200.0, "{f:?}");
        assert!((f.h2_used - 0.1).abs() < 0.01, "{f:?}");
        // a quantum jump (from the derived state)
        ins.quantum = true;
        s.update_at(&frame(actor(10_000), Some(ship(false, 2.0e7, 0.9)), &[], 0), &ins, at(70.0));
        ins.quantum = false;
        s.update_at(&frame(actor(10_000), Some(ship(false, 100.0, 0.9)), &[], 0), &ins, at(71.0));
        assert_eq!(s.jumps.len(), 1);
        assert!((s.jumps[0].qt_used - 0.05).abs() < 1e-9, "{:?}", s.jumps[0]);
        let (_, m, q) = s.jump_totals();
        assert!(m > 0.0 && m == s.jumps[0].distance_m && (q - 0.05).abs() < 1e-9, "{m} {q}");
        assert!(s.report().contains("QT 5% of a tank"), "{}", s.report());
        // paid, then died
        s.update_at(&frame(actor(35_000), None, &["actor dead"], 1), &ins, at(200.0));
        assert_eq!(s.earned(), 25_000);
        assert_eq!(s.deaths, 1);
        assert!(s.report().contains("+25,000 aUEC"));
        // 30 s without data ends the session with a summary
        s.update_at(&json!({ "sections": {} }), &ins, at(210.0));
        assert!(s.active);
        s.update_at(&json!({ "sections": {} }), &ins, at(231.0));
        assert!(!s.active && s.summary.is_some());
    }

    #[test]
    fn a_sale_after_mining_is_mining_money() {
        let mut s = Session::new(false);
        let mut ins = Insights::default();
        let t0 = Instant::now();
        let fr = |bal: i64, mode: i64, landed: bool| {
            let mut f = frame(json!({ "state": { "uec_balance": bal, "locomotion": 3, "operator_mode": mode } }),
                Some(json!({ "flight": { "state": { "is_landed": landed }, "instruments": { "speed": 1.0 } } })), &[], 0);
            f["connected"] = json!(true);
            f
        };
        for k in 0..=300 {
            s.update_at(&fr(1000, 7, false), &ins, t0 + Duration::from_secs(k)); // mining 5 min
        }
        for k in 0..=100 {
            s.update_at(&fr(1000, 3, false), &ins, t0 + Duration::from_secs(301 + k)); // a short fight
        }
        ins.landed = true;
        s.update_at(&fr(1000, 2, true), &ins, t0 + Duration::from_secs(402));
        s.update_at(&fr(51_000, 2, true), &ins, t0 + Duration::from_secs(403)); // sold the ore, landed
        assert_eq!(s.activity_earned[6], 0, "nothing to landed");
        assert_eq!(s.activity_earned[4], 50_000, "the fight has no part in it: {:?}", s.activity_earned);
    }

    /// 21 December 2026: landed at Port Tressler in guns mode (operator mode 3), refuelled for
    /// 7,187 aUEC: that's the landing's, not a fight's.
    #[test]
    fn refuelling_on_a_pad_in_guns_mode_isnt_combat() {
        let mut s = Session::new(false);
        let t0 = Instant::now();
        let at = |k: u64| t0 + Duration::from_secs(k);
        let fr = |bal: i64| frame(json!({ "state": { "uec_balance": bal, "locomotion": 3, "operator_mode": 3 } }), Some(json!({ "flight": { "state": { "is_landed": true }, "instruments": { "speed": 0.0 } } })), &[], 0);
        let mut ins = Insights::default();
        ins.landed = true;
        for k in 0..120 {
            s.update_at(&fr(8_340_905), &ins, at(k));
        }
        s.update_at(&fr(8_333_829), &ins, at(120));
        s.update_at(&fr(8_333_718), &ins, at(121));
        for k in 122..180 {
            s.update_at(&fr(8_333_718), &ins, at(k));
        }
        assert_eq!(s.activity_secs[3], 0.0, "no combat: {:?}", s.activity_secs);
        assert_eq!(s.activity_earned[3], 0);
        assert_eq!(s.activity_earned[6], -7_187, "the refuel is the landing's: {:?}", s.activity_earned);
        assert!(!s.timeline.iter().any(|t| t.1.starts_with("In combat")));
    }

    /// 15 December 2026: two pairs of hauls, the first pair after a few seconds that looked like
    /// combat. All of it was the hauls', whichever of balance and log came first.
    #[test]
    fn contract_pay_goes_to_the_contract() {
        let (junior, senior) = ("Junior | Medium Haul", "Senior | Medium Haul");
        for log_first in [false, true] {
            let mut s = Session::new(false);
            let t0 = Instant::now();
            let at = |k: u64| t0 + Duration::from_secs(k);
            let fr = |bal: i64, mode: i64| frame(json!({ "state": { "uec_balance": bal, "locomotion": 3, "operator_mode": mode } }), Some(json!({ "flight": { "instruments": { "speed": 1.0 } } })), &[], 0);
            let foot = |bal: i64| frame(json!({ "state": { "uec_balance": bal, "locomotion": 1 } }), None, &[], 0);
            let ins = Insights::default();
            for k in 0..100 {
                s.update_at(&fr(1_000, 7), &ins, at(k)); // some ore in the hold, not sold yet
            }
            for k in 100..117 {
                s.update_at(&fr(1_000, 3), &ins, at(k)); // guns mode: flying, not combat
            }
            s.update_at(&foot(1_000), &ins, at(120));
            let u = s.started_unix;
            let mut log = vec![json!([u + 200, 33, 55_750, junior])];
            let step = |s: &mut Session, log: &[Value], bal: i64, k: u64| {
                let before = s.wallet.unwrap();
                s.update_at(&foot(before), &ins, at(k - 3));
                if log_first {
                    s.awards(&json!({ "awards": log }));
                }
                s.update_at(&foot(bal), &ins, at(k));
                s.update_at(&foot(bal), &ins, at(k + 3));
                s.awards(&json!({ "awards": log }));
            };
            step(&mut s, &log, 56_750, 200);
            assert_eq!(s.activity_earned, [0; 7], "log first: {log_first}");
            // two at once, seen as one change of the balance
            log.extend([json!([u + 400, 90, 55_750, junior]), json!([u + 400, 91, 345_500, senior])]);
            step(&mut s, &log, 458_000, 400);
            assert_eq!(s.activity_earned, [0; 7]);
            assert_eq!(s.contracts, [(junior.to_string(), 2, 111_500), (senior.to_string(), 1, 345_500)]);
            // now the ore: still the mining's, though contracts were paid in between
            s.update_at(&foot(478_000), &ins, at(600));
            assert_eq!(s.activity_earned[4], 20_000);
            assert_eq!(s.earned(), 477_000);
            assert_eq!(s.activity_earned.iter().sum::<i64>() + s.contracts.iter().map(|c| c.2).sum::<i64>(), s.earned());
            assert!(s.report().contains("Contract: Junior | Medium Haul x2 (+111,500 aUEC)"));
            assert!(!s.timeline.iter().any(|t| t.1.starts_with("In combat")), "guns mode isn't a fight");
        }
    }

    /// SC_GAME_LOG=<Game.log> SC_SESSION=<session.json> cargo test --release -- --ignored --nocapture replay_a_session
    /// A saved session again, from its samples and the game's log.
    #[test]
    #[ignore]
    fn replay_a_session() {
        let read = |k: &str| std::fs::read(std::env::var(k).expect(k)).unwrap();
        let mut log = crate::LogState::default();
        for l in String::from_utf8_lossy(&read("SC_GAME_LOG")).lines() {
            log.line(l, &mut Vec::new());
        }
        let saved: Value = serde_json::from_slice(&read("SC_SESSION")).unwrap();
        let start = saved["started"].as_u64().unwrap();
        let mut s = Session::new(false);
        let t0 = Instant::now();
        for p in saved["samples"].as_array().unwrap() {
            let t = p["t"].as_f64().unwrap();
            let k = ACTIVITIES.iter().position(|a| *a == p["activity"].as_str().unwrap()).unwrap();
            let mut ins = Insights::default();
            (ins.landed, ins.quantum) = (k == 6, k == 2);
            let mode = match k { 3 => 3, 4 => 7, 5 => 11, _ => 1 };
            let actor = json!({ "state": { "uec_balance": p["wallet"].as_i64().unwrap_or(0), "locomotion": if k == 0 { 1 } else { 3 }, "operator_mode": mode } });
            let ship = (k != 0).then(|| json!({ "flight": { "instruments": { "speed": 1.0 } } }));
            s.update_at(&frame(actor, ship, &[], 0), &ins, t0 + Duration::from_secs_f64(t));
            (s.started_unix, s.balance_since) = (start, start + 10);
            s.awards(&json!({ "awards": log.awards.iter().filter(|a| a.0 <= start + t as u64).collect::<Vec<_>>() }));
        }
        println!("earned {}", thousands(s.earned()));
        for (k, a) in ACTIVITIES.iter().enumerate() {
            println!("{a:8} before {:>8}  now {:>8}", saved["activities"][k]["earned"], s.activity_earned[k]);
        }
        for c in &s.contracts {
            println!("{} x {}: {}", c.1, c.0, thousands(c.2));
        }
    }

    #[test]
    fn a_dropped_stream_does_not_end_the_session() {
        let mut s = Session::new(false);
        let ins = Insights::default();
        let t0 = Instant::now();
        let at = |secs: f64| t0 + Duration::from_secs_f64(secs);
        let on = |bal: i64| {
            let mut f = frame(json!({ "state": { "uec_balance": bal, "locomotion": 1 } }), None, &[], 0);
            f["connected"] = json!(true);
            f["port_up"] = json!(true);
            f
        };
        let dropped = json!({ "connected": false, "port_up": true, "sections": {} });
        s.update_at(&on(1_000), &ins, at(0.0));
        s.update_at(&on(51_000), &ins, at(30.0));
        // the stream drops for 12 s with the game still running, then comes back
        for k in 0..12 {
            s.update_at(&dropped, &ins, at(60.0 + k as f64));
        }
        s.update_at(&on(51_000), &ins, at(72.0));
        assert!(s.active && s.summary.is_none());
        assert_eq!(s.earned(), 50_000, "the earnings carry on");
        // it never comes back: over after the ordinary gap
        s.update_at(&dropped, &ins, at(80.0));
        s.update_at(&dropped, &ins, at(109.0));
        assert!(s.active);
        s.update_at(&dropped, &ins, at(110.5));
        assert!(!s.active && s.summary.is_some());
    }

    #[test]
    fn summary_2s_after_the_game_closes_with_graph_samples() {
        let mut s = Session::new(false);
        let ins = Insights::default();
        let t0 = Instant::now();
        let at = |secs: f64| t0 + Duration::from_secs_f64(secs);
        let fr = |bal: i64, h2: f64| {
            let mut f = frame(json!({ "state": { "uec_balance": bal, "locomotion": 3 } }),
                Some(json!({ "name": "Prospector", "flight": { "state": { "is_landed": false }, "instruments": { "speed": 50.0, "hydrogen_fuel": h2, "quantum_fuel": 0.8 } } })), &[], 0);
            f["connected"] = json!(true);
            f
        };
        for k in 0..=60 {
            let bal = if k >= 40 { 60_000 } else { 50_000 };
            s.update_at(&fr(bal, 1.0 - k as f64 / 200.0), &ins, at(k as f64));
        }
        assert!(s.samples.len() >= 6, "a sample every 10 s: {}", s.samples.len());
        assert_eq!(s.samples[0].activity, 1, "flying");
        assert!(s.activity_secs[1] > 55.0);
        assert_eq!(s.activity_earned[1], 10_000, "no paid work before: the payment stays with flying");
        // the game closes: telemetry disconnected; 1.5 s later still on, 2 s later the summary
        let gone = json!({ "connected": false, "sections": {} });
        s.update_at(&gone, &ins, at(61.0));
        s.update_at(&gone, &ins, at(62.5));
        assert!(s.active);
        s.update_at(&gone, &ins, at(63.1));
        assert!(!s.active && s.summary.as_deref().unwrap_or("").contains("Flying"));
        // after the end the numbers stand still
        let (len, ph) = (s.elapsed(), s.per_hour());
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(s.elapsed(), len);
        assert_eq!(s.per_hour(), ph);
    }
}

