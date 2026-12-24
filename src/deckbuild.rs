//! Deck builder: writes ready-made OpenDeck profiles with Star-Panel keys already placed and
//! set up (Startup, Flight, Combat, Missiles, Mining, Salvage, Turret, On foot, Ground), and optionally the Auto profile
//! rules that switch between them.
//!
//! Safety:
//! * only while OpenDeck is closed (it keeps profiles and settings in memory and would write
//!   over the files when it exits);
//! * never overwrites a profile: a name that's taken gets " 2", " 3" ...;
//! * replacing the Auto profile rules is a separate choice, and the old settings are kept as a
//!   .bak file next to them.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

const PLUGIN: &str = "com.scforge.netmon.sdPlugin";
const PREFIX: &str = "com.scforge.netmon.";

/// One key: action (manifest UUID suffix) and its settings value ("which"), or a Profile key.
#[derive(Clone, Copy, PartialEq, Debug)]
enum K {
    A(&'static str),                 // action with no settings
    W(&'static str, &'static str),   // action with "which"
    Go(&'static str),                // Profile switch key to one of our pages (by page id)
    Empty,
}
use K::*;

/// The pages: (id, base name, keys in reading order). Laid out for 15 keys (5 x 3); smaller
/// decks get the first keys, bigger ones get the rest empty.
const PAGES: &[(&str, &str, [K; 15])] = &[
    ("startup", "SP Startup", [
        A("auto"), W("ship", "pwr_ship"), W("ship", "flightready"), W("ship", "pwr_engines"), W("ship", "pwr_shields"),
        W("ship", "pwr_weapons"), W("ship", "doors"), W("ship", "doorlocks"), W("ship", "lights"), W("ship", "gear"),
        W("character", "health"), W("status", "hydrogen"), W("info", "threat"), W("connection", "link"), Go("flight"),
    ]),
    ("flight", "SP Flight", [
        A("auto"), W("ship", "gear"), W("ship", "vtol"), W("ship", "lights"), W("ship", "cruise"),
        W("ship", "coupled"), W("ship", "master"), W("ship", "atc"), W("ship", "autoland"), W("info", "quantum"),
        W("status", "hydrogen"), W("info", "threat"), W("status", "boost"), W("ship", "starmap"), Go("combat"),
    ]),
    ("combat", "SP Combat", [
        A("auto"), W("info", "threat"), W("ship", "panic"), W("ship", "attackers"), W("ship", "subtarget"),
        W("ship", "shfront"), W("ship", "shback"), W("ship", "decoy"), W("ship", "noise"), W("ship", "mslup"),
        W("ship", "group1"), W("ship", "group2"), W("status", "misl"), W("status", "hit"), Go("flight"),
    ]),
    ("mining", "SP Mining", [
        A("auto"), W("ship", "miningmode"), W("ship", "laserswitch"), W("ship", "laserup"), W("ship", "laserdown"),
        W("ship", "module1"), W("ship", "module2"), W("ship", "module3"), W("ship", "beamhilo"), W("ship", "jettison"),
        W("status", "quantum"), W("status", "hydrogen"), W("info", "threat"), W("ship", "scan"), Go("flight"),
    ]),
    ("salvage", "SP Salvage", [
        A("auto"), W("ship", "salvagemode"), W("ship", "firel"), W("ship", "firer"), W("ship", "focusall"),
        W("ship", "focusl"), W("ship", "focusr"), W("ship", "sgimbal"), W("ship", "spacingup"), W("ship", "spacingdown"),
        W("ship", "sgimreset"), W("ship", "modl"), W("ship", "modr"), W("status", "hydrogen"), Go("flight"),
    ]),
    ("turret", "SP Turret", [
        A("auto"), W("ship", "gyro"), W("ship", "recenter"), W("ship", "tposition"), W("ship", "tmouse"),
        W("ship", "tnext"), W("ship", "tprev"), W("ship", "texit"), W("ship", "tesp"), W("ship", "tlimiter"),
        W("ship", "lightamp"), W("ship", "attackers"), W("ship", "subtarget"), W("info", "threat"), W("status", "hit"),
    ]),
    ("missiles", "SP Missiles", [
        A("auto"), W("ship", "missilemode"), W("ship", "mslup"), W("ship", "msldown"), W("ship", "mslreset"),
        W("ship", "mslnext"), W("ship", "reticle"), W("ship", "hostiles"), W("ship", "hostilenear"), W("ship", "subtarget"),
        W("ship", "decoy"), W("ship", "noise"), W("status", "misl"), W("info", "threat"), Go("combat"),
    ]),
    ("onfoot", "SP On foot", [
        A("auto"), W("foot", "mobiglas"), W("foot", "map"), W("foot", "inventory"), W("foot", "flashlight"),
        W("foot", "helmet"), W("foot", "visorwipe"), W("foot", "primary"), W("foot", "secondary"), W("foot", "sidearm"),
        W("foot", "reload"), W("foot", "consumables"), W("character", "health"), W("character", "oxygen"), Go("startup"),
    ]),
    ("ground", "SP Ground", [
        A("auto"), W("ship", "horn"), W("ship", "brake"), W("ship", "gboost"), W("ship", "autobrake"),
        W("ship", "lights"), W("ship", "camera"), W("ship", "freelook"), W("ship", "lookbehind"), W("ship", "lockrot"),
        W("status", "hydrogen"), W("character", "health"), W("info", "threat"), W("info", "location"), Go("startup"),
    ]),
];

/// The same pages for 32-key decks (8 x 4), in reading order: controls on the top rows, status
/// on the third, and the bottom-right four keys always switch to other pages.
const PAGES_XL: &[(&str, [K; 32])] = &[
    ("startup", [
        A("auto"), W("ship", "pwr_ship"), W("ship", "flightready"), W("ship", "pwr_engines"), W("ship", "pwr_shields"), W("ship", "pwr_weapons"), W("ship", "doors"), W("ship", "doorlocks"),
        W("ship", "lights"), W("ship", "gear"), W("ship", "vtol"), W("ship", "lightamp"), W("ship", "atc"), W("ship", "portlocks"), W("ship", "cruise"), W("ship", "master"),
        W("character", "health"), W("character", "oxygen"), W("status", "hydrogen"), W("status", "quantum"), W("status", "pwr"), W("status", "cool"), W("info", "threat"), W("info", "location"),
        W("connection", "link"), W("connection", "net"), W("info", "wallet"), W("info", "contract"), Go("flight"), Go("combat"), Go("mining"), Go("salvage"),
    ]),
    ("flight", [
        A("auto"), W("ship", "gear"), W("ship", "vtol"), W("ship", "lights"), W("ship", "cruise"), W("ship", "coupled"), W("ship", "master"), W("ship", "limiter"),
        W("ship", "atc"), W("ship", "autoland"), W("ship", "dock"), W("ship", "prox"), W("ship", "esp"), W("ship", "lightamp"), W("ship", "greset"), W("ship", "ping"),
        W("status", "hydrogen"), W("status", "quantum"), W("status", "boost"), W("status", "qdrv"), W("status", "prox"), W("status", "thr"), W("info", "quantum"), W("info", "threat"),
        W("ship", "starmap"), W("info", "contract"), W("connection", "net"), W("character", "health"), Go("startup"), Go("combat"), Go("mining"), Go("salvage"),
    ]),
    ("combat", [
        A("auto"), W("info", "threat"), W("ship", "panic"), W("ship", "attackers"), W("ship", "subtarget"), W("ship", "unlock"), W("ship", "hail"), W("ship", "gimbals"),
        W("ship", "shfront"), W("ship", "shback"), W("ship", "shleft"), W("ship", "shright"), W("ship", "shtop"), W("ship", "shbottom"), W("ship", "shreset"), W("ship", "staggered"),
        W("ship", "decoy"), W("ship", "noise"), W("ship", "decoyup"), W("ship", "decoydown"), W("ship", "mslup"), W("ship", "msldown"), W("ship", "group1"), W("ship", "group2"),
        W("status", "misl"), W("status", "hit"), W("status", "shld"), W("status", "wpn"), Go("startup"), Go("flight"), Go("turret"), Go("missiles"),
    ]),
    ("mining", [
        A("auto"), W("ship", "miningmode"), W("ship", "laserswitch"), W("ship", "laserup"), W("ship", "laserdown"), W("ship", "beamhilo"), W("ship", "jettison"), W("ship", "ping"),
        W("ship", "module1"), W("ship", "module2"), W("ship", "module3"), W("ship", "scan"), W("ship", "lights"), W("ship", "gear"), W("ship", "cruise"), W("ship", "coupled"),
        W("character", "oxygen"), W("status", "hydrogen"), W("status", "quantum"), W("info", "location"), W("info", "threat"), W("status", "pwr"), W("status", "cool"), W("character", "health"),
        W("info", "wallet"), W("connection", "net"), W("info", "contract"), W("info", "quantum"), Go("startup"), Go("flight"), Go("combat"), Go("salvage"),
    ]),
    ("salvage", [
        A("auto"), W("ship", "salvagemode"), W("ship", "firel"), W("ship", "firer"), W("ship", "focusall"), W("ship", "focusl"), W("ship", "focusr"), W("ship", "sgimbal"),
        W("ship", "sgimreset"), W("ship", "spacingup"), W("ship", "spacingdown"), W("ship", "modl"), W("ship", "modr"), W("ship", "lights"), W("ship", "gear"), W("ship", "cruise"),
        W("character", "oxygen"), W("status", "hydrogen"), W("status", "quantum"), W("info", "location"), W("info", "threat"), W("status", "pwr"), W("status", "cool"), W("character", "health"),
        W("info", "wallet"), W("connection", "net"), W("info", "contract"), W("info", "quantum"), Go("startup"), Go("flight"), Go("combat"), Go("mining"),
    ]),
    ("turret", [
        A("auto"), W("ship", "gyro"), W("ship", "recenter"), W("ship", "tposition"), W("ship", "tmouse"), W("ship", "tnext"), W("ship", "tprev"), W("ship", "texit"),
        W("ship", "tesp"), W("ship", "tlimiter"), W("ship", "tlimup"), W("ship", "tlimdown"), W("ship", "lightamp"), W("ship", "attackers"), W("ship", "subtarget"), W("ship", "unlock"),
        W("info", "threat"), W("status", "hit"), W("status", "misl"), W("status", "shld"), W("ship", "decoy"), W("ship", "noise"), W("character", "health"), W("connection", "net"),
        W("info", "location"), W("info", "contract"), Empty, Empty, Go("startup"), Go("flight"), Go("combat"), Go("mining"),
    ]),
    ("missiles", [
        A("auto"), W("ship", "missilemode"), W("ship", "gunsmode"), W("ship", "mslup"), W("ship", "msldown"), W("ship", "mslreset"), W("ship", "mslnext"), W("ship", "unlock"),
        W("ship", "reticle"), W("ship", "hostiles"), W("ship", "hostilenear"), W("ship", "attackers"), W("ship", "friendlies"), W("ship", "subtarget"), W("ship", "subreset"), W("ship", "pin1"),
        W("ship", "pin2"), W("ship", "pin3"), W("ship", "unpinall"), W("ship", "decoy"), W("ship", "noise"), W("ship", "panic"), W("ship", "emp"), W("ship", "qedsnare"),
        W("status", "misl"), W("info", "threat"), W("status", "shld"), W("status", "hit"), Go("startup"), Go("flight"), Go("combat"), Go("turret"),
    ]),
    ("onfoot", [
        A("auto"), W("foot", "mobiglas"), W("foot", "map"), W("foot", "inventory"), W("foot", "flashlight"), W("foot", "helmet"), W("foot", "visorwipe"), W("foot", "thirdperson"),
        W("foot", "primary"), W("foot", "secondary"), W("foot", "sidearm"), W("foot", "melee"), W("foot", "reload"), W("foot", "holster"), W("foot", "firemode"), W("foot", "lower"),
        W("foot", "grenades"), W("foot", "consumables"), W("foot", "crouch"), W("foot", "prone"), W("character", "health"), W("character", "oxygen"), W("character", "water"), W("character", "food"),
        W("character", "bodytemp"), W("character", "outside"), W("character", "radiation"), W("character", "air"), W("info", "location"), Empty, Go("startup"), Go("flight"),
    ]),
    ("ground", [
        A("auto"), W("ship", "horn"), W("ship", "brake"), W("ship", "gboost"), W("ship", "autobrake"), W("ship", "lights"), W("ship", "lockrot"), W("ship", "starmap"),
        W("ship", "camera"), W("ship", "freelook"), W("ship", "lookbehind"), W("ship", "zoomin"), W("ship", "zoomout"), W("ship", "doors"), W("ship", "doorlocks"), W("ship", "pwr_ship"),
        W("status", "hydrogen"), W("status", "pwr"), W("info", "threat"), W("info", "location"), W("character", "health"), W("character", "oxygen"), W("info", "contract"), W("connection", "net"),
        W("info", "wallet"), Empty, Empty, Empty, Go("startup"), Go("onfoot"), Go("flight"), Go("combat"),
    ]),
];

/// Stream Deck + XL (9 x 4): the 32-key page plus a ninth column, top to bottom.
const XL9_COLUMN: &[(&str, [K; 4])] = &[
    ("startup", [W("status", "boost"), W("info", "quantum"), W("character", "water"), Go("onfoot")]),
    ("flight", [W("status", "pwr"), W("status", "cool"), W("info", "location"), Go("missiles")]),
    ("combat", [W("status", "hydrogen"), W("status", "boost"), W("character", "health"), Go("mining")]),
    ("mining", [W("status", "boost"), W("status", "thr"), W("character", "water"), Go("ground")]),
    ("salvage", [W("status", "boost"), W("status", "thr"), W("character", "water"), Go("ground")]),
    ("turret", [W("status", "hydrogen"), W("status", "wpn"), W("status", "boost"), Go("missiles")]),
    ("missiles", [W("status", "wpn"), W("status", "hydrogen"), W("character", "health"), Go("salvage")]),
    ("onfoot", [W("info", "threat"), W("info", "contract"), W("info", "wallet"), Go("ground")]),
    ("ground", [W("status", "cool"), W("character", "water"), W("character", "food"), Go("mining")]),
];

/// A dial on a page: a Ship dial (which) or a Readout dial (group), or none.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Dl {
    Fn(&'static str),
    Ro(&'static str),
    No,
}
use Dl::{Fn as DF, No as DN, Ro as DR};

/// The six dials of each page (a + with four dials gets the first four), left to right.
const DIALS: &[(&str, [Dl; 6])] = &[
    ("startup", [DF("pips_weapons"), DF("pips_engines"), DF("pips_shields"), DR("fuel"), DR("flight"), DF("zoom")]),
    ("flight", [DF("pips_weapons"), DF("pips_engines"), DF("pips_shields"), DR("travel"), DR("flight"), DR("fuel")]),
    ("combat", [DF("pips_weapons"), DR("defence"), DF("convergence"), DF("decoyburst"), DF("missiles"), DF("target")]),
    ("mining", [DF("laserpower"), DF("zoom"), DF("pips_engines"), DF("pips_shields"), DR("fuel"), DR("travel")]),
    ("salvage", [DF("spacing"), DF("modifiers"), DF("focus"), DF("zoom"), DF("pips_shields"), DR("fuel")]),
    ("turret", [DF("turret"), DF("tlimiter"), DF("zoom"), DF("decoyburst"), DF("target"), DR("defence")]),
    ("missiles", [DF("missiles"), DF("target"), DF("subtarget"), DF("decoyburst"), DF("bombrange"), DR("defence")]),
    ("onfoot", [DF("zeroing"), DR("vitals"), DR("needs"), DF("walkspeed"), DR("surroundings"), DR("place")]),
    ("ground", [DF("zoom"), DR("flight"), DR("fuel"), DR("hull"), DR("status"), DR("place")]),
];

fn dials_for(id: &str, n: usize) -> Vec<Dl> {
    let row = DIALS.iter().find(|(p, _)| *p == id).map(|(_, d)| d.to_vec()).unwrap_or_default();
    (0..n).map(|i| row.get(i).copied().unwrap_or(DN)).collect()
}

/// The action object OpenDeck stores with a dial, made from the manifest entry.
fn dial_json(m: &Value, suffix: &str) -> Option<Value> {
    let uuid = format!("{PREFIX}{suffix}");
    let a = m["Actions"].as_array()?.iter().find(|a| a["UUID"].as_str() == Some(uuid.as_str()))?;
    let icon = format!("plugins/{PLUGIN}/{}@2x.png", a["Icon"].as_str().unwrap_or("icons/plugin"));
    let pi = a["PropertyInspectorPath"].as_str().map(|p| format!("plugins/{PLUGIN}/{p}")).unwrap_or_default();
    let e = &a["Encoder"];
    let td = |k: &str| e.pointer(&format!("/TriggerDescription/{k}")).and_then(Value::as_str).unwrap_or("").to_string();
    Some(json!({
        "controllers": ["Encoder"],
        "disable_automatic_states": false,
        "encoder": {
            "icon": "", "stack_color": "", "background": "",
            "layout": e["layout"].as_str().unwrap_or("$X1"),
            "trigger_description": { "long_touch": td("LongTouch"), "push": td("Push"), "rotate": td("Rotate"), "touch": td("Touch") }
        },
        "icon": icon,
        "name": a["Name"],
        "plugin": PLUGIN,
        "property_inspector": pi,
        "states": [state_json(&icon)],
        "supported_in_multi_actions": false,
        "tooltip": a["Tooltip"].as_str().unwrap_or(""),
        "uuid": uuid,
        "visible_in_action_list": true,
    }))
}

/// Columns and rows of a deck from its key count (OpenDeck's profile files only hold the count).
pub fn grid(count: usize) -> (usize, usize) {
    match count {
        6 => (3, 2),         // Mini
        8 => (4, 2),         // Stream Deck + / Neo
        15 => (5, 3),        // Stream Deck MK.2
        32 => (8, 4),        // XL
        36 => (9, 4),        // Stream Deck + XL
        n => (5, n.div_ceil(5)),
    }
}

/// A short name for a deck from its keys and dials.
pub fn model(keys: usize, dials: usize) -> &'static str {
    match (keys, dials) {
        (36, _) => "Stream Deck + XL",
        (8, d) if d > 0 => "Stream Deck +",
        (8, _) => "Stream Deck Neo",
        (32, _) => "Stream Deck XL",
        (15, _) => "Stream Deck",
        (6, _) => "Stream Deck Mini",
        _ => "deck",
    }
}

/// The keys of one page laid out for a deck. Pages are designed for 5 x 3 and 8 x 4; each key keeps
/// its row and column on other grids (a 4 x 2 + gets the top-left block, a 9 x 4 + XL the 8 x 4 page
/// plus a ninth column).
fn layout(id: &str, count: usize) -> Vec<K> {
    let (src, scols): (&[K], usize) = match PAGES_XL.iter().find(|(p, _)| *p == id) {
        Some((_, k)) if count >= 32 => (k, 8),
        _ => (PAGES.iter().find(|(p, _, _)| *p == id).map(|(_, _, k)| &k[..]).unwrap_or(&[]), 5),
    };
    let (tc, tr) = grid(count);
    let mut out = vec![Empty; count];
    for (i, k) in src.iter().enumerate() {
        let (r, c) = (i / scols, i % scols);
        if r < tr && c < tc && r * tc + c < count {
            out[r * tc + c] = *k;
        }
    }
    if tc == 9 {
        if let Some((_, col)) = XL9_COLUMN.iter().find(|(p, _)| *p == id) {
            for (r, k) in col.iter().enumerate().take(tr) {
                out[r * tc + 8] = *k;
            }
        }
    }
    out
}

pub fn page_ids() -> Vec<(&'static str, &'static str)> {
    PAGES.iter().map(|(id, name, _)| (*id, *name)).collect()
}

/// Is OpenDeck running? Its files must not be changed while it is.
pub fn opendeck_running() -> bool {
    #[cfg(windows)]
    {
        crate::win::process_running("opendeck.exe")
    }
    #[cfg(not(windows))]
    {
        let Ok(rd) = std::fs::read_dir("/proc") else { return false };
        rd.flatten().any(|e| {
            e.file_name().to_string_lossy().parse::<u32>().is_ok()
                && std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == "opendeck").unwrap_or(false)
        })
    }
}

/// Devices OpenDeck knows, with their key count (from existing profiles; 15 if none).
pub fn devices() -> Vec<(String, usize)> {
    let base = crate::dirs::opendeck().join("profiles");
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten().filter(|e| e.path().is_dir()) {
            let keys = std::fs::read_dir(e.path())
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|f| std::fs::read_to_string(f.path()).ok())
                .filter_map(|t| serde_json::from_str::<Value>(&t).ok())
                .filter_map(|v| v["keys"].as_array().map(Vec::len))
                .max()
                .unwrap_or(15);
            out.push((e.file_name().to_string_lossy().to_string(), keys.max(1)));
        }
    }
    out.sort();
    out
}

