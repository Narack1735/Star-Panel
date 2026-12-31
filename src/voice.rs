//! Voice control, trial stage: a wake word ("computer") or push-to-talk, then one of a fixed list
//! of commands, recognised on this PC by Vosk (https://alphacephei.com/vosk, Apache 2.0).
//!
//! A command presses your own key for it once, if you've switched that on and the game is the window
//! in front (voice_ui.rs); otherwise it only says which key it would press. No sound is written to disk or
//! leaves the PC; speech without the wake word is thrown away as soon as it's recognised.
//!
//! `Brain` decides what the recognised words mean (no engine needed: see the tests), `Ears` runs the
//! engine on a stream of sound, `listen` feeds it from the microphone. Times are seconds of sound.
//!
//! The engine and its model are a separate download in <data>/voice (not part of the packages).

use std::ffi::{c_char, c_int, c_short, c_void, CStr, CString};
use std::path::{Path, PathBuf};

use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::keys::Bindings;
use crate::opendeck::{startup, too_soon, Startup, ENGINES_FOLLOW, FLIGHT_READY};

pub const RATE: u32 = 16_000;
/// How long it waits for a command after the wake word, and for "confirm".
const WAIT: f64 = 4.0;
const CONFIRM: f64 = 8.0; // (it isn't listening while it says "please confirm")
/// The recogniser's own certainty (0..1) needed for the wake word.
const SURE_WAKE: f64 = 0.75;
/// A complete command that hasn't changed for this long is taken without waiting for the pause.
const SETTLED: f64 = 0.35;

pub const WAKES: &[&str] = &["computer", "hey computer", "star panel"];

// ---------------------------------------------------------------- the commands

/// What the game can report as already done: (setting, in words, path under the vehicle's state,
/// the values that mean so; true / false count as 1 / 0).
pub const STATES: &[(&str, &str, &str, &[i64])] = &[
    ("gear_down", "the landing gear is down", "/flight/state/gear", &[2, 3]),
    ("gear_up", "the landing gear is up", "/flight/state/gear", &[1, 4]),
    ("vtol_on", "VTOL is on", "/flight/state/vtol", &[2, 3]),
    ("vtol_off", "VTOL is off", "/flight/state/vtol", &[1, 4]),
    ("lights_on", "the lights are on", "/lights_enabled", &[1]),
    ("lights_off", "the lights are off", "/lights_enabled", &[0]),
    ("doors_open", "the doors are open", "/doors/open_state", &[1]),
    ("doors_closed", "the doors are closed", "/doors/open_state", &[2]),
    ("doors_locked", "the doors are locked", "/doors/lock_state", &[2]),
    ("doors_unlocked", "the doors are unlocked", "/doors/lock_state", &[1]),
    ("mode_nav", "the ship is in NAV mode", "/master_mode/mode", &[1]),
    ("mode_scm", "the ship is in SCM mode", "/master_mode/mode", &[2]),
    ("power_on", "the ship is powered", "/power/powerplants", &[1]),
    ("power_off", "the ship is off", "/power/powerplants", &[0]),
    ("coupled", "flight is coupled", "/flight/settings/ifcs_coupled/active", &[1]),
    ("decoupled", "flight is decoupled", "/flight/settings/ifcs_coupled/active", &[0]),
    ("cruise_on", "cruise is on", "/flight/settings/ifcs_cruise_mode/active", &[1]),
    ("cruise_off", "cruise is off", "/flight/settings/ifcs_cruise_mode/active", &[0]),
    ("engines_on", "the engines are on", "/power/engines", &[1]),
    ("engines_off", "the engines are off", "/power/engines", &[0]),
    ("shields_on", "the shields are on", "/power/shield_generators", &[1]),
    ("shields_off", "the shields are off", "/power/shield_generators", &[0]),
    ("weapons_on", "the weapons are powered", "/power/weapons", &[1]),
    ("weapons_off", "the weapons are off", "/power/weapons", &[0]),
    ("limiter_on", "the speed limiter is on", "/flight/settings/ifcs_speed_limiter/active", &[1]),
    ("limiter_off", "the speed limiter is off", "/flight/settings/ifcs_speed_limiter/active", &[0]),
    ("prox_on", "proximity assist is on", "/flight/settings/ifcs_proximity_assist/active", &[1]),
    ("prox_off", "proximity assist is off", "/flight/settings/ifcs_proximity_assist/active", &[0]),
    ("night_on", "light amplification is on", "/flight/settings/flight_light_amplification", &[1]),
    ("night_off", "light amplification is off", "/flight/settings/flight_light_amplification", &[0]),
    ("gsafe_on", "G-safe is on", "/flight/settings/ifcs_g_safe/active", &[1]),
    ("gsafe_off", "G-safe is off", "/flight/settings/ifcs_g_safe/active", &[0]),
];

/// Ship power: one key for on and off, so it's only pressed when the game says which it is now.
const POWER: &str = "v_power_toggle";
const ENGINES: &str = "v_power_toggle_thrusters";
/// The same for these.
const SWITCHES: [&str; 4] = [POWER, ENGINES, "v_power_toggle_shields", "v_power_toggle_weapons"];

/// What a command that only taps its key is saved with, in ms, and how long the tap really is: well
/// over a slow frame, well under the quarter second the game takes for a hold.
pub const TAP: u32 = 40;
pub const TAPPED: u32 = 100;

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Command {
    pub name: String,
    /// ways to say it; a word in [brackets] may be left out
    pub say: Vec<String>,
    /// how the engine hears you say it, from training
    pub heard: Vec<String>,
    pub action: String,
    /// how long the key is held, in ms
    pub hold: u32,
    /// nothing is pressed when the game says this is already so (STATES; "" = always press)
    pub unless: String,
    /// where it works: "ship" (seated), "foot", or "" (both). The same key does other things elsewhere.
    pub place: String,
    /// asks for "confirm" first
    pub confirm: bool,
    pub off: bool,
    /// its heading in the list
    pub group: String,
}

/// Everything you can change, kept in <config>/voice.json.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// voice control is on: the engine is loaded and the deck's keys work (from a file without this:
    /// on, it was being used)
    #[serde(default = "yes")]
    pub on: bool,
    /// which built-in commands it has had (so new ones are added once, and ones you deleted stay away)
    #[serde(default = "first_list")]
    pub list: u32,
    /// the speech model's folder name ("" = the first there is)
    pub model: String,
    /// the microphone, by the desktop's name for it ("" = the desktop's default one)
    pub mic: String,
    pub wake: String,
    pub wake_heard: Vec<String>,
    /// commands press your keys (off until you switch it on)
    pub press: bool,
    /// people talk around you: their words may hang on to a command
    pub noisy: bool,
    /// how sure the engine must be of a command, 0..1
    pub sure: f64,
    pub commands: Vec<Command>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { on: false, list: LIST, model: String::new(), mic: String::new(), wake: WAKES[0].into(), wake_heard: Vec::new(), press: false, noisy: false, sure: 0.8, commands: built_in() }
    }
}

/// The built-in list of now: 1 = the trial's nineteen, 2 = the full one, 3 = with the game's own
/// actions (5.0: quantum, operator modes, scanning, emotes...), 4 = with Star-Panel's own (reading the
/// refinery terminal).
const LIST: u32 = 4;
fn first_list() -> u32 {
    1
}

fn yes() -> bool {
    true
}

fn file() -> PathBuf {
    crate::dirs::config().join("voice.json")
}

impl Settings {
    pub fn load() -> Self {
        let mut s = std::fs::read(file()).ok().and_then(|b| Self::from_file(&b)).unwrap_or_default();
        s.forget_wakes();
        // the game's own Flight Ready did nothing in 4.10, so the command is saved with Ship power;
        // Follow presses the game's own where it can (it works in 5.0)
        for c in s.commands.iter_mut().filter(|c| c.action == "v_flightready" && c.name == "Flight ready") {
            (c.action, c.unless) = (POWER.into(), "power_on".into());
        }
        s.renew();
        s
    }

    /// Until 1.4.0 the callouts' settings were written to the same file: one of those isn't ours (its "on"
    /// would switch voice control on).
    fn from_file(b: &[u8]) -> Option<Self> {
        let v: Value = serde_json::from_slice(b).ok()?;
        if v.get("categories").is_some() && v.get("commands").is_none() {
            return None;
        }
        serde_json::from_value(v).ok()
    }

    /// Add the built-in commands that came since these were saved. Yours stay as they are, but for
    /// phrases that a new command takes over, and where they work, which they couldn't say before.
    fn renew(&mut self) {
        if self.list >= LIST {
            return;
        }
        self.list = LIST;
        for c in &mut self.commands {
            if let Some(b) = built_in().into_iter().find(|b| b.name == c.name) {
                (c.group, c.place) = (b.group, b.place);
            }
            match c.name.as_str() {
                "Flight ready" => c.say.retain(|s| tidy(s) != "start [the] engines"),
                // "more decoys" and "fewer decoys" made the engine hear the word that way
                "Launch decoy" => c.say.extend(["launch decoys", "decoys"].into_iter().filter(|p| !c.say.iter().any(|s| tidy(s) == *p)).map(String::from).collect::<Vec<_>>()),
                "Request landing" => c.say.retain(|s| tidy(s) != "request docking"),
                // 5.0 has Quantum and Flight operator modes: their names are theirs now
                "Navigation mode" => c.say.retain(|s| tidy(s) != "quantum mode"),
                "Combat mode" => c.say.retain(|s| tidy(s) != "flight mode"),
                _ => {}
            }
        }
        let have: Vec<String> = self.commands.iter().map(|c| c.name.clone()).collect();
        self.commands.extend(full_list().into_iter().filter(|c| !have.contains(&c.name)));
    }

    fn wakes(&self) -> Vec<String> {
        std::iter::once(tidy(&self.wake)).chain(self.wake_heard.iter().cloned()).filter(|w| !w.is_empty()).collect()
    }

