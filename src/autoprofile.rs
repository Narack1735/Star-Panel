//! Automatic OpenDeck profile switching from the game state.
//!
//! Rules (kept in the plugin's global settings, edited on the Auto profile key) are checked
//! top to bottom; the first match names a profile.
//!
//! The deck switches only when your character state changes (seat, role, on foot / EVA, ship
//! or mode) and the new state has held for DEBOUNCE. Between changes it never switches, so a
//! profile you pick by hand (for more keys) stays until your state changes again. Moments with
//! no telemetry are not a state change; after NO_TELEMETRY without data the deck goes back to
//! the "no telemetry" profile (Default unless set otherwise).
//!
//! Switching uses OpenDeck's own extension: a second connection registered as
//! `opendeck_alternative_elgato_implementation`, then
//! `{"event":"switchProfile","device":…,"profile":…}` (the same route sc-keys uses).

use crate::names::Tool;
use std::collections::{BTreeMap, BTreeSet};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

pub const DEBOUNCE: Duration = Duration::from_millis(1000);
/// No character data for this long (game closed, telemetry off, long load) = "no telemetry".
pub const NO_TELEMETRY: Duration = Duration::from_secs(10);
/// Profile used when there's no telemetry, unless the settings say otherwise.
pub const DEFAULT_IDLE_PROFILE: &str = "Default";
const SWITCH_UUID: &str = "opendeck_alternative_elgato_implementation";

/// States a rule can test. The mode ones come from the game's telemetry (operator mode).
pub const STATES: &[(&str, &str)] = &[
    ("combat", "In combat"),
    ("powered_off", "Ship powered off"),
    ("takeoff", "Taking off"),
    ("quantum", "Quantum travel"),
    ("landing", "Landing approach"),
    ("mining_turret", "In a mining turret"),
    ("salvage_seat", "In a salvage turret or seat"),
    ("turret", "In a turret"),
    ("pilot", "Pilot seat"),
    ("gunner", "Gunner seat"),
    ("crew", "Crew seat"),
    ("landed", "Landed"),
    ("seated", "Any seat"),
    ("ground_vehicle", "Ground vehicle"),
    ("on_foot", "On foot"),
    ("eva", "EVA"),
    ("armistice", "In armistice zone"),
    ("scm", "Master mode SCM"),
    ("nav", "Master mode NAV"),
    ("missile", "Missile mode"),
    ("guns", "Guns mode"),
    ("mining", "Mining mode"),
    ("salvage", "Salvage mode"),
    ("scanning", "Scanning mode"),
    ("refuel", "Refuel mode"),
    ("flight_mode", "Flight mode"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub state: String,
    pub ship: String, // optional: part of the ship's name or class, any case
    pub career: String, // optional: ship career from the game files, e.g. "Industrial" ("" = any)
    pub role: String,   // optional: ship role, e.g. "Light Mining" ("" = any; part match)
    pub profile: String,
}

/// What the player is doing right now, as rule tags plus the ship's names.
#[derive(Default, Debug, PartialEq)]
pub struct Situation {
    pub known: bool, // false while there's no character data (game loading, telemetry gap)
    pub tags: BTreeSet<&'static str>,
    pub ship: String, // class and display name, lowercase, for the ship filter
    pub career: String, // career of the current ship as the game names it ("" = none / unknown)
    pub role: String,   // role of the current ship, e.g. "Light Mining"
}

impl Situation {
    /// Identity of the character state: two situations with the same signature are "no change".
    fn signature(&self) -> String {
        let tags: Vec<&str> = self.tags.iter().copied().collect();
        format!("{}|{}", tags.join(","), self.ship)
    }
}

fn sec<'a>(live: &'a Value, k: &str) -> Option<&'a Value> {
    let x = live.pointer(&format!("/sections/{k}"))?;
    (!x["stale"].as_bool().unwrap_or(true)).then(|| &x["data"])
}

/// The situation plus states worked out over time (combat, landing, landed, quantum), which
/// work on LIVE as well as 5.0.
pub fn situation_with(live: &Value, ins: &crate::smart::Insights) -> Situation {
    let mut s = situation(live);
    if s.known {
        // in a turret, a fight is what the turret is for: its page stays, whatever the rules' order
        let combat = ins.combat && !s.tags.contains("turret");
        for (on, tag) in [(combat, "combat"), (ins.quantum, "quantum"), (ins.landing, "landing"), (ins.landed, "landed"), (ins.takeoff, "takeoff"), (ins.powered_off, "powered_off")] {
            if on {
                s.tags.insert(tag);
            }
        }
    }
    s
}

pub fn situation(live: &Value) -> Situation {
    let mut s = Situation::default();
    let Some(actor) = sec(live, "actor") else { return s };
    s.known = true;
    let st = &actor["state"];
    let num = |p: &str| st.pointer(p).and_then(Value::as_i64).unwrap_or(0);
    match num("/locomotion") {
        1 => {
            s.tags.insert("on_foot");
        }
        2 => {
            s.tags.insert("eva");
        }
        3 => {
            s.tags.insert("seated");
        }
        _ => {}
    }
    match num("/crew_role") {
        1 => {
            s.tags.insert("pilot");
        }
        2 => {
            s.tags.insert("gunner");
        }
        3 => {
            s.tags.insert("crew");
        }
        _ => {}
    }
    if st.pointer("/location/armistice_zone").and_then(Value::as_bool) == Some(true) {
        s.tags.insert("armistice");
    }
    let seat_raw = st.pointer("/seat_name_raw").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let op = st.pointer("/operator_mode").and_then(Value::as_i64);
    // a mining turret (MOLE) or salvage seat (Reclaimer, MOTH) isn't for a fight: a state of its own,
    // not "In a turret"
    if let Some(tool) = crate::names::tool_seat(&seat_raw) {
        s.tags.insert(if tool == Tool::Mining { "mining_turret" } else { "salvage_seat" });
    } else if seat_raw.contains("turret") || op == Some(4) || sec(live, "turret").is_some() {
        s.tags.insert("turret");
    }
    match op {
        Some(7) => {
            s.tags.insert("mining");
        }
        Some(11) => {
            s.tags.insert("salvage");
        }
        Some(6) => {
            s.tags.insert("scanning");
        }
        // the game's COMBAT operator mode is guns mode: on for all ordinary flying in SCM, so it
        // isn't "In combat" (that comes from the signs of a fight, smart.rs: warnings, hits, firing)
        Some(3) => {
            s.tags.insert("guns");
        }
        Some(8) => {
            s.tags.insert("quantum");
        }
        Some(5) => {
            s.tags.insert("missile");
        }
        Some(9) => {
            s.tags.insert("refuel");
        }
        Some(2) => {
            s.tags.insert("flight_mode");
        }
        _ => {}
    }
    if let Some(v) = sec(live, "vehicle") {
        let vs = &v["state"];
        if vs.pointer("/type").and_then(Value::as_i64) == Some(2) {
            s.tags.insert("ground_vehicle");
        }
        // master mode (5.0): NAV or SCM
        match vs.pointer("/master_mode/mode").and_then(Value::as_i64) {
            Some(1) => {
                s.tags.insert("nav");
            }
            Some(2) => {
                s.tags.insert("scm");
            }
            _ => {}
        }
        let class = vs.pointer("/class_name").and_then(Value::as_str).unwrap_or("");
        let name = vs.pointer("/name").and_then(Value::as_str).unwrap_or("");
        s.ship = format!("{class} {name}").to_lowercase();
        if let Some((c, r)) = crate::names::get().ship_role(class) {
            s.career = c.to_string();
            s.role = r.to_string();
        }
    } else if let Some(ride) = crate::names::ride(&seat_raw) {
        // a ground vehicle or power suit: the game sends its seat and nothing else
        s.tags.insert("ground_vehicle");
        s.ship = format!("{} {}", ride.class, ride.name).to_lowercase();
        if let Some((c, r)) = crate::names::get().ship_role(ride.class) {
            s.career = c.to_string();
            s.role = r.to_string();
        } else if ride.class == "argo_atls_geo" {
            (s.career, s.role) = ("Industrial".into(), "Light Mining".into());
        }
    }
    s
}