/// How many dials a device has (OpenDeck sizes each profile's "sliders" list to them; 0 if none).
pub fn dial_count(device: &str) -> usize {
    let dir = crate::dirs::opendeck().join("profiles").join(device);
    std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| std::fs::read_to_string(f.path()).ok())
        .filter_map(|t| serde_json::from_str::<Value>(&t).ok())
        .filter_map(|v| v["sliders"].as_array().map(Vec::len))
        .max()
        .unwrap_or(0)
}

/// The installed plugin's manifest (for action names, icons, pages).
fn manifest() -> Result<Value, String> {
    let p = crate::dirs::opendeck().join("plugins").join(PLUGIN).join("manifest.json");
    let t = std::fs::read_to_string(&p).map_err(|_| "the Star-Panel plugin isn't installed in OpenDeck yet".to_string())?;
    serde_json::from_str(&t).map_err(|e| e.to_string())
}

fn state_json(image: &str) -> Value {
    json!({
        "alignment": "middle", "background_colour": "#000000", "colour": "#FFFFFF", "family": "Liberation Sans",
        "image": image, "image_override": null, "image_scale": 100, "name": "", "show": false, "size": 16,
        "stroke_colour": "#000000", "stroke_size": 3, "style": "Regular", "text": "", "text_override": null, "underline": false
    })
}