    /// What was learned with the wake word said along with it: without it, and gone if the rest is
    /// understood anyway.
    fn forget_wakes(&mut self) {
        let wakes = self.wakes();
        for c in &mut self.commands {
            let said: Vec<String> = c.say.iter().flat_map(|s| spoken(s)).collect();
            let mut kept: Vec<String> = Vec::new();
            for h in c.heard.iter().map(|h| without_wake(&wakes, h)) {
                if !h.is_empty() && !said.contains(&h) && !kept.contains(&h) {
                    kept.push(h);
                }
            }
            c.heard = kept;
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::dirs::save(&file(), serde_json::to_vec_pretty(self)?)
    }

    /// What's wrong: (command, or None for the wake word; in words; does it stop all of it, or only
    /// the phrase in question).
    /// `knows` = whether the model has a word. A phrase with one it hasn't got works once trained.
    pub fn problems(&self, knows: impl Fn(&str) -> bool) -> Vec<(Option<usize>, String, bool)> {
        let mut out = Vec::new();
        let wake = tidy(&self.wake);
        if wake.is_empty() {
            out.push((None, "The wake word is empty.".into(), true));
        } else if self.wake_heard.is_empty() && wake.split(' ').any(|w| !knows(w)) {
            out.push((None, format!("The engine doesn't know \"{wake}\": train it, or pick another."), true));
        }
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        for (i, c) in self.commands.iter().enumerate().filter(|(_, c)| !c.off) {
            if c.say.iter().all(|s| tidy(s).is_empty()) {
                out.push((Some(i), "Nothing to say yet.".into(), true));
            }
            if c.action.is_empty() {
                out.push((Some(i), "No game action chosen yet.".into(), true));
            }
            for p in c.phrases() {
                if matches!(p.as_str(), "confirm" | "cancel") || p == wake {
                    out.push((Some(i), format!("\"{p}\" has a meaning of its own."), true));
                }
                if let Some(j) = seen.insert(p.clone(), i).filter(|j| *j != i) {
                    out.push((Some(i), format!("\"{p}\" is also said for {}.", self.commands[j].name), true));
                }
            }
            for w in c.say.iter().flat_map(|s| spoken(s)).flat_map(|p| p.split(' ').map(str::to_string).collect::<Vec<_>>()).collect::<std::collections::BTreeSet<_>>() {
                if c.heard.is_empty() && !knows(&w) {
                    out.push((Some(i), format!("The engine doesn't know \"{w}\": train this command."), false));
                }
            }
        }
        out
    }
}

/// Words as the engine writes them: small letters, no punctuation, single spaces.
pub fn tidy(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() || matches!(c, '\'' | '[' | ']') { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words after the wake word, when it was said first (at most one word before it: "the
/// computer ..."); otherwise all of them.
fn without_wake(wakes: &[String], words: &str) -> String {
    let w: Vec<&str> = words.split(' ').collect();
    for wake in wakes {
        let k: Vec<&str> = wake.split(' ').collect();
        for i in 0..=1 {
            if w.len() >= i + k.len() && w[i..i + k.len()] == k[..] {
                return w[i + k.len()..].join(" ");
            }
        }
    }
    words.to_string()
}

/// A phrase with its optional words in and out.
fn spoken(phrase: &str) -> Vec<String> {
    let phrase = tidy(phrase);
    let words = |keep: bool| {
        phrase
            .split_whitespace()
            .filter(|w| keep || !w.starts_with('['))
            .map(|w| w.trim_matches(['[', ']']))
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (long, short) = (words(true), words(false));
    if long == short || short.is_empty() { vec![long] } else { vec![long, short] }
}

impl Command {
    /// Every way to say it, yours included.
    pub fn phrases(&self) -> Vec<String> {
        let mut all: Vec<String> = self.say.iter().flat_map(|s| spoken(s)).chain(self.heard.iter().cloned()).filter(|p| !p.is_empty()).collect();
        let mut seen = std::collections::HashSet::new();
        all.retain(|p| seen.insert(p.clone()));
        all
    }
}

/// The commands it starts with.
pub fn built_in() -> Vec<Command> {
    let mut all = first_nineteen();
    all.extend(full_list());
    all
}

fn first_nineteen() -> Vec<Command> {
    let c = |group: &str, name: &str, say: &[&str], action: &str, hold: u32, unless: &str| Command {
        group: group.into(),
        place: "ship".into(),
        name: name.into(),
        say: say.iter().map(|s| s.to_string()).collect(),
        action: action.into(),
        hold,
        unless: unless.into(),
        ..Default::default()
    };
    let risky = |c: Command| Command { confirm: true, ..c };
    vec![
        c("Flight", "Gear down", &["lower [the] landing gear", "landing gear down", "gear down"], "v_toggle_landing_system", TAP, "gear_down"),
        c("Flight", "Gear up", &["raise [the] landing gear", "landing gear up", "gear up"], "v_toggle_landing_system", TAP, "gear_up"),
        c("Ship", "Lights on", &["lights on", "turn on [the] lights", "turn [the] lights on"], "v_lights", TAP, "lights_on"),
        c("Ship", "Lights off", &["lights off", "turn off [the] lights", "turn [the] lights off"], "v_lights", TAP, "lights_off"),
        c("Ship", "Open doors", &["open [the] doors", "open all doors"], "v_toggle_all_doors", TAP, "doors_open"),
        c("Ship", "Close doors", &["close [the] doors", "close all doors"], "v_toggle_all_doors", TAP, "doors_closed"),
        c("Flight", "Request landing", &["request landing", "request landing clearance"], "v_atc_request", TAP, ""),
        c("Flight", "Navigation mode", &["navigation mode", "nav mode"], "v_master_mode_cycle_long", 400, "mode_nav"),
        c("Flight", "Combat mode", &["combat mode", "s c m mode"], "v_master_mode_cycle_long", 400, "mode_scm"),
        c("Power", "Power to shields", &["power to shields", "full power to shields", "maximum shields"], "v_engineering_assignment_shields_max", 400, ""),
        c("Power", "Power to weapons", &["power to weapons", "full power to weapons", "maximum weapons"], "v_engineering_assignment_weapons_max", 400, ""),
        c("Power", "Power to engines", &["power to engines", "full power to engines", "maximum engines"], "v_engineering_assignment_engine_max", 400, ""),
        c("Power", "Balance power", &["balance power", "reset power"], "v_engineering_assignment_reset", TAP, ""),
        c("Defence", "Launch decoy", &["launch decoy", "decoy", "launch decoys", "decoys"], "v_weapon_countermeasure_decoy_launch", TAP, ""),
        c("Defence", "Launch noise", &["launch noise"], "v_weapon_countermeasure_noise_launch", TAP, ""),
        c("Ship", "Scan mode", &["scan mode", "scanning mode"], "v_toggle_scan_mode", TAP, ""),
        c("Power", "Flight ready", &["flight ready", "power up"], POWER, TAP, "power_on"),
        risky(c("Power", "Ship power off", &["power off", "shut down [the] ship"], POWER, TAP, "power_off")),
        risky(c("Mining and salvage", "Jettison cargo", &["jettison [the] cargo"], "v_jettison_volatile_cargo", TAP, "")),
    ]
}

/// The rest of the list (2026-12-14): everything in the game that suits a spoken word. Left out: what
/// needs holding or aiming (brake, boost, freelook), and the game's radial menus.
fn full_list() -> Vec<Command> {
    const HOLD: u32 = 400; // the game wants these held for a quarter second
    const LONG: u32 = 700; // and these for half of one
    let c = |group: &str, place: &str, name: &str, say: &str, action: &str, hold: u32, unless: &str| Command {
        group: group.into(),
        place: place.into(),
        name: name.into(),
        say: say.split(" / ").map(str::to_string).collect(),
        action: action.into(),
        hold,
        unless: unless.into(),
        ..Default::default()
    };
    let risky = |c: Command| Command { confirm: true, ..c };
    let ship = |group: &'static str| move |name: &str, say: &str, action: &str| c(group, "ship", name, say, action, TAP, "");
    let switch = |group: &'static str| move |name: &str, say: &str, action: &str, unless: &str| c(group, "ship", name, say, action, TAP, unless);
    let mut all = Vec::new();

    let g = switch("Power");
    all.extend([
        g("Engines on", "engines on / start [the] engines / turn on [the] engines", "v_power_toggle_thrusters", "engines_on"),
        risky(g("Engines off", "engines off / shut down [the] engines / cut [the] engines", "v_power_toggle_thrusters", "engines_off")),
        g("Shields on", "shields on / turn on [the] shields", "v_power_toggle_shields", "shields_on"),
        risky(g("Shields off", "shields off / turn off [the] shields", "v_power_toggle_shields", "shields_off")),
        g("Weapons on", "weapons on / turn on [the] weapons", "v_power_toggle_weapons", "weapons_on"),
        g("Weapons off", "weapons off / turn off [the] weapons", "v_power_toggle_weapons", "weapons_off"),
    ]);
    let g = ship("Power");
    all.extend([
        g("More engine power", "more power to engines", "v_engineering_assignment_engine_increase"),
        g("Less engine power", "less power to engines", "v_engineering_assignment_engine_decrease"),
        g("More shield power", "more power to shields", "v_engineering_assignment_shields_increase"),
        g("Less shield power", "less power to shields", "v_engineering_assignment_shields_decrease"),
        g("More weapon power", "more power to weapons", "v_engineering_assignment_weapons_increase"),
        g("Less weapon power", "less power to weapons", "v_engineering_assignment_weapons_decrease"),
    ]);

    let g = switch("Flight");
    all.extend([
        g("VTOL on", "vtol on / vertical mode", "v_vtol_toggle", "vtol_on"),
        g("VTOL off", "vtol off / horizontal mode", "v_vtol_toggle", "vtol_off"),
        g("Cruise on", "cruise control on / cruise mode", "v_ifcs_throttle_swap_mode", "cruise_on"),
        g("Cruise off", "cruise control off / cancel cruise", "v_ifcs_throttle_swap_mode", "cruise_off"),
        g("Decoupled", "decoupled mode / decouple", "v_ifcs_vector_decoupling_toggle", "decoupled"),
        g("Coupled", "coupled mode / flight assist on", "v_ifcs_vector_decoupling_toggle", "coupled"),
        g("Speed limiter on", "speed limiter on", "v_ifcs_speed_limiter_toggle", "limiter_on"),
        g("Speed limiter off", "speed limiter off", "v_ifcs_speed_limiter_toggle", "limiter_off"),
        g("Proximity assist on", "proximity assist on", "v_ifcs_proximity_assist_toggle", "prox_on"),
        g("Proximity assist off", "proximity assist off", "v_ifcs_proximity_assist_toggle", "prox_off"),
        c("Flight", "ship", "Land by itself", "automatic landing / land the ship", "v_autoland", HOLD, ""),
        c("Flight", "ship", "Docking", "request docking / docking mode", "v_toggle_docking_request", TAP, ""),
        c("Flight", "ship", "Raise speed limit", "raise speed limit / increase speed limit", "v_ifcs_speed_limiter_increment", TAP, ""),
        c("Flight", "ship", "Lower speed limit", "lower speed limit / decrease speed limit", "v_ifcs_speed_limiter_decrement", TAP, ""),
    ]);

    let g = switch("Ship");
    all.extend([
        g("Lock doors", "lock [the] doors", "v_toggle_all_doorlocks", "doors_locked"),
        g("Unlock doors", "unlock [the] doors", "v_toggle_all_doorlocks", "doors_unlocked"),
        g("Night vision on", "night vision on", "v_light_amplification_toggle", "night_on"),
        g("Night vision off", "night vision off", "v_light_amplification_toggle", "night_off"),
        c("Ship", "ship", "Change configuration", "change configuration / fold [the] wings", "v_transform_cycle", TAP, ""),
        c("Ship", "ship", "Radar ping", "radar ping / send a ping", "v_invoke_ping", HOLD, ""),
        c("Ship", "ship", "Change camera", "change camera / outside view", "v_view_cycle_fwd", TAP, ""),
        c("Ship", "ship", "Next screen", "next screen", "v_mfd_interact_cycle_forwards_short", TAP, ""),
        c("Ship", "ship", "Previous screen", "previous screen", "v_mfd_interact_cycle_backwards_short", TAP, ""),
        c("Ship", "ship", "Horn", "sound [the] horn", "v_horn", HOLD, ""),
    ]);

    let g = ship("Targets");
    all.extend([
        g("Next hostile", "next hostile / target hostile", "v_target_cycle_hostile_fwd"),
        g("Next attacker", "next attacker / target attacker", "v_target_cycle_attacker_fwd"),
        g("Next friendly", "next friendly / target friendly", "v_target_cycle_friendly_fwd"),
        g("Target ahead", "target ahead / target in front", "v_target_under_reticle"),
        g("Clear target", "clear target / drop target", "v_target_unlock"),
        g("Hail target", "hail target", "v_target_hail"),
        g("Next subsystem", "next subsystem / target subsystem", "v_target_cycle_subitem_fwd"),
        g("Main target", "main target / target the whole ship", "v_target_cycle_subitem_reset"),
        g("Pin one", "target one / pin one", "v_target_toggle_lock_index_1"),
        g("Pin two", "target two / pin two", "v_target_toggle_lock_index_2"),
        g("Pin three", "target three / pin three", "v_target_toggle_lock_index_3"),
        g("Clear pins", "clear all pins", "v_target_remove_all_pins"),
    ]);

    let g = ship("Weapons");
    all.extend([
        g("Guns", "guns mode / switch to guns", "v_toggle_guns_mode"),
        g("Missiles", "missile mode / switch to missiles", "v_toggle_missile_mode"),
        g("Next weapon group", "next weapon group", "v_weapon_preset_next"),
        g("Previous weapon group", "previous weapon group", "v_weapon_preset_prev"),
        g("Weapon group one", "weapon group one", "v_weapon_preset_guns0"),
        g("Weapon group two", "weapon group two", "v_weapon_preset_guns1"),
        g("Weapon group three", "weapon group three", "v_weapon_preset_guns2"),
        g("Gimbals", "switch gimbals / toggle gimbals", "v_weapon_gimbals_state_toggle"),
        g("Staggered fire", "staggered fire", "v_weapon_staggered_fire_toggle"),
        g("Next missile type", "next missile type", "v_weapon_cycle_missile_fwd"),
        g("Arm another missile", "arm another missile", "v_weapon_increase_max_missiles"),
        g("Reset missiles", "reset missiles", "v_weapon_reset_max_missiles"),
        risky(g("EMP", "electromagnetic pulse", "v_weapon_preset_emp")),
        g("Quantum jammer", "quantum jammer", "v_weapon_preset_qid_jammer"),
        g("Quantum snare", "quantum snare", "v_weapon_preset_qid_pulse"),
    ]);

    let g = ship("Defence");
    all.extend([
        g("Emergency decoys", "emergency decoys / panic", "v_weapon_countermeasure_decoy_launch_panic"),
        g("More decoys", "more decoys", "v_weapon_countermeasure_decoy_burst_increase"),
        g("Fewer decoys", "fewer decoys", "v_weapon_countermeasure_decoy_burst_decrease"),
        g("Front shields", "front shields / shields forward", "v_shield_raise_level_forward"),
        g("Rear shields", "rear shields / shields to the rear", "v_shield_raise_level_back"),
        g("Left shields", "left shields", "v_shield_raise_level_left"),
        g("Right shields", "right shields", "v_shield_raise_level_right"),
        g("Top shields", "top shields", "v_shield_raise_level_up"),
        g("Bottom shields", "bottom shields", "v_shield_raise_level_down"),
        g("Balance shields", "balance shields / reset shields", "v_shield_reset_level"),
    ]);

    let g = ship("Mining and salvage");
    all.extend([
        g("Mining mode", "mining mode", "v_toggle_mining_mode"),
        g("More laser power", "more laser power", "v_increase_mining_throttle"),
        g("Less laser power", "less laser power", "v_decrease_mining_throttle"),
        g("Change laser", "change laser / switch laser", "v_toggle_mining_laser_type"),
        g("Module one", "module one", "v_mining_use_consumable1"),
        g("Module two", "module two", "v_mining_use_consumable2"),
        g("Module three", "module three", "v_mining_use_consumable3"),
        g("Salvage mode", "salvage mode", "v_toggle_salvage_mode"),
        g("Left beam", "left beam", "v_salvage_toggle_fire_left"),
        g("Right beam", "right beam", "v_salvage_toggle_fire_right"),
        g("Fracture beam", "fracture beam", "v_salvage_toggle_fire_fracture"),
        g("Disintegrate", "disintegrate", "v_salvage_toggle_fire_disintegrate"),
        g("Wider beams", "wider beams", "v_salvage_increase_beam_spacing"),
        g("Closer beams", "closer beams", "v_salvage_decrease_beam_spacing"),
        g("Focus all beams", "focus all beams", "v_salvage_focus_all_heads"),
    ]);

    let g = ship("Turrets");
    all.extend([
        g("Next turret", "next turret", "turret_remote_cycle_next"),
        g("Previous turret", "previous turret", "turret_remote_cycle_prev"),
        g("Leave turret", "leave turret / exit turret", "turret_remote_exit"),
        g("Center turret", "center turret", "turret_recenter"),
        g("Turret gyro", "turret gyro / stabilize turret", "turret_gyromode"),
    ]);

    let foot = |name: &str, say: &str, action: &str, hold: u32| c("On foot", "foot", name, say, action, hold, "");
    all.extend([
        foot("Flashlight", "flashlight", "toggle_flashlight", TAP),
        foot("Reload", "reload", "reload", TAP),
        foot("Holster", "holster weapon / put it away", "holster", LONG),
        foot("Primary weapon", "primary weapon", "select_primary_pit", TAP),
        foot("Secondary weapon", "secondary weapon", "select_secondary_pit", TAP),
        foot("Sidearm", "draw pistol / side arm", "select_sidearm_pit", TAP),
        foot("Melee weapon", "draw knife", "select_meleeweapon_pit", TAP),
        foot("Gadget", "use gadget / multi tool", "select_gadget_pit", TAP),
        foot("Fire mode", "change fire mode", "weapon_change_firemode", TAP),
        foot("Lower weapon", "lower weapon", "toggle_lowered", TAP),
        foot("Helmet", "helmet", "toggleEquipHelmet", TAP),
        foot("Inventory", "open inventory / inventory", "pc_pit_inventory", TAP),
        foot("Crouch", "crouch / stand up", "crouch", TAP),
        foot("Lie down", "lie down", "prone", TAP),
        foot("Third person", "third person", "thirdperson", TAP),
        foot("Recall ship", "recall ship", "ship_recall", TAP),
    ]);

    let g = |name: &str, say: &str, action: &str| c("Anywhere", "", name, say, action, TAP, "");
    all.extend([
        g("Map", "open [the] map / star map", "v_starmap"),
        g("mobiGlas", "open my wrist / wrist display", "mobiglas"),
        g("Accept", "accept invitation / accept request", "notification_accept"),
        g("Decline", "decline invitation / decline request", "notification_decline"),
        g("Wipe visor", "wipe [the] visor / clean [the] visor", "visor_wipe"),
        g("Recenter head tracking", "recenter head tracking / center head tracking", "headtrack_recenter_device"),
        g("Recenter headset", "recenter [the] headset / center [the] headset", "hmd_recenter"),
        g("Read the refinery terminal", "read [the] terminal / read [the] refinery / read [the] order", crate::read_link::ACTION),
    ]);

    // the game's own actions (5.0, list 3): most have no keyboard key, so they need Game actions on
    let g = switch("Flight");
    all.extend([
        risky(g("Engage quantum", "engage quantum / quantum jump / engage quantum drive", "v_toggle_qdrive_engagement", "")),
        g("Quantum mode", "quantum mode", "v_set_quantum_mode", ""),
        g("Flight mode", "flight mode", "v_set_flight_mode", ""),
        g("Refuel mode", "refuel mode / refueling mode", "v_set_refuel_mode", ""),
        g("Next mode", "next mode", "v_operator_mode_cycle_forward", ""),
        g("Previous mode", "previous mode", "v_operator_mode_cycle_back", ""),
        g("G-safe on", "g safe on / g force safety on", "v_ifcs_gsafe_on", "gsafe_on"),
        g("G-safe off", "g safe off / g force safety off", "v_ifcs_gsafe_off", "gsafe_off"),
        g("Request loading area", "request [a] loading area", "v_atc_loading_area_request", ""),
        c("Flight", "ship", "Scan", "scan / run [a] scan", "v_scanning_trigger_scan", 1500, ""), // held, as the game wants
        g("Scan focus up", "scan focus up / narrow [the] scan", "v_inc_scan_focus_level", ""),
        g("Scan focus down", "scan focus down / widen [the] scan", "v_dec_scan_focus_level", ""),
    ]);
    let g = ship("Weapons");
    all.extend([
        g("Lock gimbals", "lock [the] gimbals", "v_weapon_gimbals_state_set_locked"),
        g("Free gimbals", "free [the] gimbals / unlock [the] gimbals", "v_weapon_gimbals_state_set_unlocked"),
        g("Staggered fire on", "staggered fire on", "v_weapon_staggered_fire_on"),
        g("Staggered fire off", "staggered fire off", "v_weapon_staggered_fire_off"),
        g("Lead pips", "lead pips / lead markers", "v_weapon_pip_set_lead"),
        g("Lag pips", "lag pips / lag markers", "v_weapon_pip_set_lag"),
    ]);
    let g = ship("Turrets");
    all.extend([
        g("Turret one", "turret one / enter turret one", "v_enter_remote_turret_1"),
        g("Turret two", "turret two / enter turret two", "v_enter_remote_turret_2"),
        g("Turret three", "turret three / enter turret three", "v_enter_remote_turret_3"),
    ]);
    let g = |name: &str, say: &str, action: &str| c("Emotes", "foot", name, say, action, TAP, "");
    all.extend([
        g("Wave", "wave / wave hello", "emote_wave"),
        g("Salute", "salute", "emote_salute"),
        g("Point", "point / point there", "emote_point"),
        g("Clap", "clap / applaud", "emote_clap"),
        g("Cheer", "cheer", "emote_cheer"),
        g("Dance", "dance", "emote_dance"),
        g("Sit", "sit down", "emote_sit"),
        g("Bow", "bow", "emote_bow"),
        g("Laugh", "laugh", "emote_laugh"),
        g("Agree", "agree / nod", "emote_agree"),
        g("Disagree", "disagree", "emote_disagree"),
        g("Greet", "greet / say hello", "emote_greet"),
    ]);
    all
}

/// The settings as the recogniser uses them.
pub struct Set {
    pub settings: Settings,
    wakes: Vec<String>,
    phrases: Vec<(String, usize)>,
}

impl Set {
    pub fn new(settings: Settings) -> Self {
        let wakes = settings.wakes();
        let phrases = settings.commands.iter().enumerate().filter(|(_, c)| !c.off).flat_map(|(i, c)| c.phrases().into_iter().map(move |p| (p, i))).collect();
        Set { settings, wakes, phrases }
    }

    fn find(&self, words: &str) -> Option<usize> {
        self.phrases.iter().find(|(p, _)| p == words).map(|(_, i)| *i)
    }

    /// What the recogniser may hear: the commands, with and without the wake word, and anything
    /// else as "[unk]". Phrases with words the model hasn't got are left out (it would drop the
    /// word and hear the rest as the command).
    fn grammar(&self, knows: impl Fn(&str) -> bool) -> String {
        let known = |p: &str| p.split(' ').all(&knows);
        let mut g: Vec<String> = self.wakes.iter().filter(|w| known(w)).cloned().collect();
        let wakes = g.clone();
        g.extend(["confirm", "cancel", "[unk]"].map(String::from));
        for (p, _) in self.phrases.iter().filter(|(p, _)| known(p)) {
            g.extend(wakes.iter().map(|w| format!("{w} {p}")));
            g.push(p.clone());
        }
        serde_json::to_string(&g).unwrap_or_default()
    }

    /// The command in the words after the wake phrase; all of them if there's no telling.
    ///
    /// A breath or a click before it, or after a pause, doesn't count. Words that run straight on do:
    /// "combat mode music is great" isn't a command. With people talking around you they're probably
    /// someone else's, so then a command of two words or more is taken out from among them, if it's
    /// heard clearly and follows the wake word at once.
    fn command_in<'a>(&self, w: &'a [Word]) -> &'a [Word] {
        let text = |w: &[Word]| w.iter().map(|x| x.word.as_str()).collect::<Vec<_>>().join(" ");
        let known = |w: &[Word]| !w.is_empty() && (self.find(&text(w)).is_some() || matches!(text(w).as_str(), "confirm" | "cancel"));
        const PAUSE: f64 = 0.15;
        let w = match w {
            [first, rest @ ..] if first.word == "[unk]" && !rest.is_empty() => rest,
            _ => w,
        };
        if known(w) {
            return w;
        }
        let cut = match w {
            [rest @ .., before, last] if last.word == "[unk]" && last.from - before.to >= PAUSE => rest.len() + 1,
            _ => w.len(),
        };
        if known(&w[..cut]) {
            return &w[..cut];
        }
        if self.settings.noisy {
            for from in 0..2.min(w.len()) {
                // the longest one there
                for to in (from + 2..=w.len()).rev() {
                    let part = &w[from..to];
                    if known(part) && part.iter().all(|x| x.conf >= 0.9) {
                        return part;
                    }
                }
            }
        }
        w
    }

    /// The words after the wake phrase, and how sure it is of the wake phrase.
    fn after_wake<'a>(&self, words: &'a [Word]) -> Option<(&'a [Word], f64)> {
        // the last one counts: "computer ... computer, gear down"; of two that fit, the longer
        let ends = self.wakes.iter().filter_map(|wake| {
            let w: Vec<&str> = wake.split(' ').collect();
            let i = (0..(words.len() + 1).saturating_sub(w.len())).rev().find(|&i| w.iter().zip(&words[i..]).all(|(a, b)| *a == b.word))?;
            Some((i + w.len(), w.len(), words[i..i + w.len()].iter().map(|x| x.conf).fold(1.0, f64::min)))
        });
        ends.max_by_key(|(end, len, _)| (*end, *len)).map(|(end, _, sure)| (&words[end..], sure))
    }
}

/// What a command comes to right now.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// would press this key, for this long
    Press(String, u32),
    /// the game's own action (5.0): this one, held this long if it can be held; and whether the
    /// command's key may stand in if the game doesn't take it (not for a switch in an unknown state)
    Game(String, u32, bool),
    /// the game says it's already so
    Already,
    /// the game doesn't say how it is now, and a press could do the opposite
    Unsure,
    Unbound,
    /// you're on foot, or you aren't: its key does something else there
    Elsewhere(&'static str),
    /// something Star-Panel does itself: nothing goes to the game
    Ours,
}

/// The game's own action that sets a state (5.0), for a command that presses a switch's key unless
/// it's so: (state, the switch's action, the action that sets it). It can't do the opposite, so it
/// needs no telemetry to say how things are now.
const SETS: &[(&str, &str, &str)] = &[
    ("gear_down", "v_toggle_landing_system", "v_deploy_landing_system"),
    ("gear_up", "v_toggle_landing_system", "v_retract_landing_system"),
    ("vtol_on", "v_vtol_toggle", "v_vtol_on"),
    ("vtol_off", "v_vtol_toggle", "v_vtol_off"),
    ("lights_on", "v_lights", "v_lights_on"),
    ("lights_off", "v_lights", "v_lights_off"),
    ("doors_open", "v_toggle_all_doors", "v_open_all_doors"),
    ("doors_closed", "v_toggle_all_doors", "v_close_all_doors"),
    ("doors_locked", "v_toggle_all_doorlocks", "v_lock_all_doors"),
    ("doors_unlocked", "v_toggle_all_doorlocks", "v_unlock_all_doors"),
    ("mode_nav", "v_master_mode_cycle_long", "v_master_mode_set_nav"),
    ("mode_scm", "v_master_mode_cycle_long", "v_master_mode_set_scm"),
    ("power_on", POWER, "v_power_set_on"),
    ("power_off", POWER, "v_power_set_off"),
    ("engines_on", "v_power_toggle_thrusters", "v_power_set_thrusters_on"),
    ("engines_off", "v_power_toggle_thrusters", "v_power_set_thrusters_off"),
    ("shields_on", "v_power_toggle_shields", "v_power_set_shields_on"),
    ("shields_off", "v_power_toggle_shields", "v_power_set_shields_off"),
    ("weapons_on", "v_power_toggle_weapons", "v_power_set_weapons_on"),
    ("weapons_off", "v_power_toggle_weapons", "v_power_set_weapons_off"),
    ("decoupled", "v_ifcs_vector_decoupling_toggle", "v_ifcs_vector_decoupling_on"),
    ("coupled", "v_ifcs_vector_decoupling_toggle", "v_ifcs_vector_decoupling_off"),
    ("limiter_on", "v_ifcs_speed_limiter_toggle", "v_ifcs_speed_limiter_on"),
    ("limiter_off", "v_ifcs_speed_limiter_toggle", "v_ifcs_speed_limiter_off"),
    ("prox_on", "v_ifcs_proximity_assist_toggle", "v_ifcs_proximity_assist_on"),
    ("prox_off", "v_ifcs_proximity_assist_toggle", "v_ifcs_proximity_assist_off"),
    ("night_on", "v_light_amplification_toggle", "v_light_amplification_on"),
    ("night_off", "v_light_amplification_toggle", "v_light_amplification_off"),
];

/// `offers`: does the game offer this action itself now (Game Telemetry Actions)?
pub fn judge(cmd: &Command, live: &Value, bindings: &mut Bindings, offers: &dyn Fn(&str) -> bool) -> Verdict {
    if cmd.action == crate::read_link::ACTION {
        return Verdict::Ours;
    }
    let v = live.pointer("/sections/vehicle").filter(|s| s["stale"].as_bool() == Some(false)).map(|s| &s["data"]["state"]);
    let at = |p: &str| v.and_then(|v| v.pointer(p));
    // 1 on foot, 2 floating, 3 seated
    let seated = live.pointer("/sections/actor").filter(|s| s["stale"].as_bool() == Some(false)).and_then(|s| s.pointer("/data/state/locomotion")?.as_i64()).filter(|l| (1..=3).contains(l)).map(|l| l == 3);
    match (cmd.place.as_str(), seated) {
        ("ship", Some(false)) => return Verdict::Elsewhere("you aren't in a seat"),
        ("foot", Some(true)) => return Verdict::Elsewhere("you're in a seat"),
        _ => {}
    }
    let already = STATES.iter().find(|(id, ..)| *id == cmd.unless).and_then(|(_, _, p, so)| {
        let x = at(p)?;
        Some(so.contains(&x.as_i64().or(x.as_bool().map(i64::from))?))
    });
    if already == Some(true) {
        return Verdict::Already;
    }
    // the action that sets it, where the game has one: no guess about how it is now (a called ship on
    // standby already counts as on for the game, so there it's the switch)
    let standby = cmd.action == POWER && at("/power/standby") == Some(&Value::Bool(true));
    if let Some(set) = SETS.iter().filter(|_| !standby).find(|(s, a, set)| *s == cmd.unless && *a == cmd.action && offers(set)) {
        return Verdict::Game(set.2.to_string(), cmd.hold, already == Some(false));
    }
    if already.is_none() && SWITCHES.contains(&cmd.action.as_str()) && !cmd.unless.is_empty() {
        return Verdict::Unsure;
    }
    if offers(&cmd.action) {
        return Verdict::Game(cmd.action.clone(), cmd.hold, true);
    }
    match bindings.combo(&cmd.action).and_then(|_| bindings.keyboard(&cmd.action)) {
        Some(k) => Verdict::Press(k, cmd.hold),
        None => Verdict::Unbound,
    }
}

/// "Flight ready" does what the deck's key does: the game's own Flight Ready where that has a key, else two
/// steps, the power, and the engines once the ship reports it.
fn is_ready(c: &Command) -> bool {
    c.name == "Flight ready" && c.action == POWER && c.unless == "power_on"
}

#[derive(Default)]
pub struct Follow {
    /// it turned the power on (the command, when): the engines are still to start
    next: Option<(Command, Instant)>,
    /// the switch it pressed last: the game reports the change a moment later
    sent: Option<(String, Instant)>,
}

impl Follow {
    /// What a spoken command does now: itself, or for "flight ready" its next step. None = that step
    /// was pressed a moment ago; again would undo it. `own` = the game's own can be pressed.
    pub fn said(&mut self, c: &Command, live: &Value, own: bool) -> Option<Command> {
        let step = Self::step(c, live, own);
        if is_ready(c) && self.sent.as_ref().is_some_and(|(a, at)| too_soon(a, *at, &step.action)) {
            return None;
        }
        if c.action.starts_with("v_power_") {
            self.next = None; // you are switching things yourself
        }
        Some(step)
    }

    fn step(c: &Command, live: &Value, own: bool) -> Command {
        match startup(live).filter(|_| is_ready(c)) {
            Some(Startup::Off | Startup::Standby) if own => Command { action: FLIGHT_READY.into(), ..c.clone() },
            Some(Startup::Plant) => Command { action: ENGINES.into(), unless: "engines_on".into(), ..c.clone() },
            _ => c.clone(),
        }
    }

    /// `step` of the command went to the game. True = the engines will follow.
    pub fn went(&mut self, c: &Command, step: &Command, live: &Value) -> bool {
        if !is_ready(c) {
            return false;
        }
        self.sent = Some((step.action.clone(), Instant::now()));
        let more = step.action == POWER && matches!(startup(live), Some(Startup::Off | Startup::Standby));
        self.next = more.then(|| (c.clone(), Instant::now()));
        more
    }

    pub fn waiting(&self) -> bool {
        self.next.is_some()
    }

    /// The engines' step, once, when the ship reports its power. Dropped when they already run, you
    /// leave the ship, or it takes too long.
    pub fn due(&mut self, live: &Value) -> Option<Command> {
        let (c, at) = self.next.as_ref()?;
        let now = startup(live);
        if at.elapsed() <= ENGINES_FOLLOW && matches!(now, Some(Startup::Off | Startup::Standby)) {
            return None;
        }
        let step = (at.elapsed() <= ENGINES_FOLLOW && now == Some(Startup::Plant)).then(|| Self::step(c, live, false));
        self.next = None;
        if let Some(s) = &step {
            self.sent = Some((s.action.clone(), Instant::now()));
        }
        step
    }
}

// ---------------------------------------------------------------- what the words mean

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// heard the wake word: a command may follow
    Woke,
    /// this command, with how sure the recogniser is
    Command(usize, f64),
    /// a risky command: waiting for "confirm"
    Confirm(usize),
    Cancelled,
    /// awake, but what followed wasn't a command (or too unclear)
    Unknown(String),
    /// awake, and nothing followed
    Nothing,
}

#[derive(Clone, Debug)]
pub struct Word {
    pub word: String,
    pub conf: f64,
    /// when it was said, in seconds of sound
    pub from: f64,
    pub to: f64,
}

pub struct Brain {
    set: Arc<Set>,
    awake_until: Option<f64>,
    confirm: Option<(usize, f64)>,
    /// when the words being spoken now began
    began: Option<f64>,
    /// the wake word in these words has been announced
    told: bool,
}

impl Brain {
    pub fn new(set: Arc<Set>) -> Self {
        Brain { set, awake_until: None, confirm: None, began: None, told: false }
    }