pub fn first_match<'a>(rules: &'a [Rule], s: &Situation) -> Option<&'a Rule> {
    rules.iter().find(|r| matches_rule(r, s))
}

/// The rule one deck follows: the first match whose page that deck has. Two decks can have
/// differently named pages, so each goes down the list on its own.
fn deck_match<'a>(rules: &'a [Rule], s: &Situation, known: &[(String, Vec<String>)], device: &str) -> Option<&'a Rule> {
    rules.iter().find(|r| matches_rule(r, s) && has_page(known, device, &r.profile))
}

fn matches_rule(r: &Rule, s: &Situation) -> bool {
    // "Pilot seat, role Mining" (or Salvage) means whoever works the tools. On a MOLE that's the turrets'
    // crew and not the pilot, on a Reclaimer the salvage seats; a rule that names the ship, or its
    // whole role, is taken at its word.
    let role = r.role.trim().to_lowercase();
    let general = r.state == "pilot" && r.ship.trim().is_empty() && role != s.role.to_lowercase();
    let mut state = s.tags.contains(r.state.as_str());
    for (word, tool, tag) in [("mining", Tool::Mining, "mining_turret"), ("salvage", Tool::Salvage, "salvage_seat")] {
        if general && role.contains(word) {
            state = s.tags.contains(tag) || state && !crate::names::pilot_has_no(tool, &s.ship);
        }
    }
    !r.profile.is_empty()
        && state
        && (r.ship.trim().is_empty() || s.ship.contains(&r.ship.trim().to_lowercase()))
        && (r.career.trim().is_empty() || s.career.eq_ignore_ascii_case(r.career.trim()))
        && (r.role.trim().is_empty() || s.role.to_lowercase().contains(&r.role.trim().to_lowercase()))
}

pub fn parse_rules(settings: &Value) -> Vec<Rule> {
    settings
        .get("rules")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|r| Rule {
                    state: r["state"].as_str().unwrap_or("").to_string(),
                    ship: r["ship"].as_str().unwrap_or("").to_string(),
                    career: r["career"].as_str().unwrap_or("").to_string(),
                    role: r["role"].as_str().unwrap_or("").to_string(),
                    profile: r["profile"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Does this deck have a page with that name? Decks whose folder we can't read are asked anyway.
fn has_page(known: &[(String, Vec<String>)], device: &str, profile: &str) -> bool {
    known.iter().find(|(d, _)| d == device).map(|(_, names)| names.iter().any(|n| n == profile)).unwrap_or(true)
}

/// Profile names per device, read from OpenDeck's own profile folder.
pub fn profiles() -> Vec<(String, Vec<String>)> {
    profiles_in(&crate::dirs::opendeck().join("profiles"))
}

fn profiles_in(base: &std::path::Path) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            if !e.path().is_dir() {
                continue;
            }
            let device = e.file_name().to_string_lossy().to_string();
            let mut names = Vec::new();
            page_names(&e.path(), "", &mut names);
            names.sort();
            out.push((device, names));
        }
    }
    out.sort();
    out
}

/// Page names in a deck's folder; pages inside a folder are called "Folder/Page", as in OpenDeck.
fn page_names(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().to_string();
        if f.path().is_dir() {
            if prefix.is_empty() {
                page_names(&f.path(), &format!("{name}/"), out);
            }
        } else if let Some(n) = name.strip_suffix(".json") {
            out.push(format!("{prefix}{n}"));
        }
    }
}

/// How many times the same hand-picked profile in the same situation makes a suggestion.
pub const SUGGEST_AFTER: u32 = 3;

/// A rule the app proposes from your manual Profile-key picks.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub state: String,
    pub career: String,
    pub role: String,
    pub profile: String,
    pub count: u32,
}

impl Suggestion {
    fn key(&self) -> String {
        format!("{}|{}|{}|{}", self.state, self.career, self.role, self.profile)
    }
    /// e.g. "Pilot seat · Industrial / Light Mining → Mining"
    pub fn label(&self) -> String {
        let state = STATES.iter().find(|(k, _)| *k == self.state).map(|(_, l)| *l).unwrap_or(&self.state);
        let ship = match (self.career.is_empty(), self.role.is_empty()) {
            (true, true) => String::new(),
            (false, true) => format!(" · {}", self.career),
            (true, false) => format!(" · {}", self.role),
            (false, false) => format!(" · {} / {}", self.career, self.role),
        };
        format!("{state}{ship} → {}", self.profile)
    }
}

/// Manual picks, remembered between runs in ~/.config/star-panel/profile-picks.json.
#[derive(Default)]
pub struct Picks {
    counts: Vec<Suggestion>,
    dismissed: BTreeSet<String>,
    file: Option<PathBuf>,
}

impl Picks {
    pub fn load() -> Self {
        let file = crate::dirs::config().join("profile-picks.json");
        let mut p = Picks { file: Some(file.clone()), ..Default::default() };
        if let Some(v) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            for c in v["picks"].as_array().into_iter().flatten() {
                p.counts.push(Suggestion {
                    state: c["state"].as_str().unwrap_or("").into(),
                    career: c["career"].as_str().unwrap_or("").into(),
                    role: c["role"].as_str().unwrap_or("").into(),
                    profile: c["profile"].as_str().unwrap_or("").into(),
                    count: c["count"].as_u64().unwrap_or(0) as u32,
                });
            }
            for d in v["dismissed"].as_array().into_iter().flatten() {
                if let Some(d) = d.as_str() {
                    p.dismissed.insert(d.to_string());
                }
            }
        }
        p
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let picks: Vec<Value> = self.counts.iter().map(|c| json!({ "state": c.state, "career": c.career, "role": c.role, "profile": c.profile, "count": c.count })).collect();
        let _ = crate::dirs::save(file, json!({ "picks": picks, "dismissed": self.dismissed }).to_string());
    }

    /// Remember a manual pick in this situation (the most specific state it's in).
    pub fn record(&mut self, s: &Situation, profile: &str) {
        let Some(state) = STATES.iter().map(|(k, _)| *k).find(|k| s.tags.contains(k)) else { return };
        let probe = Suggestion { state: state.into(), career: s.career.clone(), role: s.role.clone(), profile: profile.into(), count: 0 };
        match self.counts.iter_mut().find(|c| c.key() == probe.key()) {
            Some(c) => c.count += 1,
            None => self.counts.push(Suggestion { count: 1, ..probe }),
        }
        self.save();
    }

    /// The most-picked suggestion that isn't already a rule and wasn't turned down.
    pub fn suggestion(&self, rules: &[Rule]) -> Option<Suggestion> {
        self.counts
            .iter()
            .filter(|c| c.count >= SUGGEST_AFTER && !self.dismissed.contains(&c.key()))
            .filter(|c| {
                !rules.iter().any(|r| {
                    r.state == c.state
                        && r.profile == c.profile
                        && (r.career.is_empty() || r.career.eq_ignore_ascii_case(&c.career))
                        && (r.role.is_empty() || c.role.to_lowercase().contains(&r.role.to_lowercase()))
                })
            })
            .max_by_key(|c| c.count)
            .cloned()
    }

    pub fn dismiss(&mut self, sug: &Suggestion) {
        self.dismissed.insert(sug.key());
        self.save();
    }
}