/// The action object OpenDeck stores with each key, made from the manifest entry.
fn action_json(m: &Value, suffix: &str) -> Option<Value> {
    let uuid = format!("{PREFIX}{suffix}");
    let a = m["Actions"].as_array()?.iter().find(|a| a["UUID"].as_str() == Some(uuid.as_str()))?;
    let icon = format!("plugins/{PLUGIN}/{}@2x.png", a["Icon"].as_str().unwrap_or("icons/plugin"));
    let pi = a["PropertyInspectorPath"].as_str().map(|p| format!("plugins/{PLUGIN}/{p}")).unwrap_or_default();
    Some(json!({
        "controllers": ["Keypad"],
        "disable_automatic_states": false,
        "encoder": null,
        "icon": icon,
        "name": a["Name"],
        "plugin": PLUGIN,
        "property_inspector": pi,
        "states": [state_json(&icon)],
        "supported_in_multi_actions": a["SupportedInMultiActions"].as_bool().unwrap_or(false),
        "tooltip": a["Tooltip"].as_str().unwrap_or(""),
        "uuid": uuid,
        "visible_in_action_list": true,
    }))
}

// ---------------------------------------------------------------- moving keys off the old actions

/// Keys placed with the single actions the plugin used to have, and the grouped action that
/// replaces each: (old action, which) -> (new action, which). None = not an old action.
fn regroup(old: &str, which: &str) -> Option<(&'static str, String)> {
    let w = |d: &str| if which.is_empty() { d.to_string() } else { which.to_string() };
    Some(match old {
        "power" => ("ship", format!("pwr_{}", w("ship"))),
        "gear" => ("ship", "gear".into()),
        "fuel" => ("status", w("hydrogen")),
        "warning" => ("status", w("radr")),
        "vital" => ("character", w("health")),
        "environment" => ("character", w("outside")),
        "threat" | "quantum" | "contract" | "location" | "wallet" => ("info", old.to_string()),
        "resources" => ("info", "location".into()), // the Resources key is gone: Location covers it
        "perf" => ("connection", w("net")),
        "link" => ("connection", "link".into()),
        _ => return None,
    })
}