    pub fn awake(&self) -> bool {
        self.awake_until.is_some() || self.confirm.is_some()
    }

    /// Is it waiting for "confirm"?
    pub fn asking(&self) -> bool {
        self.confirm.is_some()
    }

    /// Words so far, while someone is speaking.
    pub fn partial(&mut self, text: &str, now: f64, wake_on: bool) -> Option<Event> {
        if text.is_empty() {
            return None;
        }
        self.began.get_or_insert(now);
        if wake_on && !self.told && self.set.wakes.iter().any(|w| format!(" {text} ").contains(&format!(" {w} "))) {
            self.told = true;
            return Some(Event::Woke);
        }
        None
    }

    /// Is this a whole command that will be acted on, so there's no need to wait for the pause?
    pub fn complete(&self, text: &str) -> bool {
        let rest = match self.set.wakes.iter().filter_map(|w| text.rfind(w.as_str()).map(|i| i + w.len())).max() {
            Some(end) => &text[end..],
            None if self.awake() => text,
            None => return false,
        };
        let rest = rest.trim();
        let longer = || self.set.phrases.iter().any(|(p, _)| p.len() > rest.len() && p.starts_with(rest) && p.as_bytes()[rest.len()] == b' ');
        (self.set.find(rest).is_some() && !longer()) || (self.confirm.is_some() && matches!(rest, "confirm" | "cancel"))
    }