/// Decides when to switch. Pure (no I/O) so it can be tested.
#[derive(Default)]
pub struct Decider {
    pending: Option<String>,   // signature of the state being debounced
    since: Option<Instant>,    // when that state was first seen
    settled: Option<String>,   // signature already acted on (switched, or nothing to switch)
    candidate: Option<String>, // profile the current state matches (for the key picture)
    no_data_since: Option<Instant>,
    idle_applied: bool,        // already went to the no-telemetry profile for this gap
}

impl Decider {
    /// The profile to switch to now, if any (no-telemetry profile: Default).
    #[cfg(test)]
    pub fn decide(&mut self, rules: &[Rule], s: &Situation, paused: bool, now: Instant) -> Option<String> {
        self.decide_with_idle(rules, s, paused, now, DEFAULT_IDLE_PROFILE)
    }

    /// As `decide`, with the profile to use when there's no telemetry ("" = stay put).
    pub fn decide_with_idle(&mut self, rules: &[Rule], s: &Situation, paused: bool, now: Instant, idle: &str) -> Option<String> {
        if !s.known {
            // a short gap is not a state change; a long one sends the deck to the idle profile
            let since = *self.no_data_since.get_or_insert(now);
            if paused || self.idle_applied || idle.is_empty() || now.duration_since(since) < NO_TELEMETRY {
                return None;
            }
            self.idle_applied = true;
            self.pending = None; // whatever state comes back next counts as a change
            self.settled = None;
            self.candidate = None;
            return Some(idle.to_string());
        }
        self.no_data_since = None;
        self.idle_applied = false;
        let sig = s.signature();
        if self.pending.as_deref() != Some(sig.as_str()) {
            self.pending = Some(sig);
            self.since = Some(now);
            self.candidate = first_match(rules, s).map(|r| r.profile.clone());
            return None;
        }
        if paused || now.duration_since(self.since.unwrap_or(now)) < DEBOUNCE {
            return None;
        }
        if self.settled == self.pending {
            return None; // already handled this state: a manual profile choice stays
        }
        self.settled = self.pending.clone();
        self.candidate.clone() // None when no rule matches: the deck stays where it is
    }

    /// The user picked a profile by hand: whatever state is pending now counts as handled,
    /// so nothing switches until the character state changes.
    pub fn manual(&mut self) {
        self.settled = self.pending.clone();
    }

    /// The current state has been acted on.
    fn is_settled(&self) -> bool {
        self.settled.is_some() && self.settled == self.pending
    }

    /// Re-apply the current state (after resuming, editing rules, or a failed switch).
    pub fn unsettle(&mut self) {
        self.settled = None;
    }

    /// Rules changed: re-evaluate what the current state matches.
    pub fn rules_changed(&mut self, rules: &[Rule], s: &Situation) {
        self.candidate = first_match(rules, s).map(|r| r.profile.clone());
        self.settled = None;
    }
}

pub struct AutoProfile {
    pub rules: Vec<Rule>,
    pub paused: bool,
    pub idle_profile: String, // profile when there's no telemetry ("" = stay put)
    pub devices: BTreeSet<String>,
    pub picks: Picks,
    decider: Decider,
    port: u16,
    closing: Option<std::thread::JoinHandle<()>>, // the last switch's connection, while OpenDeck closes it
    pub last_switch: Option<(String, Instant)>,
    known: Vec<(String, Vec<String>)>, // each deck's pages, re-read every few seconds
    known_at: Option<Instant>,
    folder: PathBuf, // OpenDeck's profile folder
    joined: BTreeSet<String>,       // decks connected since the last switch
    held: BTreeMap<String, String>, // decks set by hand: the situation the pick was made in
}

impl AutoProfile {
    pub fn new(port: u16) -> Self {
        // devices OpenDeck knows about, in case it doesn't tell us before the first switch
        let devices = profiles().into_iter().map(|(d, _)| d).collect();
        AutoProfile { rules: Vec::new(), paused: false, idle_profile: DEFAULT_IDLE_PROFILE.into(), devices, picks: Picks::load(), decider: Decider::default(), port, closing: None, last_switch: None, known: Vec::new(), known_at: None, folder: crate::dirs::opendeck().join("profiles"), joined: BTreeSet::new(), held: BTreeMap::new() }
    }

    /// Call often. Switches the deck when the character state has changed and held for DEBOUNCE.
    pub fn tick(&mut self, s: &Situation) {
        self.tick_at(s, Instant::now());
    }

    fn tick_at(&mut self, s: &Situation, now: Instant) {
        if self.known_at.is_none_or(|t| now.duration_since(t) > Duration::from_secs(5)) {
            self.known = profiles_in(&self.folder);
            self.known_at = Some(now);
        }
        let Some(profile) = self.decider.decide_with_idle(&self.rules, s, self.paused, now, &self.idle_profile) else {
            // a deck plugged in since then catches up with the situation the others already followed
            if !self.joined.is_empty() && s.known && !self.paused && self.decider.is_settled() {
                let joined = std::mem::take(&mut self.joined);
                self.known = profiles_in(&self.folder);
                let targets = self.targets(s, None, joined.iter());
                self.switch(&targets);
            }
            return;
        };
        // each deck gets its own page: without telemetry the idle page, else its first matching
        // rule; a deck you set by hand in this situation keeps your pick
        self.known = profiles_in(&self.folder);
        let sig = s.signature();
        let idle = (!s.known).then_some(profile.as_str());
        let free = self.devices.iter().filter(|d| idle.is_some() || self.held.get(*d) != Some(&sig));
        let targets = self.targets(s, idle, free);
        if targets.is_empty() || self.switch(&targets) {
            self.joined.clear();
            self.held.clear();
            if !targets.is_empty() {
                self.last_switch = Some((profile, Instant::now()));
            }
        } else {
            self.decider.unsettle(); // OpenDeck didn't answer: try again next tick
        }
    }