/// How many placed keys still use an old action (all devices and profiles, multi-actions too).
pub fn old_key_count() -> usize {
    profile_files().iter().filter_map(|f| std::fs::read_to_string(f).ok()).filter_map(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| count_old(&v)).sum()
}

fn profile_files() -> Vec<PathBuf> {
    let base = crate::dirs::opendeck().join("profiles");
    let mut out = Vec::new();
    for d in std::fs::read_dir(&base).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            if f.path().extension().map(|x| x == "json").unwrap_or(false) {
                out.push(f.path());
            }
        }
    }
    out
}

fn old_suffix(key: &Value) -> Option<&str> {
    key.pointer("/action/uuid").and_then(Value::as_str)?.strip_prefix(PREFIX).filter(|s| regroup(s, "").is_some())
}

fn count_old(v: &Value) -> usize {
    match v {
        Value::Object(o) => usize::from(old_suffix(v).is_some()) + o.values().map(count_old).sum::<usize>(),
        Value::Array(a) => a.iter().map(count_old).sum(),
        _ => 0,
    }
}

/// Rewrite one placed key (and any keys inside it) onto the grouped actions; returns how many.
fn move_keys(v: &mut Value, m: &Value) -> usize {
    let mut n = 0;
    if let Some(old) = old_suffix(v).map(str::to_string) {
        let which = v.pointer("/settings/which").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some((new, w)) = regroup(&old, &which) {
            if let Some(action) = action_json(m, new) {
                let st = action["states"][0].clone();
                v["action"] = action;
                v["states"] = json!([st]);
                if !v["settings"].is_object() {
                    v["settings"] = json!({});
                }
                v["settings"]["which"] = json!(w); // other settings (graph / gauge, own style) stay
                n += 1;
            }
        }
    }
    match v {
        Value::Object(o) => n + o.values_mut().map(|x| move_keys(x, m)).sum::<usize>(),
        Value::Array(a) => n + a.iter_mut().map(|x| move_keys(x, m)).sum::<usize>(),
        _ => n,
    }
}

/// Move every placed key off the old actions (OpenDeck must be closed: it rewrites profiles
/// when it exits). The profiles folder is copied to profiles.bak-<time> first.
pub fn migrate_old_keys() -> Result<String, String> {
    if opendeck_running() {
        return Err("Close OpenDeck first, then move the keys.".into());
    }
    let total = old_key_count();
    if total == 0 {
        return Ok("No keys on the old actions: nothing to move.".into());
    }
    let m = manifest()?;
    let base = crate::dirs::opendeck().join("profiles");
    let bak = base.with_file_name(format!("profiles.bak-{}", crate::now_secs()));
    copy_dir(&base, &bak).map_err(|e| format!("couldn't back up the profiles: {e}"))?;
    let mut moved = 0;
    for f in profile_files() {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        let Ok(mut v) = serde_json::from_str::<Value>(&t) else { continue };
        let n = move_keys(&mut v, &m);
        if n > 0 {
            let text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
            crate::dirs::save(&f, text).map_err(|e| e.to_string())?;
            moved += n;
        }
    }
    Ok(format!("Moved {moved} key(s) to the grouped keys (Ship function, Ship status, Character, Game info, Connection). Backup: {}", bak.display()))
}

/// Pages built before the rename were called "SCN Combat", "SCN Combat 2" ... (from SC NetMon).
const OLD_PAGE_PREFIX: &str = "SCN ";

/// The new name of a page the deck builder made under the old prefix: "SCN Combat 2" -> "SP Combat 2".
/// Anything the user named themselves is left alone.
fn renamed_page(old: &str) -> Option<String> {
    let rest = old.strip_prefix(OLD_PAGE_PREFIX)?;
    PAGES.iter().find_map(|(_, base, _)| {
        let b = base.strip_prefix("SP ")?;
        let tail = rest.strip_prefix(b)?;
        let ok = tail.is_empty() || tail.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok());
        ok.then(|| format!("SP {rest}"))
    })
}

/// Page files still under the old "SCN" names, per deck folder.
fn old_page_files() -> Vec<(PathBuf, String)> {
    profile_files()
        .into_iter()
        .filter_map(|f| {
            let new = renamed_page(f.file_stem()?.to_str()?)?;
            Some((f, new))
        })
        .collect()
}

/// How many deck pages still carry the old "SCN" name.
pub fn old_page_count() -> usize {
    old_page_files().len()
}

/// Rewrite every "which" (Profile switch keys) that names a renamed page; returns how many.
fn rename_refs(v: &mut Value, map: &[(String, String)]) -> usize {
    let mut n = 0;
    if let Some(w) = v.pointer_mut("/settings/which") {
        if let Some((_, new)) = w.as_str().and_then(|s| map.iter().find(|(o, _)| o == s)) {
            *w = json!(new);
            n += 1;
        }
    }
    match v {
        Value::Object(o) => n + o.values_mut().map(|x| rename_refs(x, map)).sum::<usize>(),
        Value::Array(a) => n + a.iter_mut().map(|x| rename_refs(x, map)).sum::<usize>(),
        _ => n,
    }
}