    /// The words of a finished sentence. `held` = push-to-talk: no wake word needed.
    pub fn said(&mut self, words: &[Word], now: f64, held: bool, wake_on: bool) -> Vec<Event> {
        let began = self.began.take().unwrap_or(now);
        let told = std::mem::take(&mut self.told);
        if words.is_empty() {
            return Vec::new();
        }
        let woken = self.set.after_wake(words).filter(|(_, sure)| wake_on && *sure >= SURE_WAKE);
        let in_time = |until: Option<f64>| until.is_some_and(|t| began <= t);
        let pending = self.confirm.filter(|(_, t)| began <= *t).map(|(i, _)| i);
        let rest = match woken {
            Some((rest, _)) => rest,
            None if held || in_time(self.awake_until) || pending.is_some() => words,
            None => return if told { vec![Event::Nothing] } else { Vec::new() },
        };
        self.awake_until = None;
        // a stray noise at either end doesn't spoil a command
        let rest = self.set.command_in(rest);
        let text = rest.iter().map(|w| w.word.as_str()).collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            self.awake_until = Some(now + WAIT);
            return if told { Vec::new() } else { vec![Event::Woke] };
        }
        let sure = rest.iter().map(|w| w.conf).sum::<f64>() / rest.len() as f64;
        self.confirm = None;
        if let Some(i) = pending {
            match text.as_str() {
                "confirm" if sure >= self.set.settings.sure.min(SURE_WAKE) => return vec![Event::Command(i, sure)],
                "cancel" => return vec![Event::Cancelled],
                _ => {}
            }
        }
        match self.set.find(&text).filter(|_| sure >= self.set.settings.sure) {
            Some(i) if self.set.settings.commands[i].confirm => {
                self.confirm = Some((i, now + CONFIRM));
                vec![Event::Confirm(i)]
            }
            Some(i) => vec![Event::Command(i, sure)],
            None if pending.is_some() && woken.is_none() => vec![Event::Cancelled],
            None => vec![Event::Unknown(text.replace("[unk]", "…"))],
        }
    }