    /// (deck, page) for these decks. `idle`: the no-telemetry page; a deck without it goes to its
    /// Default. Decks nothing fits are left out, so they stay where they are.
    fn targets<'a>(&self, s: &Situation, idle: Option<&str>, decks: impl Iterator<Item = &'a String>) -> Vec<(String, String)> {
        decks
            .filter_map(|d| {
                let page = match idle {
                    Some(p) => [p, DEFAULT_IDLE_PROFILE].into_iter().find(|p| has_page(&self.known, d, p))?.to_string(),
                    None => deck_match(&self.rules, s, &self.known, d)?.profile.clone(),
                };
                Some((d.clone(), page))
            })
            .collect()
    }

    /// OpenDeck connected a deck (or told us about one for the first time).
    pub fn connected(&mut self, device: &str) {
        self.devices.insert(device.to_string());
        self.joined.insert(device.to_string());
    }

    /// A rule worth adding, learned from your manual picks.
    pub fn suggestion(&self) -> Option<Suggestion> {
        self.picks.suggestion(&self.rules)
    }

    /// The profile the current state matches on this deck (for the Auto profile key).
    pub fn candidate_for(&self, device: &str, s: &Situation) -> Option<&str> {
        if device.is_empty() {
            return self.decider.candidate.as_deref();
        }
        deck_match(&self.rules, s, &self.known, device).map(|r| r.profile.as_str())
    }

    /// True after a long telemetry gap, while the deck is on the no-telemetry profile.
    pub fn idle(&self) -> bool {
        self.decider.idle_applied
    }

    /// Resume: apply the current state's profile again.
    pub fn reset(&mut self) {
        self.held.clear();
        self.decider.unsettle();
    }

    /// New rules from the settings page (only acts if they actually changed).
    pub fn set_rules(&mut self, rules: Vec<Rule>, s: &Situation) {
        if rules != self.rules {
            self.rules = rules;
            self.held.clear();
            self.decider.rules_changed(&self.rules, s);
        }
    }

    /// A profile picked by hand (the Star-Panel Profile key): switch now and keep it until the
    /// character state changes, exactly like any other manual choice.
    pub fn manual(&mut self, profile: &str, device: Option<&str>, s: &Situation) -> bool {
        match device {
            // only this deck keeps the pick; the others still follow the rules
            Some(d) => {
                self.held.insert(d.to_string(), s.signature());
                self.joined.remove(d);
            }
            None => self.decider.manual(),
        }
        let known = profiles_in(&self.folder);
        let by_rule = match device {
            Some(d) => deck_match(&self.rules, s, &known, d),
            None => first_match(&self.rules, s),
        };
        if s.known && by_rule.map(|r| r.profile.as_str()) != Some(profile) {
            self.picks.record(s, profile); // only picks the rules don't already make
        }
        let targets: Vec<(String, String)> = match device {
            Some(d) => vec![d.to_string()],
            None => self.devices.iter().cloned().collect(),
        }
        .into_iter()
        .filter(|d| has_page(&known, d, profile))
        .map(|d| (d, profile.to_string()))
        .collect();
        let ok = self.switch(&targets);
        if ok {
            self.last_switch = Some((profile.to_string(), Instant::now()));
        }
        ok
    }

    /// OpenDeck lets only one connection at a time hold the profile-switch registration and
    /// ignores the rest ("already registered; ignoring duplicate registration"). Holding it open
    /// locked out other plugins' profile keys (SC Keys), so connect, send, and close every time.
    ///
    /// `targets` is (deck, page); a deck that isn't listed keeps the page it's on.
    fn switch(&mut self, targets: &[(String, String)]) -> bool {
        if targets.is_empty() {
            return false;
        }
        // a switch right after another: the first must be closed, or OpenDeck ignores this one
        if let Some(t) = self.closing.take() {
            let _ = t.join();
        }
        let Some((ws, ok)) = send_switch(self.port, targets) else { return false };
        // OpenDeck's answer can take a moment, and key releases and dials wait on this thread
        self.closing = Some(std::thread::spawn(move || wait_closed(ws)));
        ok
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// Connect, ask for the pages and begin to close. None: OpenDeck didn't answer.
fn send_switch(port: u16, targets: &[(String, String)]) -> Option<(Socket, bool)> {
    let mut ws = connect(port)?;
    let mut ok = false;
    for (device, profile) in targets {
        let msg = json!({ "event": "switchProfile", "device": device, "profile": profile });
        ok |= ws.send(Message::Text(msg.to_string().into())).is_ok();
    }
    let _ = ws.flush();
    let _ = ws.close(None);
    Some((ws, ok))
}

/// Let OpenDeck see the close, so the registration is released before anyone else needs it.
fn wait_closed(mut ws: Socket) {
    let deadline = Instant::now() + Duration::from_millis(300);
    if let MaybeTlsStream::Plain(s) = ws.get_ref() {
        let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
    }
    while Instant::now() < deadline {
        match ws.read() {
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break, // closed
        }
    }
}

fn connect(port: u16) -> Option<Socket> {
    let stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let (mut ws, _) = tungstenite::client(format!("ws://127.0.0.1:{port}").as_str(), MaybeTlsStream::Plain(stream)).ok()?;
    ws.send(Message::Text(json!({ "event": "registerPlugin", "uuid": SWITCH_UUID }).to_string().into())).ok()?;
    Some(ws)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_only_decks_with_the_page() {
        let known = vec![("old".to_string(), vec!["Default".to_string(), "SP Combat".to_string()]), ("xl".to_string(), vec!["Default".to_string()])];
        assert!(has_page(&known, "old", "SP Combat"));
        assert!(!has_page(&known, "xl", "SP Combat"));
        assert!(has_page(&known, "xl", "Default"));
        assert!(has_page(&known, "unseen", "SP Combat")); // a deck we know nothing about is still asked
    }

    #[test]
    fn each_deck_follows_its_own_pages() {
        let rule = |state: &str, role: &str, page: &str| Rule { state: state.into(), ship: "".into(), career: "".into(), role: role.into(), profile: page.into() };
        let pages = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // one deck with the prebuilt pages, one with the user's own
        let known = vec![("xl".to_string(), pages(&["Default", "SP Flight", "SP Mining", "SP On foot"])), ("old".to_string(), pages(&["Default", "Systems", "On Foot"]))];
        let rules = vec![rule("on_foot", "", "SP On foot"), rule("pilot", "Mining", "SP Mining"), rule("pilot", "", "SP Flight"), rule("pilot", "", "Systems")];
        let pilot = |class: &str| situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": class }))));
        let page = |s: &Situation, d: &str| deck_match(&rules, s, &known, d).map(|r| r.profile.clone());
        let arrow = pilot("ANVL_Arrow");
        assert_eq!((page(&arrow, "xl").as_deref(), page(&arrow, "old").as_deref()), (Some("SP Flight"), Some("Systems")));
        // the old deck has no mining page, so its general pilot rule applies
        let miner = pilot("MISC_Prospector");
        assert_eq!((page(&miner, "xl").as_deref(), page(&miner, "old").as_deref()), (Some("SP Mining"), Some("Systems")));
        // no rule leads to a page on the old deck: it stays where it is
        let foot = situation(&live(json!({ "locomotion": 1 }), None));
        assert_eq!((page(&foot, "xl").as_deref(), page(&foot, "old")), (Some("SP On foot"), None));
    }

    fn live(actor_state: Value, vehicle: Option<Value>) -> Value {
        let mut sections = json!({ "actor": { "stale": false, "data": { "state": actor_state } } });
        if let Some(v) = vehicle {
            sections["vehicle"] = json!({ "stale": false, "data": { "state": v } });
        }
        json!({ "sections": sections })
    }

    #[test]
    fn situations_and_rules() {
        let rules = vec![
            Rule { state: "turret".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Turrets".into() },
            Rule { state: "pilot".into(), ship: "prospector".into(), career: "".into(), role: "".into(), profile: "Mining".into() },
            Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Systems".into() },
            Rule { state: "on_foot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Star Cit".into() },
        ];
        let foot = situation(&live(json!({ "locomotion": 1 }), None));
        assert_eq!(first_match(&rules, &foot).map(|r| r.profile.as_str()), Some("Star Cit"));

        let pilot = situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": "ANVL_Arrow", "name": "Anvil Arrow" }))));
        assert_eq!(first_match(&rules, &pilot).map(|r| r.profile.as_str()), Some("Systems"));

        let miner = situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": "MISC_Prospector", "name": "MISC Prospector" }))));
        assert_eq!(first_match(&rules, &miner).map(|r| r.profile.as_str()), Some("Mining"));

        let turret = situation(&live(
            json!({ "locomotion": 3, "crew_role": 2, "seat_name_raw": "RSI_Constellation_Seat_Turret_Left_123456" }),
            Some(json!({ "class_name": "RSI_Constellation_Andromeda" })),
        ));
        assert!(turret.tags.contains("turret"));
        assert_eq!(first_match(&rules, &turret).map(|r| r.profile.as_str()), Some("Turrets"));

        // ships whose tools aren't the pilot's: the MOLE's lasers, the Reclaimer's salvage beams and claw
        let page = |rules: &[Rule], class: &str, crew: i64, seat: &str| {
            let s = situation(&live(json!({ "locomotion": 3, "crew_role": crew, "seat_name_raw": format!("{class}_{seat}_970500544743") }), Some(json!({ "class_name": class, "name": class }))));
            assert!(!s.tags.contains("turret"), "{class} {seat}");
            first_match(rules, &s).map(|r| r.profile.clone()).unwrap_or_default()
        };
        let rule = |state: &str, ship: &str, role: &str, page: &str| Rule { state: state.into(), ship: ship.into(), career: "".into(), role: role.into(), profile: page.into() };
        let built = [rule("turret", "", "", "SP Turret"), rule("pilot", "", "Mining", "SP Mining"), rule("pilot", "", "Salvage", "SP Salvage"), rule("pilot", "", "", "SP Flight")];
        for (class, crew, seat, want) in [
            ("ARGO_MOLE", 1, "SCItem_SeatAccess", "SP Flight"),
            ("ARGO_MOLE", 2, "TurretLeft_SeatAccess", "SP Mining"),
            ("AEGS_Reclaimer", 1, "SeatAccess_Pilot", "SP Flight"),
            ("AEGS_Reclaimer", 3, "SeatAccess_TractorBeam_Left", "SP Salvage"),
            ("AEGS_Reclaimer", 3, "SeatAccess_Copilot", "SP Salvage"),
            ("ARGO_MOTH", 1, "SCItem_SeatAccess", "SP Salvage"), // its pilot works the tool arm
            ("ARGO_MOTH", 2, "TurretFront_SeatAccess", "SP Salvage"),
            ("DRAK_Vulture", 1, "SCItem_SeatAccess_Pilot", "SP Salvage"),
        ] {
            assert_eq!(page(&built, class, crew, seat), want, "{class} {seat}");
        }
        // a rule of your own that names the ship still holds
        assert_eq!(page(&[rule("pilot", "mole", "Mining", "Mine")], "ARGO_MOLE", 1, "SCItem_SeatAccess"), "Mine");
        assert_eq!(page(&[rule("mining_turret", "", "", "Laser")], "ARGO_MOLE", 2, "TurretLeft_SeatAccess"), "Laser");
        // the Reclaimer's gun turret is still a turret
        let gun = situation(&live(json!({ "locomotion": 3, "crew_role": 2, "seat_name_raw": "AEGS_Reclaimer_SeatAccess_Turret_970500544743" }), Some(json!({ "class_name": "AEGS_Reclaimer" }))));
        assert_eq!(first_match(&built, &gun).map(|r| r.profile.as_str()), Some("SP Turret"));

        let nothing = situation(&json!({ "sections": {} }));
        assert_eq!(first_match(&rules, &nothing), None);
        assert!(!nothing.known);
    }

    #[test]
    fn ground_vehicles_known_from_the_seat() {
        let role = |seat: &str| situation(&live(json!({ "locomotion": 3, "seat_name_raw": seat }), None));
        let mdc = role("GRIN_MDC_SCItem_SeatDashboard_Pilot_982103372345");
        assert!(mdc.tags.contains("ground_vehicle") && mdc.role == "Anti-Air" && mdc.ship.contains("greycat mdc"));
        assert_eq!(role("ARGO_ATLS_GEO_SCItem_Seat_Driver_1").role, "Light Mining");
        let s = situation(&live(json!({ "locomotion": 3, "crew_role": 0, "seat_name_raw": "ARGO_ATLS_PowerSuit_SCItem_Seat_Driver_981617031145" }), None));
        let rule = |state: &str, ship: &str, page: &str| Rule { state: state.into(), ship: ship.into(), career: "".into(), role: "".into(), profile: page.into() };
        let rules = vec![rule("ground_vehicle", "atls", "Suit"), rule("ground_vehicle", "", "SP Ground")];
        assert_eq!(first_match(&rules, &s).map(|r| r.profile.as_str()), Some("Suit"));
        assert_eq!(first_match(&rules[1..], &s).map(|r| r.profile.as_str()), Some("SP Ground"));
        let seat = situation(&live(json!({ "locomotion": 3, "seat_name_raw": "ANVL_Arrow_Seat_Pilot_1" }), None));
        assert!(!seat.tags.contains("ground_vehicle"));
    }

    #[test]
    fn manual_profile_stays_until_state_changes() {
        let rules = vec![
            Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Systems".into() },
            Rule { state: "on_foot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Star Cit".into() },
        ];
        let foot = situation(&live(json!({ "locomotion": 1 }), None));
        let pilot = situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": "ANVL_Arrow" }))));
        let gap = situation(&json!({ "sections": {} }));
        let mut d = Decider::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);

        // sit down: switches to Systems once the state has held for a second
        assert_eq!(d.decide(&rules, &pilot, false, at(0)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(500)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(1100)).as_deref(), Some("Systems"));
        // you now pick another profile by hand: nothing switches back while you stay put
        for ms in (1200..60_000).step_by(250) {
            assert_eq!(d.decide(&rules, &pilot, false, at(ms)), None);
        }
        // a telemetry gap is not a state change
        assert_eq!(d.decide(&rules, &gap, false, at(60_100)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(62_000)), None);
        // a brief flicker to another state (under a second) doesn't switch either
        assert_eq!(d.decide(&rules, &foot, false, at(63_000)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(63_400)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(65_000)), None);
        // standing up for real: switches to Star Cit
        assert_eq!(d.decide(&rules, &foot, false, at(70_000)), None);
        assert_eq!(d.decide(&rules, &foot, false, at(71_100)).as_deref(), Some("Star Cit"));
        // sitting again: back to Systems (a new state change)
        assert_eq!(d.decide(&rules, &pilot, false, at(80_000)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(81_100)).as_deref(), Some("Systems"));
        // a state with no rule leaves the deck alone
        let eva = situation(&live(json!({ "locomotion": 2 }), None));
        assert_eq!(d.decide(&rules, &eva, false, at(90_000)), None);
        assert_eq!(d.decide(&rules, &eva, false, at(91_100)), None);
    }

    #[test]
    fn no_telemetry_goes_to_default_then_back() {
        let rules = vec![Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Systems".into() }];
        let pilot = situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": "ANVL_Arrow" }))));
        let gone = situation(&json!({ "sections": {} }));
        let mut d = Decider::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        d.decide(&rules, &pilot, false, at(0));
        assert_eq!(d.decide(&rules, &pilot, false, at(1100)).as_deref(), Some("Systems"));
        // telemetry stops: nothing for 10 s, then Default (once)
        assert_eq!(d.decide(&rules, &gone, false, at(2000)), None);
        assert_eq!(d.decide(&rules, &gone, false, at(11_000)), None);
        assert_eq!(d.decide(&rules, &gone, false, at(12_100)).as_deref(), Some("Default"));
        assert_eq!(d.decide(&rules, &gone, false, at(30_000)), None);
        // telemetry back in the same seat: that's a change, so Systems again
        assert_eq!(d.decide(&rules, &pilot, false, at(40_000)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(41_100)).as_deref(), Some("Systems"));
        // an empty idle profile means stay put
        let mut d2 = Decider::default();
        assert_eq!(d2.decide_with_idle(&rules, &gone, false, at(0), ""), None);
        assert_eq!(d2.decide_with_idle(&rules, &gone, false, at(20_000), ""), None);
    }

    #[test]
    fn career_and_role_rules() {
        let rules = vec![
            Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "mining".into(), profile: "Mining".into() },
            Rule { state: "pilot".into(), ship: "".into(), career: "Combat".into(), role: "".into(), profile: "MFDS".into() },
            Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Systems".into() },
        ];
        let seat = |class: &str| situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": class }))));
        let miner = seat("MISC_Prospector_1234567890");
        assert_eq!((miner.career.as_str(), miner.role.as_str()), ("Industrial", "Light Mining"));
        assert_eq!(first_match(&rules, &miner).map(|r| r.profile.as_str()), Some("Mining"));
        assert_eq!(first_match(&rules, &seat("ANVL_Arrow")).map(|r| r.profile.as_str()), Some("MFDS"));
        assert_eq!(first_match(&rules, &seat("Unknown_Thing")).map(|r| r.profile.as_str()), Some("Systems"));
    }

    #[test]
    fn manual_pick_holds_even_during_debounce() {
        let rules = vec![Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Systems".into() }];
        let pilot = situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": "ANVL_Arrow" }))));
        let foot = situation(&live(json!({ "locomotion": 1 }), None));
        let mut d = Decider::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        assert_eq!(d.decide(&rules, &pilot, false, at(0)), None);
        d.manual(); // Profile key pressed right after sitting down
        assert_eq!(d.decide(&rules, &pilot, false, at(1500)), None);
        assert_eq!(d.decide(&rules, &pilot, false, at(30_000)), None);
        // state change: rules apply again
        d.decide(&rules, &foot, false, at(31_000));
        d.decide(&rules, &foot, false, at(32_100));
        d.decide(&rules, &pilot, false, at(33_000));
        assert_eq!(d.decide(&rules, &pilot, false, at(34_100)).as_deref(), Some("Systems"));
    }

    #[test]
    fn career_names_present() {
        let (c, r) = crate::names::get().careers_and_roles();
        assert!(c.iter().any(|x| x == "Industrial") && r.iter().any(|x| x == "Light Fighter"));
    }

    #[test]
    fn learns_a_rule_from_manual_picks() {
        let mut p = Picks::default(); // no file: nothing written during tests
        let rules = vec![Rule { state: "pilot".into(), ship: "".into(), career: "".into(), role: "".into(), profile: "Systems".into() }];
        let miner = situation(&live(json!({ "locomotion": 3, "crew_role": 1 }), Some(json!({ "class_name": "MISC_Prospector" }))));
        for _ in 0..2 {
            p.record(&miner, "Mining");
        }
        assert_eq!(p.suggestion(&rules), None);
        p.record(&miner, "Mining");
        let sug = p.suggestion(&rules).expect("suggestion after 3 picks");
        assert_eq!((sug.state.as_str(), sug.career.as_str(), sug.role.as_str(), sug.profile.as_str()), ("pilot", "Industrial", "Light Mining", "Mining"));
        assert_eq!(sug.label(), "Pilot seat · Industrial / Light Mining → Mining");
        // once it's a rule, or turned down, it's not suggested again
        let mut with = rules.clone();
        with.insert(0, Rule { state: "pilot".into(), ship: "".into(), career: "Industrial".into(), role: "".into(), profile: "Mining".into() });
        assert_eq!(p.suggestion(&with), None);
        p.dismiss(&sug);
        assert_eq!(p.suggestion(&rules), None);
    }
}

/// Three decks with differently named pages against a stand-in OpenDeck that behaves like the real
/// one: it only listens to the profile-switch registration and remembers the page each deck is on.
/// The whole path runs: telemetry values -> situation -> rules -> the messages OpenDeck gets.
#[cfg(test)]
mod three_decks {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    const XL: &str = "sd-XL"; // the prebuilt SP pages
    const OLD: &str = "sd-OLD"; // the user's own names
    const MINI: &str = "sd-MINI"; // six keys: only two pages

    struct Sim {
        auto: AutoProfile,
        pages: Arc<Mutex<BTreeMap<String, String>>>,
        log: Arc<Mutex<Vec<(String, String)>>>,
        folder: PathBuf,
        now: Instant,
        sit: Situation,
    }

    fn rule(state: &str, role: &str, page: &str) -> Rule {
        Rule { state: state.into(), ship: String::new(), career: String::new(), role: role.into(), profile: page.into() }
    }

    fn rules() -> Vec<Rule> {
        vec![
            rule("combat", "", "SP Combat"),
            rule("turret", "", "SP Turret"),
            rule("on_foot", "", "SP On foot"),
            rule("pilot", "Mining", "SP Mining"),
            rule("pilot", "", "SP Flight"),
            // the second deck's own pages, added underneath
            rule("combat", "", "Combat"),
            rule("on_foot", "", "On Foot"),
            rule("pilot", "", "Systems"),
            // the little deck
            rule("seated", "", "Ship"),
        ]
    }

    /// The stand-in OpenDeck: one connection at a time may register for switching.
    fn opendeck(pages: Arc<Mutex<BTreeMap<String, String>>>, log: Arc<Mutex<Vec<(String, String)>>>, folder: PathBuf) -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let Ok(mut ws) = tungstenite::accept(c) else { continue };
                let mut registered = false;
                while let Ok(m) = ws.read() {
                    let Message::Text(t) = m else { continue };
                    let v: Value = serde_json::from_str(&t).unwrap();
                    match v["event"].as_str() {
                        Some("registerPlugin") => registered = v["uuid"] == SWITCH_UUID,
                        Some("switchProfile") => {
                            assert!(registered, "switched before registering");
                            let (d, p) = (v["device"].as_str().unwrap().to_string(), v["profile"].as_str().unwrap().to_string());
                            // the real one would make an empty page of that name
                            assert!(folder.join(&d).join(format!("{p}.json")).is_file(), "{d} was sent to {p}, which it doesn't have");
                            pages.lock().unwrap().insert(d.clone(), p.clone());
                            log.lock().unwrap().push((d, p));
                        }
                        _ => {}
                    }
                }
            }
        });
        port
    }

    impl Sim {
        fn new(name: &str, decks: &[(&str, &[&str])]) -> Sim {
            let folder = std::env::temp_dir().join(format!("star-panel-decks-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            for (d, pages) in decks {
                for p in *pages {
                    let f = folder.join(d).join(format!("{p}.json"));
                    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                    std::fs::write(f, "{}").unwrap();
                }
            }
            let pages: Arc<Mutex<BTreeMap<String, String>>> = Arc::new(Mutex::new(decks.iter().map(|(d, _)| (d.to_string(), "Default".to_string())).collect()));
            let log = Arc::new(Mutex::new(Vec::new()));
            let port = opendeck(pages.clone(), log.clone(), folder.clone());
            let mut auto = AutoProfile::new(port);
            auto.folder = folder.clone();
            auto.picks = Picks::default(); // never the user's own file
            auto.devices = decks.iter().map(|(d, _)| d.to_string()).collect();
            let sit = Situation::default();
            auto.set_rules(rules(), &sit);
            Sim { auto, pages, log, folder, now: Instant::now(), sit }
        }

        fn standard(name: &str) -> Sim {
            Sim::new(
                name,
                &[
                    (XL, &["Default", "SP Combat", "SP Turret", "SP On foot", "SP Mining", "SP Flight"]),
                    (OLD, &["Default", "Combat", "On Foot", "Systems", "MFDS"]),
                    (MINI, &["Default", "Ship"]),
                ],
            )
        }

        /// Hold a situation for a while, ticking ten times a second like the plugin.
        fn hold(&mut self, live: Value, ms: u64) {
            self.hold_as(live, &[], ms);
        }

        /// As `hold`, with states the insights add (combat signs, quantum ...).
        fn hold_as(&mut self, live: Value, also: &[&'static str], ms: u64) {
            self.sit = situation(&live);
            self.sit.tags.extend(also.iter().copied());
            for _ in 0..ms / 100 {
                self.now += Duration::from_millis(100);
                self.auto.tick_at(&self.sit, self.now);
            }
        }

        /// The page each deck is on: (XL, OLD, MINI).
        fn at(&self) -> (String, String, String) {
            std::thread::sleep(Duration::from_millis(100)); // let the stand-in read the last message
            let p = self.pages.lock().unwrap();
            let g = |d: &str| p.get(d).cloned().unwrap_or_default();
            (g(XL), g(OLD), g(MINI))
        }

        fn expect(&self, what: &str, xl: &str, old: &str, mini: &str) {
            assert_eq!(self.at(), (xl.to_string(), old.to_string(), mini.to_string()), "{what}");
        }
    }

    impl Drop for Sim {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn live(actor: Value, class: Option<&str>) -> Value {
        let mut s = json!({ "actor": { "stale": false, "data": { "state": actor } } });
        if let Some(c) = class {
            s["vehicle"] = json!({ "stale": false, "data": { "state": { "class_name": c, "name": c } } });
        }
        json!({ "sections": s })
    }
    fn foot() -> Value {
        live(json!({ "locomotion": 1 }), None)
    }
    fn pilot(class: &str) -> Value {
        live(json!({ "locomotion": 3, "crew_role": 1 }), Some(class))
    }
    fn guns(class: &str) -> Value {
        live(json!({ "locomotion": 3, "crew_role": 1, "operator_mode": 3 }), Some(class))
    }

    /// As the PTU sent it (2026-12-18): the Perseus's manned top turret, guns operator mode, no
    /// warning lit. A turret, not combat.
    #[test]
    fn perseus_turret_at_rest_is_a_turret() {
        let v = json!({ "sections": {
            "actor": { "stale": false, "data": { "state": { "locomotion": 3, "crew_role": 2, "operator_mode": 3,
                "seat_name_raw": "RSI_Perseus_MannedTurret_Top_902137363414", "seat_name": "RSI Perseus MannedTurret Top" } } },
            "vehicle": { "stale": false, "data": { "state": { "name": "RSI Perseus", "health": 1.0, "shields": { "faces": [1.0, 1.0, 1.0, 1.0], "level": 1.0 },
                "annunciators": { "cool": 2, "hit": 1, "misl": 1, "prox": 1, "pwr": 1, "qdrv": 2, "radr": 1, "shld": 4, "thr": 1, "wpn": 4 } } } },
            "turret": { "stale": false, "data": { "light_amplification": false } } } });
        let mut ins = crate::smart::Insights::default();
        ins.update(&v);
        let s = situation_with(&v, &ins);
        assert!(s.tags.contains("turret") && s.tags.contains("gunner"), "{:?}", s.tags);
        assert!(!s.tags.contains("combat"), "{:?}", s.tags);
    }

    /// Guns mode alone isn't combat; a warning light, a hit or firing is.
    #[test]
    fn combat_is_signs_of_a_fight_not_guns_mode() {
        let mut v = guns("ANVL_Arrow");
        v["sections"]["vehicle"]["data"]["state"]["annunciators"] = json!({ "misl": 1, "radr": 1, "hit": 1 });
        let mut ins = crate::smart::Insights::default();
        ins.update(&v);
        let s = situation_with(&v, &ins);
        assert!(s.tags.contains("guns") && s.tags.contains("pilot"));
        assert!(!s.tags.contains("combat"), "flying in SCM with guns selected");
        v["sections"]["vehicle"]["data"]["state"]["annunciators"]["misl"] = json!(6);
        ins.update(&v);
        assert!(situation_with(&v, &ins).tags.contains("combat"), "incoming missile");
        // the same fight from a turret: the turret's page stays
        let mut t = turret();
        t["sections"]["vehicle"]["data"]["state"]["annunciators"] = json!({ "misl": 6 });
        ins.update(&t);
        let s = situation_with(&t, &ins);
        assert!(ins.combat && s.tags.contains("turret") && !s.tags.contains("combat"));
    }
    fn turret() -> Value {
        live(json!({ "locomotion": 3, "crew_role": 2, "seat_name_raw": "RSI_Perseus_MannedTurret_Top_1" }), Some("RSI_Perseus"))
    }
    fn gone() -> Value {
        json!({ "sections": {} })
    }

    #[test]
    fn a_whole_session_moves_every_deck() {
        let mut s = Sim::standard("session");
        s.hold(foot(), 1500);
        s.expect("on foot: the little deck has no rule for it", "SP On foot", "On Foot", "Default");
        s.hold(pilot("ANVL_Arrow"), 1500);
        s.expect("pilot seat", "SP Flight", "Systems", "Ship");
        s.hold(guns("ANVL_Arrow"), 1500);
        s.expect("guns mode is ordinary flying, not combat", "SP Flight", "Systems", "Ship");
        s.hold_as(guns("ANVL_Arrow"), &["combat"], 1500);
        s.expect("combat", "SP Combat", "Combat", "Ship");
        s.hold(guns("ANVL_Arrow"), 1500);
        s.expect("combat over", "SP Flight", "Systems", "Ship");
        s.hold(pilot("MISC_Prospector"), 1500);
        s.expect("mining ship: only the XL has a mining page", "SP Mining", "Systems", "Ship");
        s.hold(turret(), 1500);
        s.expect("turret: the old deck has nothing for it and stays", "SP Turret", "Systems", "Ship");
        s.hold(foot(), 1500);
        s.expect("back on foot", "SP On foot", "On Foot", "Ship");
    }

    #[test]
    fn rule_order_between_decks_does_not_matter() {
        for (n, turn) in [0usize, 3, 5, 8].into_iter().enumerate() {
            let mut s = Sim::standard(&format!("order{n}"));
            let mut r = rules();
            r.rotate_left(turn);
            // keep "mining before flight" on the XL, the one order that matters on a single deck
            r.sort_by_key(|x| x.role.is_empty());
            r.sort_by_key(|x| x.state != "combat");
            let sit = Situation::default();
            s.auto.set_rules(r, &sit);
            s.hold_as(guns("ANVL_Arrow"), &["combat"], 1500);
            s.expect("combat", "SP Combat", "Combat", "Ship");
            s.hold(pilot("MISC_Prospector"), 1500);
            s.expect("mining", "SP Mining", "Systems", "Ship");
        }
    }

    #[test]
    fn a_hand_pick_holds_only_its_own_deck() {
        let mut s = Sim::standard("hand");
        s.hold(foot(), 1500);
        // sit down and pick a page on one deck before the second is up
        s.hold(pilot("ANVL_Arrow"), 400);
        let sit = situation(&pilot("ANVL_Arrow"));
        assert!(s.auto.manual("MFDS", Some(OLD), &sit));
        s.hold(pilot("ANVL_Arrow"), 3000);
        s.expect("the other two still follow the rules", "SP Flight", "MFDS", "Ship");
        // a pick after everything settled stays too
        assert!(s.auto.manual("SP Mining", Some(XL), &sit));
        s.hold(pilot("ANVL_Arrow"), 30_000);
        s.expect("picks stay", "SP Mining", "MFDS", "Ship");
        s.hold(foot(), 1500);
        s.expect("until the situation changes", "SP On foot", "On Foot", "Ship");
    }

    #[test]
    fn a_deck_plugged_in_later_catches_up() {
        let mut s = Sim::standard("late");
        s.auto.devices.remove(OLD);
        s.hold(pilot("ANVL_Arrow"), 1500);
        s.expect("two decks", "SP Flight", "Default", "Ship");
        let before = s.log.lock().unwrap().len();
        s.auto.connected(OLD);
        s.hold(pilot("ANVL_Arrow"), 500);
        s.expect("the third joins", "SP Flight", "Systems", "Ship");
        assert_eq!(s.log.lock().unwrap().len(), before + 1, "and the others are left alone");
    }

    #[test]
    fn no_telemetry_moves_every_deck() {
        let mut s = Sim::standard("idle");
        s.hold(pilot("ANVL_Arrow"), 1500);
        s.hold(gone(), 11_000);
        s.expect("default", "Default", "Default", "Default");
        s.hold(pilot("ANVL_Arrow"), 1500);
        s.expect("and back", "SP Flight", "Systems", "Ship");
        // an idle page only one deck has: the others go to their Default
        s.auto.idle_profile = "MFDS".into();
        s.hold(gone(), 11_000);
        s.expect("own idle page", "Default", "MFDS", "Default");
    }

    #[test]
    fn pages_in_folders_count() {
        let mut s = Sim::new("folders", &[(XL, &["Default", "Star Citizen/Flying"]), (OLD, &["Default", "Systems"]), (MINI, &["Default"])]);
        let sit = Situation::default();
        s.auto.set_rules(vec![rule("pilot", "", "Star Citizen/Flying"), rule("pilot", "", "Systems")], &sit);
        s.hold(pilot("ANVL_Arrow"), 1500);
        s.expect("folder page", "Star Citizen/Flying", "Systems", "Default");
    }

    /// Key releases and dials wait on the thread that switches: an OpenDeck slow to close the
    /// connection must not hold it up. The next switch does wait for that close.
    #[test]
    fn a_slow_opendeck_does_not_hold_up_the_plugin() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut auto = AutoProfile::new(l.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let open: Vec<_> = l.incoming().flatten().filter_map(|c| tungstenite::accept(c).ok()).collect(); // never answers a close
            drop(open);
        });
        let to = [(XL.to_string(), "Default".to_string())];
        let t = Instant::now();
        assert!(auto.switch(&to));
        assert!(t.elapsed() < Duration::from_millis(150), "{:?}", t.elapsed());
        assert!(auto.switch(&to));
        assert!(t.elapsed() >= Duration::from_millis(250), "{:?}", t.elapsed());
    }

    #[test]
    fn pause_flicker_and_no_rules() {
        let mut s = Sim::standard("quiet");
        s.hold(pilot("ANVL_Arrow"), 1500);
        s.at(); // the messages are read on the stand-in's own thread
        let n = s.log.lock().unwrap().len();
        assert_eq!(n, 3, "one message per deck");
        s.hold(foot(), 500); // under a second
        s.hold(pilot("ANVL_Arrow"), 60_000);
        s.at();
        assert_eq!(s.log.lock().unwrap().len(), n, "a flicker or a long flight sends nothing");
        s.auto.paused = true;
        s.hold(foot(), 3000);
        s.expect("paused", "SP Flight", "Systems", "Ship");
        s.auto.paused = false;
        s.auto.reset();
        s.hold(foot(), 1500);
        s.expect("resumed", "SP On foot", "On Foot", "Ship");
        let sit = Situation::default();
        s.auto.set_rules(Vec::new(), &sit);
        s.hold(pilot("ANVL_Arrow"), 3000);
        s.expect("no rules: nothing moves", "SP On foot", "On Foot", "Ship");
    }
}