/// Rename the deck builder's "SCN" pages to "SP" in `profiles` (an OpenDeck profiles folder),
/// plus the Profile keys, each deck's selected page and the Auto rules (`settings`) that name
/// them. A page whose new name is already taken keeps its old name. Returns (pages, references).
fn rename_pages_in(profiles: &Path, settings: &Path) -> std::io::Result<(usize, usize)> {
    let mut map: Vec<(String, String)> = Vec::new();
    let mut pages = 0;
    for d in std::fs::read_dir(profiles)?.flatten().filter(|e| e.path().is_dir()) {
        for f in std::fs::read_dir(d.path())?.flatten() {
            let p = f.path();
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()).filter(|_| p.extension().is_some_and(|x| x == "json")) else { continue };
            let Some(new) = renamed_page(stem) else { continue };
            let to = p.with_file_name(format!("{new}.json"));
            if to.exists() {
                continue;
            }
            std::fs::rename(&p, &to)?;
            pages += 1;
            if !map.iter().any(|(o, _)| o == stem) {
                map.push((stem.to_string(), new));
            }
        }
    }
    if map.is_empty() {
        return Ok((0, 0));
    }
    let rename = |s: &str| map.iter().find(|(o, _)| o == s).map(|(_, n)| n.clone());
    let mut refs = 0;
    let mut rewrite = |f: &Path, edit: &mut dyn FnMut(&mut Value) -> usize| -> std::io::Result<()> {
        let Ok(t) = std::fs::read_to_string(f) else { return Ok(()) };
        let Ok(mut v) = serde_json::from_str::<Value>(&t) else { return Ok(()) };
        let n = edit(&mut v);
        if n > 0 {
            crate::dirs::save(f, serde_json::to_string_pretty(&v).unwrap_or(t))?;
            refs += n;
        }
        Ok(())
    };
    for e in std::fs::read_dir(profiles)?.flatten() {
        let p = e.path();
        if p.is_dir() {
            // the pages' Profile switch keys
            for f in std::fs::read_dir(&p)?.flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|x| x == "json")) {
                rewrite(&f, &mut |v| rename_refs(v, &map))?;
            }
        } else if p.extension().is_some_and(|x| x == "json") {
            // <device>.json: the page each deck shows
            rewrite(&p, &mut |v| match v.get("selected_profile").and_then(Value::as_str).and_then(rename) {
                Some(n) => {
                    v["selected_profile"] = json!(n);
                    1
                }
                None => 0,
            })?;
        }
    }
    // the Auto profile rules and the idle page
    rewrite(settings, &mut |v| {
        let mut n = 0;
        if let Some(rules) = v.get_mut("rules").and_then(Value::as_array_mut) {
            for r in rules {
                if let Some(new) = r.get("profile").and_then(Value::as_str).and_then(rename) {
                    r["profile"] = json!(new);
                    n += 1;
                }
            }
        }
        if let Some(new) = v.get("idle_profile").and_then(Value::as_str).and_then(rename) {
            v["idle_profile"] = json!(new);
            n += 1;
        }
        n
    })?;
    Ok((pages, refs))
}

/// Rename the deck builder's old "SCN" pages to "SP" (OpenDeck must be closed). The profiles
/// folder is copied to profiles.bak-<time> first.
pub fn migrate_old_pages() -> Result<String, String> {
    if opendeck_running() {
        return Err("Close OpenDeck first, then rename the pages.".into());
    }
    if old_page_count() == 0 {
        return Ok("No pages with the old SCN names.".into());
    }
    let base = crate::dirs::opendeck().join("profiles");
    let bak = base.with_file_name(format!("profiles.bak-{}", crate::now_secs()));
    copy_dir(&base, &bak).map_err(|e| format!("couldn't back up the profiles: {e}"))?;
    let settings = crate::dirs::opendeck().join("settings").join(format!("{PLUGIN}.json"));
    let (pages, refs) = rename_pages_in(&base, &settings).map_err(|e| e.to_string())?;
    let left = old_page_count();
    let mut msg = format!("Renamed {pages} page(s) from SCN to SP and updated {refs} Profile key(s) / Auto rule(s). Backup: {}", bak.display());
    if left > 0 {
        msg.push_str(&format!(" {left} page(s) kept the SCN name because the SP name was already taken."));
    }
    Ok(msg)
}

/// Both deck migrations (installers and `--migrate-deck`): old keys onto the grouped actions,
/// old "SCN" page names to "SP", then the power dials into weapons, engines, shields order.
pub fn migrate_deck() -> Result<String, String> {
    let keys = migrate_old_keys()?;
    let pages = migrate_old_pages()?;
    let pips = migrate_pip_order()?;
    Ok(format!("{keys}\n{pages}\n{pips}"))
}

/// Left to right, as the game's power screen: weapons, engines, shields.
const PIP_ORDER: [&str; 3] = ["pips_weapons", "pips_engines", "pips_shields"];

/// Put a page's power dials in PIP_ORDER, in the places they already hold (a page with engines
/// and shields keeps them where they are, in that order). True when something moved.
fn order_pips(page: &mut Value) -> bool {
    let Some(dials) = page.get_mut("sliders").and_then(Value::as_array_mut) else { return false };
    let which = |d: &Value| d.pointer("/settings/which").and_then(Value::as_str).map(str::to_string);
    let at: Vec<usize> = (0..dials.len()).filter(|&i| which(&dials[i]).map(|w| PIP_ORDER.contains(&w.as_str())).unwrap_or(false)).collect();
    // sort the dials themselves, not their names: a page can have two of the same kind
    let mut want = at.clone();
    want.sort_by_key(|&i| which(&dials[i]).and_then(|w| PIP_ORDER.iter().position(|p| *p == w)));
    if want == at {
        return false;
    }
    // move each dial whole (its settings and look go with it)
    let moved: Vec<Value> = want.iter().map(|&i| dials[i].clone()).collect();
    for (&i, mut d) in at.iter().zip(moved) {
        if let Some(c) = d.get_mut("context") {
            *c = Value::String(format!("Encoder.{i}.0"));
        }
        dials[i] = d;
    }
    true
}