    /// Time goes by: has the wait for a command run out?
    pub fn tick(&mut self, now: f64) -> Option<Event> {
        if self.began.is_some() {
            return None; // speaking: let them finish
        }
        if self.confirm.is_some_and(|(_, t)| now > t) {
            self.confirm = None;
            return Some(Event::Cancelled);
        }
        if self.awake_until.is_some_and(|t| now > t) {
            self.awake_until = None;
            return Some(Event::Nothing);
        }
        None
    }
}

fn trim_unknown(mut w: &[Word]) -> &[Word] {
    let unk = |x: Option<&Word>| x.is_some_and(|x| x.word == "[unk]");
    if w.len() > 1 && unk(w.first()) {
        w = &w[1..];
    }
    if w.len() > 1 && unk(w.last()) {
        w = &w[..w.len() - 1];
    }
    w
}

// ---------------------------------------------------------------- pressing the key

/// May a spoken command press a key now? Keys go to whatever window is in front, so it has to be
/// the game. `front` = whether it is; None when the desktop doesn't say.
pub fn may_press(on: bool, running: bool, front: Option<bool>) -> Result<(), &'static str> {
    match (on, running, front) {
        (false, ..) => Err("pressing keys is off"),
        (_, false, _) => Err("Star Citizen isn't running"),
        (_, _, Some(false)) => Err("Star Citizen isn't the window in front"),
        _ => Ok(()),
    }
}

/// Is the game the window in front? None if that can't be told: a window that runs on Wayland itself
/// is in front, which may be the game or any other.
#[cfg(unix)]
pub fn game_in_front() -> Option<bool> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, Window};
    let (x, screen) = x11rb::connect(None).ok()?;
    let root = x.setup().roots.get(screen)?.root;
    let atom = |n: &str| Some(x.intern_atom(false, n.as_bytes()).ok()?.reply().ok()?.atom);
    let windows = |n: &str| -> Option<Vec<Window>> { Some(x.get_property(false, root, atom(n)?, AtomEnum::WINDOW, 0, 1024).ok()?.reply().ok()?.value32()?.collect()) };
    let name = atom("_NET_WM_NAME")?;
    let text = |w: Window, p: u32| -> String {
        let got = x.get_property(false, w, p, AtomEnum::ANY, 0, 256).ok().and_then(|c| c.reply().ok());
        got.map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default()
    };
    let game = |w: Window| w != 0 && is_game(&text(w, AtomEnum::WM_CLASS.into()), &text(w, name));
    let all = windows("_NET_CLIENT_LIST").unwrap_or_default();
    let active = windows("_NET_ACTIVE_WINDOW").unwrap_or_default().first().copied().filter(|w| all.contains(w));
    front_of(active.map(game), all.iter().any(|w| game(*w)))
}

#[cfg(windows)]
pub fn game_in_front() -> Option<bool> {
    Some(crate::win::front_process() == crate::find_game().map(|g| g.pid))
}

/// `active` = whether the X11 window in front is the game (None: no X11 window is in front), `there` =
/// whether the game is among the X11 windows at all.
#[cfg_attr(windows, allow(dead_code))]
fn front_of(active: Option<bool>, there: bool) -> Option<bool> {
    active.or(there.then_some(false))
}

/// The game's window, by its class and title (not its launcher's).
#[cfg_attr(windows, allow(dead_code))]
fn is_game(class: &str, title: &str) -> bool {
    let class = class.to_lowercase();
    !class.contains("launcher") && (class.split('\0').any(|c| c == "starcitizen.exe") || title.trim() == "Star Citizen")
}

// ---------------------------------------------------------------- the deck keys

/// The deck's Talk and Listen keys (the plugin, a program of its own) and the voice window talk over
/// this port on this PC only. It carries "talk", "quiet", "listen" and "?", and the state back.
const LINK: &str = if cfg!(test) { "127.0.0.1:29443" } else { "127.0.0.1:29442" };
/// A Talk key that isn't heard from for this long counts as let go.
pub const TALK_LOST: std::time::Duration = std::time::Duration::from_millis(1000);

/// The voice window's end.
pub fn link_open() -> std::io::Result<std::net::UdpSocket> {
    std::net::UdpSocket::bind(LINK)
}

/// The plugin's end.
#[derive(Default)]
pub struct Link {
    sock: Option<std::net::UdpSocket>,
    state: Value,
    at: Option<std::time::Instant>,
    /// Talk keys held down
    held: std::collections::HashSet<String>,
}

impl Link {
    fn send(&mut self, what: &str) {
        if self.sock.is_none() {
            let s = std::net::UdpSocket::bind("127.0.0.1:0").ok();
            self.sock = s.filter(|s| s.set_nonblocking(true).is_ok() && s.connect(LINK).is_ok());
        }
        if let Some(s) = &self.sock {
            let _ = s.send(what.as_bytes());
        }
    }

    /// A Talk key went down or came up (or went away).
    pub fn talk(&mut self, key: &str, down: bool) {
        let was = !self.held.is_empty();
        if down { self.held.insert(key.into()) } else { self.held.remove(key) };
        if was != self.held.is_empty() {
            return;
        }
        self.send(if down { "talk" } else { "quiet" });
    }

    pub fn listen(&mut self) {
        self.send("listen");
    }

    /// Ask how things are and take the last answer. Null = the voice window isn't open.
    pub fn poll(&mut self) -> Value {
        self.send(if self.held.is_empty() { "?" } else { "talk" }); // (still held)
        let mut b = [0u8; 1024];
        while let Some(Ok(n)) = self.sock.as_ref().map(|s| s.recv(&mut b)) {
            if let Ok(v) = serde_json::from_slice(&b[..n]) {
                (self.state, self.at) = (v, Some(std::time::Instant::now()));
            }
        }
        if self.at.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(1500)) { self.state.clone() } else { Value::Null }
    }
}

// ---------------------------------------------------------------- training

/// One time you said a phrase while training.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    /// what the engine makes of it when any words will do
    pub heard: String,
    /// the commands as they are already understand it
    pub right: bool,
    pub sure: f64,
}

/// What to learn from the takes for a command (None = the wake word): the ways the engine hears
/// you that it doesn't understand yet. The second list is what can't be used, and why.
pub fn learn(settings: &Settings, target: Option<usize>, takes: &[Take]) -> (Vec<String>, Vec<String>) {
    let (mut new, mut not) = (Vec::new(), Vec::new());
    let wakes = settings.wakes();
    for t in takes.iter().filter(|t| !(t.right && t.sure >= settings.sure)) {
        // a command is trained without the wake word; said anyway, it doesn't count
        let h = if target.is_some() && !wakes.contains(&tidy(&t.heard)) { without_wake(&wakes, &tidy(&t.heard)) } else { tidy(&t.heard) };
        let taken = settings.commands.iter().enumerate().find(|(i, c)| Some(*i) != target && !c.off && c.phrases().contains(&h)).map(|(_, c)| c.name.clone());
        let mine = match target {
            Some(i) => settings.commands[i].phrases().contains(&h),
            None => wakes.contains(&h),
        };
        if mine || new.contains(&h) || h.is_empty() {
            continue;
        }
        if let Some(n) = taken {
            not.push(format!("\"{h}\" already means {n}"));
        } else if target.is_some() && wakes.contains(&h) || matches!(h.as_str(), "confirm" | "cancel") {
            not.push(format!("\"{h}\" has a meaning of its own"));
        } else if !h.contains(' ') && h.len() < 6 {
            not.push(format!("\"{h}\" is too short to be safe"));
        } else {
            new.push(h);
        }
    }
    (new, not)
}

/// How sure the engine must be, from how sure it was of you: a little under your least certain
/// good take, within limits that still keep near misses out.
pub fn cut_off(takes: &[Take]) -> Option<f64> {
    let good: Vec<f64> = takes.iter().filter(|t| t.right).map(|t| t.sure).collect();
    (good.len() >= 5).then(|| (good.iter().copied().fold(1.0, f64::min) - 0.05).clamp(0.6, 0.9))
}

// ---------------------------------------------------------------- the engine

type New = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type New2 = unsafe extern "C" fn(*mut c_void, f32) -> *mut c_void;
type NewGrm = unsafe extern "C" fn(*mut c_void, f32, *const c_char) -> *mut c_void;
type Feed = unsafe extern "C" fn(*mut c_void, *const c_short, c_int) -> c_int;
type Text = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type Do = unsafe extern "C" fn(*mut c_void);
type SetWords = unsafe extern "C" fn(*mut c_void, c_int);
type Level = unsafe extern "C" fn(c_int);
type Find = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;

/// Where the engine and its model are kept.
pub fn folder() -> PathBuf {
    crate::dirs::data().join("voice")
}

#[cfg(windows)]
pub const LIBRARY: &str = "libvosk.dll";
#[cfg(not(windows))]
pub const LIBRARY: &str = "libvosk.so";

/// The folders in here with this file in them: the smallest model first.
fn inside(dir: &Path, has: &str) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join(has).exists()).collect();
    all.sort_by_key(|p| std::fs::metadata(p.join(has)).map(|m| m.len()).unwrap_or(0));
    all
}

pub const MODEL: &str = "am/final.mdl";

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Is everything there that voice control needs?
pub fn installed() -> bool {
    !inside(&folder(), LIBRARY).is_empty() && !inside(&folder(), MODEL).is_empty()
}

/// The speech models there are, smallest first.
pub fn models() -> Vec<String> {
    inside(&folder(), MODEL).iter().map(|p| name_of(p)).collect()
}

#[cfg_attr(not(windows), allow(dead_code))] // the Windows microphone; on Linux pw-record does this
/// Any rate and number of channels to 16 kHz mono: the channels averaged, then each output sample
/// the average of the input samples it covers (enough of a low-pass for speech).
pub struct Downsample {
    channels: usize,
    step: f64,
    /// how far into the current output sample, in input samples
    pos: f64,
    sum: f32,
    n: u32,
    /// a frame split between two blocks: its sum so far, and how many channels it has
    frame: (f32, usize),
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Downsample {
    pub fn new(rate: u32, channels: usize) -> Self {
        Downsample { channels: channels.max(1), step: rate as f64 / crate::voice::RATE as f64, pos: 0.0, sum: 0.0, n: 0, frame: (0.0, 0) }
    }

    /// Interleaved samples (-1..1) in, 16-bit little-endian mono out.
    pub fn take(&mut self, samples: impl Iterator<Item = f32>) -> Vec<u8> {
        let mut out = Vec::new();
        let (mut frame, mut k) = self.frame;
        for s in samples {
            frame += s;
            k += 1;
            if k < self.channels {
                continue;
            }
            self.sum += frame / self.channels as f32;
            self.n += 1;
            (frame, k) = (0.0, 0);
            self.pos += 1.0;
            if self.pos >= self.step {
                self.pos -= self.step;
                let v = (self.sum / self.n as f32).clamp(-1.0, 1.0);
                out.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
                (self.sum, self.n) = (0.0, 0);
            }
        }
        self.frame = (frame, k);
        out
    }
}

/// The engine's library. On Windows the libraries it needs are beside it, where Windows only looks
/// when told to.
unsafe fn load(path: &Path) -> Result<libloading::Library, libloading::Error> {
    #[cfg(windows)]
    {
        use libloading::os::windows::{Library, LOAD_WITH_ALTERED_SEARCH_PATH};
        unsafe { Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH).map(Into::into) }
    }
    #[cfg(not(windows))]
    unsafe {
        libloading::Library::new(path)
    }
}

/// The engine on a stream of 16 kHz mono sound.
pub struct Ears {
    lib: libloading::Library,
    model: *mut c_void,
    rec: *mut c_void,
    grammar: CString,
    /// hears any words at all: for training
    free: *mut c_void,
    pub brain: Brain,
    pub wake_on: bool,
    held: bool,
    part: Vec<Word>,
    samples: u64,
    last: (String, f64),
}

// used by one thread at a time (the engine asks for no more)
unsafe impl Send for Ears {}