fn pip_pages() -> Vec<PathBuf> {
    let base = crate::dirs::opendeck().join("profiles");
    let mut out = Vec::new();
    for deck in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(deck.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().map(|e| e == "json").unwrap_or(false) {
                let needs = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|mut v| order_pips(&mut v)).unwrap_or(false);
                if needs {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Reorder the power dials on every page that has them out of order (OpenDeck closed; backup).
pub fn migrate_pip_order() -> Result<String, String> {
    let pages = pip_pages();
    if pages.is_empty() {
        return Ok("Power dials already in weapons, engines, shields order.".into());
    }
    if opendeck_running() {
        return Err("Close OpenDeck first, then reorder the power dials.".into());
    }
    let base = crate::dirs::opendeck().join("profiles");
    let bak = base.with_file_name(format!("profiles.bak-{}", crate::now_secs()));
    copy_dir(&base, &bak).map_err(|e| format!("couldn't back up the profiles: {e}"))?;
    for p in &pages {
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        order_pips(&mut v);
        crate::dirs::save(p, serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    Ok(format!("Power dials put in weapons, engines, shields order on {} page(s). Backup: {}", pages.len(), bak.display()))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()))?;
        } else {
            std::fs::copy(&p, to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// A page name free on every deck being built, so the same name switches all decks at once.
fn free_name(dirs: &[PathBuf], base: &str) -> String {
    let free = |n: &str| dirs.iter().all(|d| !d.join(format!("{n}.json")).exists());
    if free(base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base} {n}")).find(|n| free(n)).unwrap()
}

/// Build the profile JSON for one page.
fn page_json(m: &Value, keys: &[K], count: usize, dials: &[Dl], names: &[(&str, String)]) -> Value {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let k = keys.get(i).copied().unwrap_or(Empty);
        let (suffix, settings) = match k {
            A(s) => (s, json!({})),
            W(s, w) => (s, json!({ "which": w })),
            Go(id) => match names.iter().find(|(p, _)| *p == id) {
                Some((_, n)) => ("profile", json!({ "which": n })),
                None => {
                    out.push(Value::Null); // that page wasn't built: leave the key free
                    continue;
                }
            },
            Empty => {
                out.push(Value::Null);
                continue;
            }
        };
        match action_json(m, suffix) {
            Some(action) => {
                let st = action["states"][0].clone();
                out.push(json!({
                    "action": action,
                    "children": null,
                    "context": format!("Keypad.{i}.0"),
                    "current_state": 0,
                    "settings": settings,
                    "states": [st],
                }));
            }
            None => out.push(Value::Null), // older plugin without this action
        }
    }
    let sliders: Vec<Value> = dials
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let (suffix, which) = match d {
                DF(w) => ("dial", *w),
                DR(g) => ("readout", *g),
                DN => return Value::Null,
            };
            match dial_json(m, suffix) {
                Some(action) => {
                    let st = action["states"][0].clone();
                    json!({ "action": action, "children": null, "context": format!("Encoder.{i}.0"), "current_state": 0,
                            "settings": { "which": which }, "states": [st] })
                }
                None => Value::Null, // older plugin without dials
            }
        })
        .collect();
    json!({ "infobars": [], "keys": out, "sliders": sliders })
}

/// The Auto profile rules for the pages that were made.
fn rules(names: &[(&str, String)]) -> Vec<Value> {
    let n = |id: &str| names.iter().find(|(p, _)| *p == id).map(|(_, n)| n.clone());
    let mut r = Vec::new();
    let mut add = |state: &str, role: &str, id: &str| {
        if let Some(p) = n(id) {
            r.push(json!({ "state": state, "ship": "", "career": "", "role": role, "profile": p }));
        }
    };
    // missile mode and a turret are chosen on purpose, so they win over combat
    add("missile", "", "missiles");
    add("mining_turret", "", "mining");
    add("salvage_seat", "", "salvage");
    add("turret", "", "turret");
    add("combat", "", "combat");
    add("ground_vehicle", "", "ground");
    add("on_foot", "", "onfoot");
    add("powered_off", "", "startup");
    add("takeoff", "", "flight");
    add("landed", "", "startup");
    add("pilot", "Mining", "mining");
    add("pilot", "Salvage", "salvage");
    add("pilot", "", "flight");
    r
}

/// Make the chosen pages for every device; optionally replace the Auto profile rules.
/// Returns a summary for the window.
/// `only`: the decks to build on (empty = every deck OpenDeck knows).
pub fn build(pages: &[&str], set_rules: bool, only: &[String]) -> Result<String, String> {
    if opendeck_running() {
        return Err("Close OpenDeck first (it would overwrite the new profiles when it exits).".into());
    }
    let m = manifest()?;
    let devices: Vec<(String, usize)> = devices().into_iter().filter(|(d, _)| only.is_empty() || only.contains(d)).collect();
    if devices.is_empty() {
        return Err("OpenDeck hasn't seen a device yet: start it once with your deck plugged in, then close it.".into());
    }
    let dirs: Vec<PathBuf> = devices.iter().map(|(d, _)| crate::dirs::opendeck().join("profiles").join(d)).collect();
    // one set of names for every deck (the Profile keys and the Auto rules switch all decks by name)
    let names: Vec<(&str, String)> = PAGES.iter().filter(|(id, _, _)| pages.contains(id)).map(|(id, base, _)| (*id, free_name(&dirs, base))).collect();
    let mut made = Vec::new();
    for ((device, count), dir) in devices.iter().zip(&dirs) {
        let dials = dial_count(device);
        for (id, _, _) in PAGES.iter().filter(|(id, _, _)| pages.contains(id)) {
            let name = &names.iter().find(|(p, _)| p == id).unwrap().1;
            let text = serde_json::to_string_pretty(&page_json(&m, &layout(id, *count), *count, &dials_for(id, dials), &names)).map_err(|e| e.to_string())?;
            crate::dirs::save(&dir.join(format!("{name}.json")), text).map_err(|e| e.to_string())?;
            made.push(format!("{name} ({})", model(*count, dials)));
        }
    }
    let names_all = names;
    let mut msg = format!("Made {} profile(s): {}.", made.len(), made.join(", "));
    if set_rules {
        let file: PathBuf = crate::dirs::opendeck().join("settings").join(format!("{PLUGIN}.json"));
        let mut settings: Value = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}));
        if file.exists() {
            let _ = std::fs::copy(&file, file.with_extension("json.bak"));
        }
        settings["rules"] = Value::Array(rules(&names_all));
        settings["paused"] = json!(false);
        if settings.get("idle_profile").is_none() {
            settings["idle_profile"] = json!("Default");
        }
        crate::dirs::save(&file, settings.to_string()).map_err(|e| e.to_string())?;
        msg.push_str(" Auto profile rules set (your old rules are saved as a .bak file).");
    }
    msg.push_str(" Start OpenDeck to use them.");
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_dials_go_weapons_engines_shields() {
        let d = |w: &str, i: usize| json!({ "context": format!("Encoder.{i}.0"), "settings": { "which": w, "look": i } });
        // the old Flight layout: engines, shields, weapons, then readouts
        let mut page = json!({ "sliders": [d("pips_engines", 0), d("pips_shields", 1), d("pips_weapons", 2), d("travel", 3), null] });
        assert!(order_pips(&mut page));
        let w: Vec<&str> = page["sliders"].as_array().unwrap().iter().map(|x| x.pointer("/settings/which").and_then(Value::as_str).unwrap_or("")).collect();
        assert_eq!(w, ["pips_weapons", "pips_engines", "pips_shields", "travel", ""]);
        assert_eq!(page["sliders"][0]["context"], "Encoder.0.0");
        assert_eq!(page["sliders"][0]["settings"]["look"], 2, "the dial moves whole");
        assert!(!order_pips(&mut page), "already in order");
        // Mining: engines and shields in places 2 and 3 stay put
        let mut mining = json!({ "sliders": [d("laserpower", 0), d("zoom", 1), d("pips_engines", 2), d("pips_shields", 3)] });
        assert!(!order_pips(&mut mining));
        // shields before weapons elsewhere on a page: swapped into those places
        let mut combat = json!({ "sliders": [d("pips_shields", 0), d("defence", 1), d("pips_weapons", 2)] });
        assert!(order_pips(&mut combat));
        assert_eq!(combat["sliders"][0]["settings"]["which"], "pips_weapons");
        assert_eq!(combat["sliders"][2]["settings"]["which"], "pips_shields");
        assert_eq!(combat["sliders"][2]["context"], "Encoder.2.0");
        // two dials of one kind: both are kept, in the order they were
        let mut twice = json!({ "sliders": [d("pips_shields", 0), d("pips_weapons", 1), d("pips_shields", 2)] });
        assert!(order_pips(&mut twice));
        let looks: Vec<i64> = twice["sliders"].as_array().unwrap().iter().filter_map(|x| x["settings"]["look"].as_i64()).collect();
        assert_eq!(looks, [1, 0, 2]);
    }

    #[test]
    fn old_keys_move_to_grouped_actions() {
        let acts: Vec<Value> = ["ship", "status", "character", "info", "connection"]
            .iter()
            .map(|s| json!({ "UUID": format!("{PREFIX}{s}"), "Name": s, "Icon": format!("icons/{s}"), "States": [{}] }))
            .collect();
        let m = json!({ "Actions": acts });
        let key = |suffix: &str, which: &str| json!({ "action": { "uuid": format!("{PREFIX}{suffix}") }, "settings": { "which": which, "look": "hud" } });
        let mut page = json!({ "keys": [key("power", "engines"), key("fuel", "quantum"), key("vital", ""), key("perf", "ping"), key("ship", "gear"), Value::Null,
            { "action": { "uuid": "opendeck.multiaction" }, "children": [key("warning", "radr")] }] });
        assert_eq!(count_old(&page), 5);
        assert_eq!(move_keys(&mut page, &m), 5);
        assert_eq!(count_old(&page), 0);
        let k = page["keys"].as_array().unwrap();
        assert_eq!(k[0]["action"]["uuid"], format!("{PREFIX}ship"));
        assert_eq!(k[0]["settings"]["which"], "pwr_engines");
        assert_eq!(k[1]["action"]["uuid"], format!("{PREFIX}status"));
        assert_eq!(k[2]["settings"]["which"], "health");
        assert_eq!(k[3]["settings"]["which"], "ping");
        assert_eq!(k[3]["settings"]["look"], "hud", "other settings are kept");
        assert_eq!(k[4]["settings"]["which"], "gear", "keys on current actions are left alone");
        assert_eq!(k[6]["children"][0]["action"]["uuid"], format!("{PREFIX}status"));
    }

    /// Chosen on purpose, missile mode and a turret come before "In combat".
    #[test]
    fn turret_and_missiles_before_combat() {
        let names: Vec<(&str, String)> = ["missiles", "combat", "turret", "flight"].iter().map(|p| (*p, format!("SP {p}"))).collect();
        let order: Vec<String> = rules(&names).iter().map(|r| r["state"].as_str().unwrap().to_string()).collect();
        let at = |s: &str| order.iter().position(|x| x == s).unwrap();
        assert!(at("missile") < at("combat") && at("turret") < at("combat"), "{order:?}");
    }

    #[test]
    fn pages_and_rules() {
        // a minimal manifest with the actions the pages use
        let suffixes = ["auto", "ship", "profile", "status", "character", "info", "connection"];
        let acts: Vec<Value> = suffixes.iter().map(|s| json!({ "UUID": format!("{PREFIX}{s}"), "Name": s, "Icon": format!("icons/{s}") })).collect();
        let m = json!({ "Actions": acts });
        let names = vec![("flight", "SP Flight".to_string()), ("combat", "SP Combat 2".to_string())];
        let p = page_json(&m, &layout("combat", 15), 15, &[], &names); // combat page
        let keys = p["keys"].as_array().unwrap();
        assert_eq!(keys.len(), 15);
        assert_eq!(keys[0]["action"]["uuid"], "com.scforge.netmon.auto");
        assert_eq!(keys[0]["context"], "Keypad.0.0");
        assert_eq!(keys[2]["settings"]["which"], "panic");
        assert_eq!(keys[14]["action"]["uuid"], "com.scforge.netmon.profile");
        assert_eq!(keys[14]["settings"]["which"], "SP Flight");
        // a 6-key deck gets the first six
        assert_eq!(page_json(&m, &layout("startup", 6), 6, &[], &names)["keys"].as_array().unwrap().len(), 6);
        // a 32-key deck gets the 8 x 4 layout: all keys placed in reading order, page switches
        // bottom right, and a switch to a page that wasn't built is left free
        let xl = page_json(&m, &layout("combat", 32), 32, &[], &names);
        let k = xl["keys"].as_array().unwrap();
        assert_eq!(k.len(), 32);
        assert_eq!(k[8]["settings"]["which"], "shfront", "row 2 starts with the shield faces");
        assert_eq!(k[8]["context"], "Keypad.8.0");
        assert_eq!(k[29]["settings"]["which"], "SP Flight");
        assert!(k[28].is_null(), "Startup wasn't built: its switch key stays free");
        assert!(k.iter().filter(|x| !x.is_null()).count() >= 28);
        let r = rules(&names);
        assert_eq!(r[0]["profile"], "SP Combat 2");
        assert!(r.iter().any(|x| x["state"] == "pilot" && x["role"] == "" && x["profile"] == "SP Flight"));
    }

    #[test]
    fn plus_xl_and_plus_grids() {
        // + XL (9 x 4): the 32-key page keeps its rows and columns, the ninth column is filled,
        // and the page switches stay on the bottom row
        let xl = layout("combat", 36);
        let p32 = layout("combat", 32);
        for r in 0..4 {
            for c in 0..8 {
                assert!(xl[r * 9 + c] == p32[r * 8 + c], "combat r{r} c{c}");
            }
            assert!(xl[r * 9 + 8] != Empty, "ninth column r{r}");
        }
        assert!(matches!(xl[3 * 9 + 8], Go(_)));
        // + (4 x 2): the 15-key page's top-left block, Auto first
        let plus = layout("flight", 8);
        let p15 = layout("flight", 15);
        assert!(plus[0] == p15[0] && plus[4] == p15[5] && plus[3] == p15[3]);
        assert_eq!(grid(36), (9, 4));
        assert_eq!(model(36, 6), "Stream Deck + XL");
        assert_eq!(model(15, 0), "Stream Deck");
        // pages for a deck with dials carry its dials, from the real manifest
        let m: Value = serde_json::from_str(include_str!("../opendeck/com.scforge.netmon.sdPlugin/manifest.json")).unwrap();
        let p = page_json(&m, &layout("mining", 36), 36, &dials_for("mining", 6), &[]);
        let sl = p["sliders"].as_array().unwrap();
        assert_eq!(sl.len(), 6);
        assert_eq!(sl[0]["context"], "Encoder.0.0");
        assert_eq!(sl[0]["action"]["uuid"], "com.scforge.netmon.dial");
        assert_eq!(sl[0]["settings"]["which"], "laserpower");
        assert_eq!(sl[0]["action"]["controllers"][0], "Encoder");
        assert_eq!(sl[0]["action"]["encoder"]["layout"], "layouts/strip.json");
        assert_eq!(sl[4]["action"]["uuid"], "com.scforge.netmon.readout");
        // a + (4 dials) gets the first four; a deck without dials none
        assert_eq!(dials_for("mining", 4).len(), 4);
        assert!(page_json(&m, &layout("mining", 15), 15, &dials_for("mining", 0), &[])["sliders"].as_array().unwrap().is_empty());
        // every dial names a real function / readout group
        for (_, row) in DIALS {
            for d in row {
                match d {
                    DF(w) => assert!(crate::strip::DIAL_FUNCS.iter().any(|f| f.which == *w), "{w}"),
                    DR(g) => assert!(crate::strip::READOUTS.iter().any(|(x, _)| x == g), "{g}"),
                    DN => {}
                }
            }
        }
    }

    #[test]
    fn page_names_are_shared_between_decks() {
        let base = std::env::temp_dir().join(format!("sp-names-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("SP Combat.json"), "{}").unwrap();
        // taken on one deck: both get the same numbered name
        assert_eq!(free_name(&[a.clone(), b.clone()], "SP Combat"), "SP Combat 2");
        // building only the new deck reuses the name the old deck already has
        assert_eq!(free_name(&[b.clone()], "SP Combat"), "SP Combat");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn every_page_key_is_real() {
        let ids: Vec<&str> = PAGES.iter().map(|(id, _, _)| *id).collect();
        assert!(ids.contains(&"onfoot") && ids.contains(&"ground"));
        for (id, _, _) in PAGES {
            for n in [6, 8, 15, 32, 36] {
                let keys = layout(id, n);
                assert_eq!(keys.len(), n);
                for k in keys.iter().copied() {
                    match k {
                        W(a @ ("ship" | "foot"), w) => assert!(crate::opendeck::func_known(a, w), "{id}/{n}: {a} {w}"),
                        Go(p) => assert!(ids.contains(&p), "{id}/{n}: Go({p})"),
                        _ => {}
                    }
                }
                // no function twice on one page
                let mut seen: Vec<(&str, &str)> = keys.iter().filter_map(|k| if let W(a, w) = k { Some((*a, *w)) } else { None }).collect();
                let all = seen.len();
                seen.sort();
                seen.dedup();
                assert_eq!(all, seen.len(), "{id}/{n} repeats a key");
            }
        }
        // the queued swaps
        let has = |id: &str, n: usize, a: &str, w: &str| layout(id, n).iter().any(|k| matches!(k, W(x, y) if *x == a && *y == w));
        assert!(has("flight", 15, "ship", "starmap") && !has("flight", 15, "info", "location"));
        assert!(has("mining", 15, "ship", "scan") && !has("mining", 15, "info", "location"));
        let sal = layout("salvage", 15);
        let up = sal.iter().position(|k| matches!(k, W(_, "spacingup"))).unwrap();
        assert!(matches!(sal[up + 1], W(_, "spacingdown")) && up % 5 != 4, "spacing buttons side by side");
        let names: Vec<(&str, String)> = ids.iter().map(|i| (*i, i.to_string())).collect();
        let r = rules(&names);
        let pos = |s: &str| r.iter().position(|x| x["state"] == s).unwrap();
        assert!(pos("ground_vehicle") < pos("pilot") && r[pos("on_foot")]["profile"] == "onfoot");
        assert!(pos("missile") < pos("combat") && r[pos("missile")]["profile"] == "missiles");
    }

    #[test]
    fn never_overwrites() {
        let dir = std::env::temp_dir().join(format!("scnm-deck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(std::slice::from_ref(&dir), "SP Flight"), "SP Flight");
        std::fs::write(dir.join("SP Flight.json"), "{}").unwrap();
        std::fs::write(dir.join("SP Flight 2.json"), "{}").unwrap();
        assert_eq!(free_name(std::slice::from_ref(&dir), "SP Flight"), "SP Flight 3");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_scn_names_map_to_sp() {
        assert_eq!(renamed_page("SCN Combat").as_deref(), Some("SP Combat"));
        assert_eq!(renamed_page("SCN On foot 3").as_deref(), Some("SP On foot 3"));
        assert_eq!(renamed_page("SCN Combatx"), None);
        assert_eq!(renamed_page("SCN Combat copy"), None, "a name the user made up stays");
        assert_eq!(renamed_page("SCN Stuff"), None);
        assert_eq!(renamed_page("Combat"), None);
        assert_eq!(renamed_page("SCMON"), None);
    }

    #[test]
    fn old_pages_are_renamed_with_their_keys_and_rules() {
        let root = std::env::temp_dir().join(format!("scnm-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (a, b) = (root.join("profiles/deckA"), root.join("profiles/deckB"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let go = |w: &str| json!({ "action": { "uuid": format!("{PREFIX}profile") }, "settings": { "which": w } });
        let page = json!({ "keys": [go("SCN Flight"), go("SCN Combat 2"), go("Combat"), { "action": { "uuid": format!("{PREFIX}info") }, "settings": { "which": "location" } }] });
        std::fs::write(a.join("SCN Startup.json"), page.to_string()).unwrap();
        std::fs::write(a.join("SCN Combat 2.json"), "{}").unwrap();
        std::fs::write(a.join("Combat.json"), page.to_string()).unwrap(); // the user's own page
        std::fs::write(b.join("SCN Flight.json"), "{}").unwrap();
        std::fs::write(b.join("SCN Mining.json"), "{}").unwrap();
        std::fs::write(b.join("SP Mining.json"), "{}").unwrap(); // new name already taken
        std::fs::write(root.join("profiles/deckA.json"), r#"{"selected_profile":"SCN Startup"}"#).unwrap();
        std::fs::write(root.join("profiles/deckB.json"), r#"{"selected_profile":"Default"}"#).unwrap();
        let settings = root.join("plugin.json");
        let rules = json!({ "idle_profile": "SCN Startup", "paused": false, "rules": [
            { "state": "combat", "profile": "SCN Combat 2" }, { "state": "pilot", "profile": "SCN Flight" }, { "state": "x", "profile": "Combat" }] });
        std::fs::write(&settings, rules.to_string()).unwrap();

        let (pages, refs) = rename_pages_in(&root.join("profiles"), &settings).unwrap();
        assert_eq!(pages, 3);
        assert!(a.join("SP Startup.json").exists() && !a.join("SCN Startup.json").exists());
        assert!(a.join("SP Combat 2.json").exists() && b.join("SP Flight.json").exists());
        assert!(b.join("SCN Mining.json").exists(), "kept: SP Mining was taken");
        let rd = |p: &Path| serde_json::from_str::<Value>(&std::fs::read_to_string(p).unwrap()).unwrap();
        for p in [a.join("SP Startup.json"), a.join("Combat.json")] {
            let k = rd(&p);
            assert_eq!(k["keys"][0]["settings"]["which"], "SP Flight");
            assert_eq!(k["keys"][1]["settings"]["which"], "SP Combat 2");
            assert_eq!(k["keys"][2]["settings"]["which"], "Combat");
            assert_eq!(k["keys"][3]["settings"]["which"], "location");
        }
        assert_eq!(rd(&root.join("profiles/deckA.json"))["selected_profile"], "SP Startup");
        assert_eq!(rd(&root.join("profiles/deckB.json"))["selected_profile"], "Default");
        let s = rd(&settings);
        assert_eq!(s["idle_profile"], "SP Startup");
        assert_eq!(s["rules"][0]["profile"], "SP Combat 2");
        assert_eq!(s["rules"][1]["profile"], "SP Flight");
        assert_eq!(s["rules"][2]["profile"], "Combat");
        assert_eq!(refs, 4 + 1 + 3);
        assert_eq!(rename_pages_in(&root.join("profiles"), &settings).unwrap(), (0, 0), "second run does nothing");
        let _ = std::fs::remove_dir_all(&root);
    }
}