impl Ears {
    pub fn open(dir: &Path, set: Arc<Set>) -> Result<Self, String> {
        let lib = inside(dir, LIBRARY).pop().ok_or("the speech engine isn't installed")?.join(LIBRARY);
        let models = inside(dir, MODEL);
        let model = models.iter().find(|p| name_of(p) == set.settings.model).or(models.first()).ok_or("the speech model isn't installed")?;
        let path = CString::new(model.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        unsafe {
            let lib = load(&lib).map_err(|e| format!("the speech engine doesn't load: {e}"))?;
            let quiet = *lib.get::<Level>(b"vosk_set_log_level").map_err(|e| e.to_string())?;
            quiet(-1);
            let new = *lib.get::<New>(b"vosk_model_new").map_err(|e| e.to_string())?;
            let model = new(path.as_ptr());
            if model.is_null() {
                return Err("the speech model doesn't load".into());
            }
            let mut e = Ears { lib, model, rec: std::ptr::null_mut(), grammar: Default::default(), free: std::ptr::null_mut(), brain: Brain::new(Arc::clone(&set)), wake_on: true, held: false, part: Vec::new(), samples: 0, last: Default::default() };
            e.set(set)?;
            Ok(e)
        }
    }

    fn f<T: Copy>(&self, name: &str) -> T {
        // every name is one of Vosk's: a missing one means a broken download
        unsafe { *self.lib.get::<T>(name.as_bytes()).unwrap_or_else(|_| panic!("speech engine: no {name}")) }
    }

    /// Use these commands from now on.
    pub fn set(&mut self, set: Arc<Set>) -> Result<(), String> {
        self.grammar = CString::new(set.grammar(|w| self.knows(w))).map_err(|e| e.to_string())?;
        self.fresh()?;
        self.brain = Brain::new(set);
        self.last = Default::default();
        Ok(())
    }

    /// A recogniser that hasn't heard anything yet. Vosk goes on adapting to what it has heard, and
    /// with voices in the background that soon costs it a third of the commands (measured).
    fn fresh(&mut self) -> Result<(), String> {
        unsafe {
            let rec = self.f::<NewGrm>("vosk_recognizer_new_grm")(self.model, RATE as f32, self.grammar.as_ptr());
            if rec.is_null() {
                return Err("the speech engine didn't start".into());
            }
            self.f::<SetWords>("vosk_recognizer_set_words")(rec, 1);
            if !self.rec.is_null() {
                self.f::<Do>("vosk_recognizer_free")(self.rec);
            }
            self.rec = rec;
        }
        Ok(())
    }

    /// Does the model know this word?
    pub fn knows(&self, word: &str) -> bool {
        CString::new(word).is_ok_and(|w| unsafe { self.f::<Find>("vosk_model_find_word")(self.model, w.as_ptr()) } >= 0)
    }

    fn now(&self) -> f64 {
        self.samples as f64 / RATE as f64
    }

    fn text(&self, rec: *mut c_void, call: &str) -> Value {
        unsafe {
            let s = self.f::<Text>(call)(rec);
            if s.is_null() { Value::Null } else { serde_json::from_slice(CStr::from_ptr(s).to_bytes()).unwrap_or_default() }
        }
    }

    fn words(&self, rec: *mut c_void, call: &str) -> Vec<Word> {
        self.text(rec, call)["result"]
            .as_array()
            .map(|a| a.iter().map(|w| Word { word: w["word"].as_str().unwrap_or("").into(), conf: w["conf"].as_f64().unwrap_or(0.0), from: w["start"].as_f64().unwrap_or(0.0), to: w["end"].as_f64().unwrap_or(0.0) }).collect())
            .unwrap_or_default()
    }

    /// Training: the next piece of sound. Gives back a take when you've finished saying something.
    pub fn train(&mut self, sound: &[i16], target: Option<usize>) -> Option<Take> {
        if self.free.is_null() {
            let rec = unsafe { self.f::<New2>("vosk_recognizer_new")(self.model, RATE as f32) };
            if rec.is_null() {
                return None;
            }
            self.free = rec;
        }
        self.samples += sound.len() as u64;
        let feed = self.f::<Feed>("vosk_recognizer_accept_waveform_s");
        let ended = unsafe {
            // both hear it; the one that hears anything says when you've finished
            if feed(self.rec, sound.as_ptr(), sound.len() as c_int) > 0 {
                self.part.extend(self.words(self.rec, "vosk_recognizer_result"));
            }
            feed(self.free, sound.as_ptr(), sound.len() as c_int) > 0
        };
        if !ended {
            return None;
        }
        let free = self.text(self.free, "vosk_recognizer_result")["text"].as_str().unwrap_or("").to_string();
        self.part.extend(self.words(self.rec, "vosk_recognizer_final_result"));
        let words = std::mem::take(&mut self.part);
        // what silence and breathing come out as
        if matches!(free.as_str(), "" | "the" | "huh" | "oh" | "a" | "ah" | "hmm" | "uh" | "um") {
            return None;
        }
        let set = &self.brain.set;
        let words = match set.after_wake(&words) {
            Some((rest, _)) if target.is_some() && !rest.is_empty() => rest,
            _ => &words,
        };
        let words = trim_unknown(words);
        let text = words.iter().map(|w| w.word.as_str()).collect::<Vec<_>>().join(" ");
        let sure = words.iter().map(|w| w.conf).sum::<f64>() / words.len().max(1) as f64;
        let right = match target {
            Some(i) => set.find(&text) == Some(i),
            None => set.wakes.contains(&text),
        };
        let heard = if target.is_some() && !set.wakes.contains(&free) { without_wake(&set.wakes, &free) } else { free };
        Some(Take { heard, right, sure })
    }

    /// The microphone was closed for this long.
    pub fn skip(&mut self, time: std::time::Duration) {
        self.samples += (time.as_secs_f64() * RATE as f64) as u64;
    }

    /// Forget anything half heard.
    pub fn clear(&mut self) {
        let reset = self.f::<Do>("vosk_recognizer_reset");
        for r in [self.rec, self.free].into_iter().filter(|r| !r.is_null()) {
            unsafe { reset(r) };
        }
        self.part.clear();
        self.held = false;
        self.brain = Brain::new(Arc::clone(&self.brain.set));
        self.last = Default::default();
    }

    /// A finished sentence, handed to the brain.
    fn finish(&mut self, call: &str) -> Vec<Event> {
        let words = self.words(self.rec, call);
        // SC_VOICE_WORDS=1: what the engine hands over, for tuning
        if std::env::var_os("SC_VOICE_WORDS").is_some() && !words.is_empty() {
            eprintln!("{}", words.iter().map(|w| format!("{}:{:.2}@{:.2}-{:.2}", w.word, w.conf, w.from, w.to)).collect::<Vec<_>>().join(" "));
        }
        self.last = Default::default();
        let now = self.now();
        let out = self.brain.said(&words, now, self.held, self.wake_on);
        if !words.is_empty() {
            let _ = self.fresh(); // (if that fails the old one stays)
        }
        out
    }

    /// The next piece of sound (about a tenth of a second).
    pub fn hear(&mut self, sound: &[i16]) -> Vec<Event> {
        self.samples += sound.len() as u64;
        let ended = unsafe { self.f::<Feed>("vosk_recognizer_accept_waveform_s")(self.rec, sound.as_ptr(), sound.len() as c_int) } > 0;
        if ended {
            return self.finish("vosk_recognizer_result");
        }
        let now = self.now();
        let text = self.text(self.rec, "vosk_recognizer_partial_result")["partial"].as_str().unwrap_or("").to_string();
        let mut out: Vec<Event> = self.brain.partial(&text, now, self.wake_on).into_iter().collect();
        if text != self.last.0 {
            self.last = (text, now);
        } else if !self.held && now - self.last.1 >= SETTLED && self.brain.complete(&text) {
            out.extend(self.finish("vosk_recognizer_final_result"));
        }
        out.extend(self.brain.tick(now));
        out
    }

    /// Push-to-talk pressed or let go.
    pub fn hold(&mut self, down: bool) -> Vec<Event> {
        if down == self.held {
            return Vec::new();
        }
        if down {
            unsafe { self.f::<Do>("vosk_recognizer_reset")(self.rec) };
            (self.brain.began, self.brain.told, self.last) = (None, false, Default::default());
            self.held = true;
            return Vec::new();
        }
        let out = self.finish("vosk_recognizer_final_result");
        self.held = false;
        // a key held with nothing said isn't the wake word
        if self.brain.awake_until.take().is_some() || out.is_empty() { vec![Event::Nothing] } else { out }
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        unsafe {
            for r in [self.rec, self.free].into_iter().filter(|r| !r.is_null()) {
                self.f::<Do>("vosk_recognizer_free")(r);
            }
            self.f::<Do>("vosk_model_free")(self.model);
        }
    }
}

/// `--voice-list`: every built-in command: heading, name, action, ways to say it.
pub fn print_list() {
    for c in built_in() {
        println!("{}\t{}\t{}\t{}", c.group, c.name, c.action, c.say.iter().flat_map(|s| spoken(s)).collect::<Vec<_>>().join(" / "));
    }
}

/// `--voice-test <16 kHz mono wav>...`: what it makes of recorded speech, and how hard it works.
pub fn test_files(files: &[String], wake: Option<String>, held: bool, train: bool) -> Result<(), String> {
    let mut settings = Settings::load();
    if let Some(w) = wake {
        settings.wake = w;
    }
    if let Ok(m) = std::env::var("SC_VOICE_MODEL") {
        settings.model = m;
    }
    let set = Arc::new(Set::new(settings));
    let mut ears = Ears::open(&folder(), Arc::clone(&set))?;
    for (_, p, _) in set.settings.problems(|w| ears.knows(w)) {
        println!("{p}");
    }
    for f in files {
        let b = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let mut s: Vec<i16> = b.get(44..).unwrap_or(&[]).chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let spoken = s.len() as f64 / RATE as f64;
        s.extend(std::iter::repeat_n(0, RATE as usize * 8));
        ears.clear();
        ears.samples = 0;
        if train {
            for c in s.chunks(1600) {
                if let Some(t) = ears.train(c, None) {
                    println!("{}\theard \"{}\", {:.0}% sure", Path::new(f).file_stem().unwrap_or_default().to_string_lossy(), t.heard, t.sure * 100.0);
                }
            }
            continue;
        }
        let t = std::time::Instant::now();
        let mut got = Vec::new();
        if held {
            ears.hold(true);
        }
        for c in s.chunks(1600) {
            if held && ears.now() >= spoken + 0.2 {
                got.extend(ears.hold(false).into_iter().map(|e| (ears.now(), e)));
                break;
            }
            let e = ears.hear(c);
            got.extend(e.into_iter().map(|e| (ears.now(), e)));
        }
        let load = t.elapsed().as_secs_f64() / ears.now() * 100.0;
        let told: Vec<String> = got
            .iter()
            .map(|(at, e)| match e {
                Event::Command(i, sure) => format!("{} ({:.0}%) {:+.1}s", set.settings.commands[*i].name, sure * 100.0, at - spoken),
                Event::Confirm(i) => format!("{}? confirm", set.settings.commands[*i].name),
                e => format!("{e:?}"),
            })
            .collect();
        // SC_VOICE_TIMES=1: when, for long recordings with many commands
        if std::env::var_os("SC_VOICE_TIMES").is_some() {
            for (at, e) in &got {
                let what = match e {
                    Event::Command(i, _) | Event::Confirm(i) => set.settings.commands[*i].name.clone(),
                    e => format!("{e:?}"),
                };
                println!("@{at:.1}\t{what}");
            }
        }
        println!("{}\t{}\t[{load:.1}% of a core]", Path::new(f).file_stem().unwrap_or_default().to_string_lossy(), told.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn microphones_of_any_rate_become_16_khz_mono() {
        for (rate, ch) in [(48_000, 2), (44_100, 1), (16_000, 1), (96_000, 4)] {
            let mut d = Downsample::new(rate, ch);
            // one second of a 440 Hz tone at half strength, the same in every channel, in uneven blocks
            let tone: Vec<f32> = (0..rate).flat_map(|i| std::iter::repeat_n((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5, ch)).collect();
            let out: Vec<u8> = tone.chunks(441 * ch + 7).flat_map(|b| d.take(b.iter().copied())).collect();
            let s: Vec<i16> = out.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            assert!((s.len() as i32 - RATE as i32).abs() <= 1, "{rate} Hz x{ch}: {} samples", s.len());
            let rms = (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
            assert!((rms / (0.5 * 32767.0 / 2f64.sqrt()) - 1.0).abs() < 0.05, "{rate} Hz x{ch}: level {rms}");
        }
        assert_eq!(Downsample::new(48_000, 1).take([2.0f32; 2].into_iter()).len(), 0, "a part of a sample waits for the rest");
        let loud: Vec<u8> = Downsample::new(16_000, 1).take([2.0f32].into_iter());
        assert_eq!(i16::from_le_bytes([loud[0], loud[1]]), 32767, "too loud is held at full scale");
    }

    use super::*;
    use serde_json::json;

    fn words(s: &str) -> Vec<Word> {
        s.split_whitespace().enumerate().map(|(i, w)| Word { word: w.into(), conf: 1.0, from: i as f64 * 0.3, to: i as f64 * 0.3 + 0.3 }).collect()
    }
    fn brain() -> Brain {
        Brain::new(Arc::new(Set::new(Settings::default())))
    }
    fn index(name: &str) -> usize {
        built_in().iter().position(|c| c.name == name).unwrap()
    }

    #[test]
    fn a_command_needs_the_wake_word() {
        let mut b = brain();
        let gear = Event::Command(index("Gear down"), 1.0);
        assert_eq!(b.said(&words("gear down"), 1.0, false, true), []);
        assert_eq!(b.said(&words("computer lower the landing gear"), 2.0, false, true), std::slice::from_ref(&gear));
        // in two goes: the word, then the command within the wait
        assert_eq!(b.said(&words("computer"), 10.0, false, true), [Event::Woke]);
        b.partial("gear", 13.5, true); // began in time, ended after it
        assert_eq!(b.tick(14.5), None);
        assert_eq!(b.said(&words("gear down"), 14.6, false, true), std::slice::from_ref(&gear));
        // too late
        b.said(&words("computer"), 20.0, false, true);
        assert_eq!(b.tick(24.1), Some(Event::Nothing));
        assert_eq!(b.said(&words("gear down"), 25.0, false, true), []);
        // push-to-talk needs no wake word, and with the wake word off it's the only way
        assert_eq!(b.said(&words("gear down"), 30.0, true, true), [gear]);
        assert_eq!(b.said(&words("computer gear down"), 31.0, false, false), []);
    }

    #[test]
    fn anything_else_does_nothing() {
        let mut b = brain();
        assert!(matches!(b.said(&words("computer [unk] lights [unk] [unk]"), 1.0, false, true)[..], [Event::Unknown(_)]));
        assert_eq!(b.said(&words("[unk] [unk]"), 2.0, false, true), [], "and it's asleep again");
        // unsure of the wake word, or of the command
        let mut w = words("computer gear down");
        w[0].conf = 0.5;
        assert_eq!(b.said(&w, 3.0, false, true), []);
        let mut w = words("computer gear down");
        (w[1].conf, w[2].conf) = (0.5, 0.5);
        assert!(matches!(b.said(&w, 4.0, false, true)[..], [Event::Unknown(_)]));
    }

    /// What runs on after a command, in a quiet room and in a noisy one.
    #[test]
    fn words_around_a_command() {
        let gear = index("Gear down");
        let said = |noisy: bool, w: &[Word]| Brain::new(Arc::new(Set::new(Settings { noisy, ..Default::default() }))).said(w, 5.0, false, true);
        let is = |e: Vec<Event>| matches!(e[..], [Event::Command(i, _)] if i == gear);
        // straight on: a sentence; after a pause: a cough
        let mut w = words("computer gear down [unk]");
        assert!(!is(said(false, &w)));
        (w[3].from, w[3].to) = (w[2].to + 0.4, w[2].to + 0.6);
        assert!(is(said(false, &w)));
        assert!(is(said(false, &words("computer [unk] gear down"))));
        // someone else's words
        let w = words("computer gear down open the crouch");
        assert!(!is(said(false, &w)));
        assert!(is(said(true, &w)));
        assert!(is(said(true, &words("computer wipe gear down on"))));
        // not for one word, for words it isn't sure of, or further on
        assert!(matches!(said(true, &words("computer reload the gear"))[..], [Event::Unknown(_)]));
        let mut w = words("computer gear down open");
        w[2].conf = 0.7;
        assert!(!is(said(true, &w)));
        assert!(!is(said(true, &words("computer open the gear down"))));
    }

    #[test]
    fn risky_commands_wait_for_confirm() {
        let mut b = brain();
        let off = index("Ship power off");
        assert_eq!(b.said(&words("computer power off"), 1.0, false, true), [Event::Confirm(off)]);
        assert_eq!(b.said(&words("confirm"), 3.0, false, true), [Event::Command(off, 1.0)]);
        assert_eq!(b.said(&words("confirm"), 4.0, false, true), [], "once only");
        b.said(&words("computer jettison cargo"), 10.0, false, true);
        assert_eq!(b.said(&words("[unk]"), 11.0, false, true), [Event::Cancelled]);
        b.said(&words("computer jettison cargo"), 20.0, false, true);
        assert_eq!(b.tick(28.5), Some(Event::Cancelled));
    }

    #[test]
    fn the_game_says_when_its_already_so() {
        let mut live = crate::telemetry::sample_50(false);
        let mut b = Bindings::new(None);
        let mut go = |live: &Value, n: &str| judge(&built_in()[index(n)], live, &mut b, &|_| false);
        assert_eq!(go(&live, "Gear up"), Verdict::Already);
        assert_eq!(go(&live, "Gear down"), Verdict::Press("n".into(), 40));
        assert_eq!(go(&live, "Open doors"), Verdict::Unbound);
        // on foot its key is another: engines and inventory share I
        assert_eq!(go(&live, "Engines off"), Verdict::Press("i".into(), 40));
        assert_eq!(go(&live, "Inventory"), Verdict::Elsewhere("you're in a seat"));
        live["sections"]["actor"]["data"]["state"]["locomotion"] = json!(1);
        assert_eq!(go(&live, "Inventory"), Verdict::Press("i".into(), 40));
        assert_eq!(go(&live, "Engines off"), Verdict::Elsewhere("you aren't in a seat"));
        live["sections"]["actor"]["data"]["state"]["locomotion"] = json!(3);
        // power is one key for on and off: never pressed on a guess
        assert_eq!(go(&live, "Flight ready"), Verdict::Already);
        live["sections"]["vehicle"]["data"]["state"]["power"]["powerplants"] = json!(false);
        assert_eq!(go(&live, "Flight ready"), Verdict::Press("u".into(), 40));
        assert_eq!(go(&live, "Ship power off"), Verdict::Already);
        live["sections"]["vehicle"]["data"]["state"]["power"] = Value::Null;
        assert_eq!(go(&live, "Flight ready"), Verdict::Unsure);
        live["sections"]["vehicle"]["stale"] = json!(true);
        assert_eq!(go(&live, "Ship power off"), Verdict::Unsure);
        assert_eq!(go(&live, "Gear up"), Verdict::Press("n".into(), 40), "no telemetry: just the press");
        // the game's own action where it offers it, even with no key bound; its state still counts
        let mut live = crate::telemetry::sample_50(false);
        let mut b = Bindings::new(None);
        let all = |_: &str| true;
        let toggles = |a: &str| !SETS.iter().any(|s| s.2 == a); // a game with only the switches
        let mut go = |live: &Value, n: &str, offers: &dyn Fn(&str) -> bool| judge(&built_in()[index(n)], live, &mut b, offers);
        assert_eq!(go(&live, "Open doors", &toggles), Verdict::Game("v_toggle_all_doors".into(), 40, true));
        // the doors' state isn't in this sample: the switch's key mustn't stand in
        assert_eq!(go(&live, "Open doors", &all), Verdict::Game("v_open_all_doors".into(), 40, false));
        assert_eq!(go(&live, "Gear up", &all), Verdict::Already, "it's so: nothing goes to the game");
        assert_eq!(go(&live, "Gear down", &all), Verdict::Game("v_deploy_landing_system".into(), 40, true));
        assert_eq!(go(&live, "Navigation mode", &all), Verdict::Game("v_master_mode_set_nav".into(), 400, true));
        // the state unknown: the action that sets it is sure; the switch's key isn't, so it can't stand in
        live["sections"]["vehicle"]["data"]["state"]["power"] = Value::Null;
        assert_eq!(go(&live, "Flight ready", &toggles), Verdict::Unsure);
        assert_eq!(go(&live, "Flight ready", &all), Verdict::Game("v_power_set_on".into(), 40, false));
        live["sections"]["vehicle"]["stale"] = json!(true);
        assert_eq!(go(&live, "Ship power off", &all), Verdict::Game("v_power_set_off".into(), 40, false));
        assert_eq!(go(&live, "Request landing", &toggles), Verdict::Game("v_atc_request".into(), 40, true));
        for (state, switch, _) in SETS {
            assert!(STATES.iter().any(|s| s.0 == *state), "{state}");
            assert!(built_in().iter().any(|c| c.unless == *state && c.action == *switch), "no command for {state} by {switch}");
        }
    }

    /// "Flight ready" on a ship that's off: the power, then the engines by themselves; once only.
    #[test]
    fn flight_ready_goes_on_to_the_engines() {
        let ship = |power: Value| {
            let mut l = crate::telemetry::sample_50(false);
            let st = &mut l["sections"]["vehicle"]["data"]["state"];
            (st["type"], st["power"], st["annunciators"]["thr"]) = (json!(1), power, json!(2));
            l
        };
        let off = ship(json!({ "powerplants": false, "engines": false }));
        let called = ship(json!({ "powerplants": false, "standby": true, "engines": false }));
        let plant = ship(json!({ "powerplants": true, "engines": false }));
        let on = ship(json!({ "powerplants": true, "engines": true }));
        let mut starting = plant.clone(); // the engine light goes first, the power data later
        starting["sections"]["vehicle"]["data"]["state"]["annunciators"]["thr"] = json!(6);
        let list = built_in();
        let ready = &list[index("Flight ready")];
        let mut b = Bindings::new(None);
        let mut go = |c: &Command, live: &Value, game: bool| judge(c, live, &mut b, &|_| game);

        for (from, by_game) in [(&off, "v_power_set_on"), (&called, "v_power_toggle")] {
            let mut f = Follow::default();
            let c = f.said(ready, from, false).unwrap();
            assert_eq!(go(&c, from, false), Verdict::Press("u".into(), 40));
            assert_eq!(go(&c, from, true), Verdict::Game(by_game.into(), 40, true));
            assert!(f.went(ready, &c, from));
            assert_eq!(f.said(ready, from, false), None, "said twice: the second would switch it off");
            assert_eq!(f.due(from), None, "not reported yet");
            let e = f.due(&plant).expect("the engines");
            assert_eq!(go(&e, &plant, false), Verdict::Press("i".into(), 40));
            assert_eq!(go(&e, &plant, true), Verdict::Game("v_power_set_thrusters_on".into(), 40, true));
            assert_eq!((f.due(&plant), f.said(ready, &plant, false)), (None, None), "once");
        }
        // the game's own, where it has a key: one tap, and nothing after it that could undo it
        for from in [&off, &called] {
            let mut f = Follow::default();
            let c = f.said(ready, from, true).unwrap();
            assert_eq!(go(&c, from, false), Verdict::Press("ralt+r".into(), 40));
            assert_eq!(go(&c, from, true), Verdict::Game("v_flightready".into(), 40, true));
            assert!(!f.went(ready, &c, from) && !f.waiting());
            assert_eq!((f.said(ready, from, true), f.said(ready, &plant, true)), (None, None));
        }
        // sat down in a ship left running: just the engines; and nothing once they start
        let c = Follow::default().said(ready, &plant, false).unwrap();
        assert_eq!(go(&c, &plant, false), Verdict::Press("i".into(), 40));
        assert!(!Follow::default().went(ready, &c, &plant));
        for live in [&on, &starting] {
            let c = Follow::default().said(ready, live, false).unwrap();
            assert_eq!(go(&c, live, false), Verdict::Already);
        }
        // dropped: left the ship, engines already on, another power command, too late
        for k in 0..4 {
            let mut f = Follow::default();
            f.went(ready, ready, &off);
            match k {
                0 => assert_eq!(f.due(&Value::Null), None),
                1 => assert_eq!(f.due(&on), None),
                2 => assert!(f.said(&list[index("Ship power off")], &off, false).is_some()),
                _ => f.next.as_mut().unwrap().1 = Instant::now().checked_sub(ENGINES_FOLLOW + std::time::Duration::from_secs(1)).unwrap(),
            }
            assert_eq!(f.due(&plant), None, "{k}");
        }
        // other commands are what they were, and start nothing
        let lights = &list[index("Engines on")];
        let mut f = Follow::default();
        assert_eq!(f.said(lights, &off, false).as_ref(), Some(lights));
        assert!(!f.went(lights, lights, &off) && !f.waiting());
    }

    #[test]
    fn the_commands_are_sound() {
        let all = Settings::default();
        assert_eq!(all.problems(|_| true), []);
        for c in &all.commands {
            assert!(c.action == crate::read_link::ACTION || crate::keys::DEFAULTS.iter().any(|(a, _)| *a == c.action), "{}", c.action);
            assert!(c.unless.is_empty() || STATES.iter().any(|s| s.0 == c.unless), "{}", c.unless);
        }
        assert!(all.commands.iter().all(|c| !c.group.is_empty() && !c.name.is_empty()));
        let names: std::collections::HashSet<&str> = all.commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names.len(), all.commands.len(), "a name twice");
        assert_eq!(spoken("Lower [the] landing-gear!"), ["lower the landing gear", "lower landing gear"]);
        let b = brain();
        assert!(b.complete("computer gear down") && !b.complete("gear down"));
        assert!(!b.complete("computer request landing"), "\"clearance\" may follow");
        // saved and read back as they were
        assert_eq!(serde_json::from_slice::<Settings>(&serde_json::to_vec(&all).unwrap()).unwrap(), all);
    }

    #[test]
    fn the_callouts_old_file_isnt_taken_for_ours() {
        assert_eq!(Settings::from_file(br#"{"on":true,"volume":0.5,"categories":[true],"voice":"john"}"#), None);
        assert!(Settings::from_file(br#"{"on":true}"#).is_some_and(|s| s.on));
        assert_eq!(Settings::from_file(b"rubbish"), None);
    }

    /// A list saved before 5.0's game actions gets their commands, and gives up the two phrases
    /// that name operator modes now; what you changed stays.
    #[test]
    fn list_3_brings_the_game_actions() {
        let mut old = Settings { list: 2, ..Default::default() };
        old.commands.retain(|c| c.group != "Emotes" && !c.action.starts_with("v_set_") && c.name != "Engage quantum");
        for c in &mut old.commands {
            match c.name.as_str() {
                "Navigation mode" => c.say = vec!["navigation mode".into(), "quantum mode".into()],
                "Combat mode" => c.say = vec!["combat mode".into(), "flight mode".into(), "dogfight".into()],
                _ => {}
            }
        }
        old.renew();
        let find = |n: &str| old.commands.iter().find(|c| c.name == n).cloned();
        assert_eq!(old.list, LIST);
        // (list 4) Star-Panel's own, which needs no key and no game
        let read = find("Read the refinery terminal").unwrap();
        assert!(read.phrases().contains(&"read the terminal".to_string()) && read.phrases().contains(&"read terminal".to_string()));
        assert_eq!(judge(&read, &Value::Null, &mut Bindings::new(None), &|_| false), Verdict::Ours);
        assert!(find("Engage quantum").is_some_and(|c| c.confirm));
        assert_eq!(find("Quantum mode").unwrap().action, "v_set_quantum_mode");
        assert!(find("Wave").is_some());
        assert_eq!(find("Navigation mode").unwrap().say, ["navigation mode"]);
        assert_eq!(find("Combat mode").unwrap().say, ["combat mode", "dogfight"], "yours stay");
        let names: std::collections::HashSet<&str> = old.commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names.len(), old.commands.len(), "a name twice");
        assert_eq!(old.problems(|_| true), []);
    }

    #[test]
    fn keys_only_go_to_the_game() {
        assert!(may_press(true, true, Some(true)).is_ok());
        assert!(may_press(true, true, None).is_ok(), "the desktop can't tell");
        assert!(may_press(false, true, Some(true)).is_err());
        assert!(may_press(true, false, None).is_err());
        assert!(may_press(true, true, Some(false)).is_err());
        assert_eq!(front_of(Some(true), true), Some(true));
        assert_eq!(front_of(Some(false), false), Some(false), "Discord in front, the game on Wayland");
        assert_eq!(front_of(None, true), Some(false), "the game is an X11 window, and not in front");
        assert_eq!(front_of(None, false), None, "something on Wayland: the game, or not");
        assert!(is_game("starcitizen.exe\0starcitizen.exe\0", "Star Citizen "));
        assert!(is_game("steam_app_default\0steam_app_default\0", "Star Citizen"));
        assert!(!is_game("discord\0discord\0", "Star Citizen - Discord"));
        assert!(!is_game("rsi launcher.exe\0rsi launcher.exe\0", "Star Citizen"));
    }

    /// A list saved before the full one came: it's added once, without undoing your changes.
    #[test]
    fn new_commands_join_yours() {
        let mut s = Settings { commands: first_nineteen(), list: 1, ..Default::default() };
        s.commands.retain(|c| c.name != "Launch noise");
        s.commands[0].say = vec!["wheels down".into()];
        let ready = s.commands.iter().position(|c| c.name == "Flight ready").unwrap();
        s.commands[ready].say.push("start [the] engines".into());
        s.renew();
        assert_eq!(s.commands.len(), built_in().len() - 1);
        assert_eq!(s.commands[0].say, ["wheels down"]);
        assert!(!s.commands.iter().any(|c| c.name == "Launch noise"), "deleted stays deleted");
        assert_eq!(s.problems(|_| true), [], "\"start the engines\" now starts the engines");
        s.commands.pop();
        let n = s.commands.len();
        s.renew();
        assert_eq!(s.commands.len(), n, "once only");
        // a file from before has no number for its list
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().list, 1);
    }

    /// What the desktop says about the game's window now (run by hand, with a stand-in window).
    #[test]
    #[ignore]
    fn front_window() {
        println!("front: {:?}", game_in_front());
    }

    #[test]
    fn your_own_commands() {
        let mut s = Settings { commands: first_nineteen(), ..Default::default() };
        s.commands.push(Command { name: "VTOL".into(), say: vec!["VTOL up".into()], action: "v_vtol_toggle".into(), hold: TAP, ..Default::default() });
        let i = s.commands.len() - 1;
        let knows = |w: &str| w != "vtol";
        assert_eq!(s.problems(knows).len(), 1, "a word the model hasn't got");
        assert!(!Set::new(s.clone()).grammar(knows).contains("vtol"));
        // trained: what the engine hears instead stands for it
        let take = |heard: &str, right, sure| Take { heard: heard.into(), right, sure };
        let (new, not) = learn(&s, Some(i), &[take("v tall up", false, 0.0), take("v tall up", false, 0.0), take("gear up", false, 0.0), take("tall", false, 0.0)]);
        assert_eq!((new.clone(), not.len()), (vec!["v tall up".to_string()], 2));
        s.commands[i].heard = new;
        assert_eq!(s.problems(knows), []);
        assert_eq!(Brain::new(Arc::new(Set::new(s.clone()))).said(&words("computer v tall up"), 1.0, false, true), [Event::Command(i, 1.0)]);
        // the same words for two commands, and a command switched off
        s.commands[i].say.push("gear up".into());
        assert_eq!(s.problems(knows).len(), 1);
        s.commands[i].off = true;
        assert_eq!(s.problems(knows), []);
        // the wake word said along with it is left out, also from what was learned before that
        assert_eq!(learn(&s, Some(0), &[take("the computer lower lending year", false, 0.0), take("computer gear down", false, 0.0)]).0, ["lower lending year"]);
        s.commands[0].heard = vec!["the computer lower the landing gear".into(), "computer lower lending year".into(), "lower lending year".into()];
        s.forget_wakes();
        assert_eq!(s.commands[0].heard, ["lower lending year"]);
        // nothing to learn from what's understood already
        assert_eq!(learn(&s, Some(0), &[take("gear town", true, 0.95)]), (vec![], vec![]));
    }

    #[test]
    fn a_trained_wake_word() {
        let s = Settings { wake_heard: vec!["come pewter".into()], ..Default::default() };
        let mut b = Brain::new(Arc::new(Set::new(s)));
        assert_eq!(b.said(&words("come pewter gear down"), 1.0, false, true).len(), 1);
        assert_eq!(b.said(&words("pewter gear down"), 2.0, false, true), []);
        let takes = |sure: &[f64]| sure.iter().map(|s| Take { heard: String::new(), right: true, sure: *s }).collect::<Vec<_>>();
        assert_eq!(cut_off(&takes(&[1.0; 4])), None, "too few to tell");
        assert_eq!(cut_off(&takes(&[1.0, 1.0, 0.8, 1.0, 1.0])), Some(0.75));
    }
}
