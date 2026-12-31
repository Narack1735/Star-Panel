//! Native desktop window (`--app`): a cockpit view of the game's local Game Telemetry.
//!
//! Shows only game and character data from the TelemetryStream, plus one pill for the
//! link state. The monitor thread still runs in the background, because it decides when
//! the game's port is open; its network details are not shown here (use --gui for those).

use crate::names::Tool;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{
    self, pos2, Align, Align2, Color32, CornerRadius, FontId, Frame, Label, Layout, Margin, Pos2, Rect, RichText,
    Sense, Shape, Stroke, Ui, Vec2,
};
use serde_json::Value;

use crate::{telemetry, Monitor};

// the Refinery view (top-bar pill), a child module so it can use the helpers below
#[path = "wikelo_ui.rs"]
mod wikelo_ui;
#[path = "storage_ui.rs"]
mod storage_ui;
#[path = "keybinds_ui.rs"]
mod keybinds_ui;
#[path = "refinery_ui.rs"]
mod refinery_ui;
#[path = "voice_ui.rs"]
mod voice_ui;
#[path = "craft_list_ui.rs"]
mod craft_list_ui;
#[path = "blueprints_ui.rs"]
mod blueprints_ui;

// ---------------------------------------------------------------- palette

const BG: Color32 = Color32::from_rgb(0x07, 0x0b, 0x11);
const CARD: Color32 = Color32::from_rgb(0x11, 0x1a, 0x25);
const INSET: Color32 = Color32::from_rgb(0x0e, 0x15, 0x1e);
const TRACK: Color32 = Color32::from_rgb(0x0a, 0x10, 0x18);
pub(crate) const LINE: Color32 = Color32::from_rgb(0x1e, 0x2b, 0x3b);
pub(crate) const LINE2: Color32 = Color32::from_rgb(0x2a, 0x3a, 0x4e);
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xd8, 0xe1, 0xec);
pub(crate) const DIM: Color32 = Color32::from_rgb(0x7d, 0x8c, 0xa0);
const FAINT: Color32 = Color32::from_rgb(0x56, 0x65, 0x7a);
pub(crate) const BLUE: Color32 = Color32::from_rgb(0x3a, 0xa8, 0xe8);
pub(crate) const BLUE_TXT: Color32 = Color32::from_rgb(0x7f, 0xd0, 0xff);
pub(crate) const BLUE_BG: Color32 = Color32::from_rgb(0x0f, 0x24, 0x33);
pub(crate) const BLUE_LINE: Color32 = Color32::from_rgb(0x23, 0x50, 0x6e);
pub(crate) const OK: Color32 = Color32::from_rgb(0x3d, 0xdc, 0x97);
const OK_LINE: Color32 = Color32::from_rgb(0x1f, 0x5a, 0x43);
pub(crate) const WARN: Color32 = Color32::from_rgb(0xf5, 0xb9, 0x42);
const WARN_LINE: Color32 = Color32::from_rgb(0x6a, 0x50, 0x20);
pub(crate) const BAD: Color32 = Color32::from_rgb(0xff, 0x5d, 0x6c);
const BAD_BG: Color32 = Color32::from_rgb(0x7a, 0x1f, 0x2a);
const HEART: Color32 = Color32::from_rgb(0xff, 0x7a, 0x88);
const VIOLET: Color32 = Color32::from_rgb(0xb1, 0x8c, 0xff);
const HULL: Color32 = Color32::from_rgb(0x18, 0x22, 0x2e);
const HULL_LINE: Color32 = Color32::from_rgb(0x4a, 0x65, 0x80);


// ---------------------------------------------------------------- JSON helpers

fn f(v: &Value, p: &str) -> f64 {
    v.pointer(p).and_then(Value::as_f64).unwrap_or(0.0)
}
fn b(v: &Value, p: &str) -> bool {
    v.pointer(p).and_then(Value::as_bool).unwrap_or(false)
}
fn i(v: &Value, p: &str) -> i64 {
    v.pointer(p).and_then(Value::as_i64).unwrap_or(0)
}
fn s<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(Value::as_str).unwrap_or("")
}
fn has(v: &Value, p: &str) -> bool {
    v.pointer(p).map(|x| !x.is_null()).unwrap_or(false)
}
fn arr<'a>(v: &'a Value, p: &str) -> &'a [Value] {
    v.pointer(p).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}
fn name(list: &[&'static str], idx: i64) -> &'static str {
    list.get(idx as usize).copied().unwrap_or("?")
}
/// Warning light state, forced to OFF (2) when the ship's power plant is off: the game keeps
/// sending PWR/PROX/HIT/MISL as lit on a powered-down ship even though the real panel is dark.
fn annunciator(v: &Value, key: &str) -> i64 {
    let powered = !has(v, "/power") || b(v, "/power/powerplants");
    if !powered {
        return 2;
    }
    if key == "boost" {
        return boost_light(v);
    }
    i(v, &format!("/annunciators/{key}"))
}

/// BOOST light from the boost state: 1 green = ready (reserve full), 4 yellow = engaged or
/// recharging, 6 red = critical, 0 dark = no boost data.
fn boost_light(v: &Value) -> i64 {
    let p = "/flight/instruments/boost";
    if !has(v, p) {
        return 0;
    }
    if b(v, &format!("{p}/critical")) {
        6
    } else if b(v, &format!("{p}/engaged")) || f(v, &format!("{p}/reserves")) < 0.995 {
        4
    } else {
        1
    }
}

fn frac(v: &Value, p: &str) -> f64 {
    let max = f(v, &format!("{p}/max"));
    if max > 0.0 {
        (f(v, &format!("{p}/current")) / max).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

const LOCOMOTION: &[&str] = &["–", "On foot", "EVA", "Seated"];
const CREW: &[&str] = &["–", "Pilot", "Gunner", "Crew"];
const VTYPE: &[&str] = &["–", "Spaceship", "Ground vehicle", "Grav-lev", "Boat"];
const DEPLOY: &[&str] = &["–", "Up", "Deploying", "Down", "Retracting"];
const DOOR: &[&str] = &["Not reported", "Open", "Closed"];
const LOCK: &[&str] = &["", "unlocked", "locked"];
const CM: &[&str] = &["Other", "Decoys", "Noise"];
const ANNUNCIATORS: [&str; 11] = ["pwr", "wpn", "thr", "shld", "cool", "qdrv", "radr", "prox", "hit", "misl", "boost"];
const POWER: [(&str, &str); 9] = [
    ("Plant", "powerplants"),
    ("Engine", "engines"),
    ("Weapon", "weapons"),
    ("Shield", "shield_generators"),
    ("Emitter", "shield_emitters"),
    ("Cooler", "coolers"),
    ("Sensor", "sensors"),
    ("Life", "life_support"),
    ("Gravity", "gravity_generators"),
];
const ASSIST: [(&str, &str); 12] = [
    ("Coupled", "ifcs_coupled"),
    ("Cruise", "ifcs_cruise_mode"),
    ("G-safe", "ifcs_g_safe"),
    ("ESP", "ifcs_esp"),
    ("Limiter", "ifcs_speed_limiter"),
    ("Prox", "ifcs_proximity_assist"),
    ("Prox landing", "ifcs_proximity_assist_landing"),
    ("Stability", "ifcs_stability"),
    ("Grav comp", "ifcs_gravity_compensation"),
    ("Wind comp", "ifcs_wind_compensation"),
    ("IFCS core", "ifcs_core"),
    ("Cmd behaviour", "ifcs_command_behaviour"),
];

fn thousands(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

// ---------------------------------------------------------------- app

struct Cockpit {
    state: Arc<Mutex<String>>,
    live: Arc<Mutex<telemetry::Live>>,
    snap: Value,
    ship_images: crate::ships::ShipImages,
    character: Option<egui::TextureHandle>,
    turret_pic: Option<egui::TextureHandle>,
    mining_turret_pic: Option<egui::TextureHandle>,
    salvage_turret_pic: Option<egui::TextureHandle>,
    /// RADR light was lit on the previous frame (beep only when it comes on)
    radr_lit: bool,
    /// RADR light on since (the alert waits until it has been on for LIGHT_HOLD)
    radr_since: Option<std::time::Instant>,
    /// a threat alert caused by a warning light, waiting for the light to hold: (line, danger, reason, since)
    pending_alert: Option<(&'static str, bool, String, std::time::Instant)>,
    sound_on: bool,
    sound_toggle_clicked: bool,
    insights: crate::smart::Insights,
    patch: crate::patch::Patch,
    /// a newer Star-Panel on GitHub
    update: crate::update::Update,
    /// the installed OpenDeck plugin, when it's older than this window
    plugin: crate::plugin::Plugin,
    session: crate::session::Session,
    demo_summary_shown: bool, // SC_NETMON_DEMO=summary
    /// when StarCitizen.exe was first seen without its telemetry port (for the restart hint)
    game_no_port_since: Option<std::time::Instant>,
    port_hint_dismissed: bool,
    /// the Telemetry check window, and what it says (looked at once a second)
    check_open: bool,
    check: Option<(std::time::Instant, Vec<Check>)>,
    /// the passphrase being pasted, and what came of it
    phrase: (String, &'static str),
    /// the game PC's address as typed, and what saving it said
    game_pc: (String, &'static str),
    deck: DeckBuilder,
    autosize: AutoSize,
    top_height: f32,
    // voice callouts and notices
    voice_open: bool,
    toast: Option<(String, std::time::Instant)>,
    was: Was,
    /// compact always-on-top overlay instead of the full window
    overlay: bool,
    overlay_alpha: f32,
    overlay_toggle: bool,
    overlay_applied: Option<bool>,
    /// the Refinery view and the running refinery jobs
    refinery: refinery_ui::RefineryUi,
    /// the Blueprints view (and the log watcher behind it)
    blueprints: blueprints_ui::BlueprintsUi,
    wikelo: wikelo_ui::WikeloUi,
    store: storage_ui::StorageUi, // the Storage page
    keybinds: keybinds_ui::KeybindsUi, // the Keybinds page
    map: crate::map_view::MapView,
    /// the Voice view, and voice control itself
    voice: voice_ui::VoiceUi,
    /// your arrangement of the panels, and the interface scale
    layouts: crate::layout::Layouts,
    /// Arrange mode
    arrange: Arrange,
    /// Star-Panel on a phone or tablet, and its settings window
    web: crate::web::Web,
    web_open: bool,
    /// the ship whose picture the web page has
    web_ship: String,
    /// the About this ship popup
    about_open: bool,
    /// where the top bar's buttons begin (last frame), so a long ship name stops short of them
    pills_left: f32,
}

/// Arrange mode: moving panels between columns, hiding them, columns 1 or 2 wide.
#[derive(Default)]
struct Arrange {
    on: bool,
    /// the situation being arranged
    situation: &'static str,
    /// the panel being dragged
    dragging: Option<String>,
    /// this frame's panels and columns, for where a drop lands
    panels: Vec<(usize, usize, Rect)>,
    columns: Vec<Rect>,
    shelf: Option<Rect>,
}

/// What a panel needs to draw itself.
struct PanelCtx<'a> {
    live: &'a Value,
    data: &'a Data<'a>,
    ride: Option<crate::names::Ride>,
    ship_tex: Option<&'a egui::TextureHandle>,
    situation: &'static str,
    full_y: f32,
}

/// Debug aid: with SC_NETMON_SCREENSHOT=<file.png> set, save one picture of the window
/// after a few seconds and quit (used to check the look without a screen-capture tool).
pub(crate) fn debug_screenshot(ctx: &egui::Context) {
    let Some(path) = std::env::var_os("SC_NETMON_SCREENSHOT") else { return };
    ctx.request_repaint();
    let t = ctx.input(|i| i.time);
    // SC_NETMON_SCREENSHOT_HEIGHT=<px>: make the window taller for the shot (to see below the fold)
    if let Some(h) = std::env::var("SC_NETMON_SCREENSHOT_HEIGHT").ok().and_then(|v| v.parse::<f32>().ok()) {
        if t < 1.0 {
            // SC_NETMON_SCREENSHOT_WIDTH=<px>: and wider (to see a big monitor's layout)
            let w = std::env::var("SC_NETMON_SCREENSHOT_WIDTH").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1280.0);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w, h)));
        }
    }
    let asked = egui::Id::new("shot-asked");
    // SC_NETMON_SCREENSHOT_AT=<seconds>: take the shot later (e.g. after several auto-size rounds)
    let at = std::env::var("SC_NETMON_SCREENSHOT_AT").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(6.0);
    if t > at && !ctx.data(|d| d.get_temp::<bool>(asked).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(asked, true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
    }
    let shot = ctx.input(|i| {
        i.raw.events.iter().find_map(|e| match e {
            egui::Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(img) = shot {
        let [w, h] = img.size;
        let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
            let _ = buf.save(&path);
        }
        // close the window normally (exiting the process here raced Wayland's reader thread)
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Last frame's state of things that trigger a callout when they change.
#[derive(Default)]
struct Was {
    radiation: bool,
    quantum: bool,
    /// the quantum drive's state as the game last said it (5.0: 3 aligning, 4 travelling)
    qt_state: Option<i64>,
    qt_ready: bool,
    connected: bool,
}

/// The quantum callouts as the drive's state changes: "Aligning for quantum" as it starts to align.
/// Nothing as it jumps: the ship itself announces quantum travel.
fn quantum_lines(before: Option<i64>, now: Option<i64>, _was_quantum: bool, _quantum: bool) -> Vec<&'static str> {
    match now {
        Some(3) if before != Some(3) => vec!["quantum_aligning"],
        _ => vec![],
    }
}

#[cfg(test)]
mod per_row_tests {
    use super::per_row;

    #[test]
    fn rows_follow_the_room() {
        // a 1-wide column: 3 x 3 for power and operator mode, the warning lights on two rows
        assert_eq!(per_row(296.0, 46.0, &[9, 3]), 3);
        assert_eq!(per_row(296.0, 38.0, &[11, 6]), 6);
        // today's 2-wide centre in a 1280 window: one row each, as before
        assert_eq!(per_row(510.0, 46.0, &[9, 3]), 9);
        assert_eq!(per_row(510.0, 38.0, &[11, 6]), 11);
        // too narrow for any: the last choice
        assert_eq!(per_row(100.0, 46.0, &[9, 3]), 3);
    }
}

#[cfg(test)]
mod on_time_tests {
    use super::*;

    fn jump(state: i64, dest: &str, eta: f64) -> Value {
        serde_json::json!({ "quantum_travel": { "state": state, "destination": { "display_name": dest }, "eta_seconds": eta } })
    }

    #[test]
    fn on_time_tight_or_late_only_for_the_objectives_place() {
        // 14 min left, 2 min jump, 3 min to land: 9 min to spare
        let (c, head, _) = on_time(&jump(4, "Everus Harbor", 120.0), "Drop off at Everus Harbor", 840.0).unwrap();
        assert_eq!((c, head.as_str()), (OK, "On time: about 9 min to spare"));
        let (c, head, _) = on_time(&jump(4, "Everus Harbor", 120.0), "Drop off at Everus Harbor", 340.0).unwrap();
        assert_eq!((c, head.as_str()), (WARN, "Tight: under a minute to spare"));
        let (c, head, _) = on_time(&jump(3, "Everus Harbor", 120.0), "Drop off at Everus Harbor", 180.0).unwrap();
        assert_eq!((c, head.as_str()), (BAD, "Won't make it: ~2 min short"));
        // another place, no jump, or a name that's only part of a word: nothing
        assert!(on_time(&jump(4, "Hurston", 120.0), "Drop off at Everus Harbor", 840.0).is_none());
        assert!(on_time(&jump(1, "Everus Harbor", 120.0), "Drop off at Everus Harbor", 840.0).is_none());
        assert!(on_time(&jump(4, "Area", 60.0), "Go to Area18", 840.0).is_none());
    }
}

#[cfg(test)]
mod quantum_line_tests {
    use super::quantum_lines;

    #[test]
    fn aligning_once_and_nothing_on_the_jump() {
        let mut was = (None, false);
        let mut heard = Vec::new();
        // idle, aligning (a few frames), travelling (a few frames), cooldown, idle
        for (state, quantum) in [(2, false), (3, true), (3, true), (4, true), (4, true), (5, false), (2, false)] {
            heard.extend(quantum_lines(was.0, Some(state), was.1, quantum));
            was = (Some(state), quantum);
        }
        assert_eq!(heard, ["quantum_aligning"]);
        // the jump itself is the ship's to announce
        assert!(quantum_lines(Some(2), Some(4), false, true).is_empty());
        assert!(quantum_lines(None, None, false, true).is_empty());
    }
}

/// How long a warning light must stay on before it makes a sound.
const LIGHT_HOLD: std::time::Duration = std::time::Duration::from_millis(1250);

/// Threat reasons that come straight from a warning light (missile, hit, radar, proximity).
fn from_light(reason: &str) -> bool {
    let r = reason.to_lowercase();
    r.starts_with("missile") || r.starts_with("taking hits") || r.starts_with("radar") || r.starts_with("proximity")
}

/// The voice line for a threat reason (falls back to "warning" / "danger").
fn threat_line(reason: &str, danger: bool) -> &'static str {
    let r = reason.to_lowercase();
    if r.contains("missile warning") {
        "missile_warning"
    } else if r.contains("missile") {
        "missile_lock"
    } else if r.starts_with("rear shields") {
        "rear_shields_down"
    } else if r.starts_with("front shields") {
        "front_shields_down"
    } else if r.starts_with("left shields") {
        "left_shields_down"
    } else if r.starts_with("right shields") {
        "right_shields_down"
    } else if r.starts_with("top shields") {
        "top_shields_down"
    } else if r.starts_with("bottom shields") {
        "bottom_shields_down"
    } else if r.contains("shields down") {
        "shields_down"
    } else if r.contains("shields dropping") {
        "shields_dropping"
    } else if r.starts_with("hull") {
        if danger { "hull_critical" } else { "hull_damage" }
    } else if r.contains("hull damage") {
        "hull_damage"
    } else if r.contains("taking hits") {
        "taking_hits"
    } else if r.contains("radar") {
        "radar_warning"
    } else if r.contains("proximity") {
        "proximity"
    } else if r.starts_with("health") {
        "health_critical"
    } else if r.contains("taking damage") {
        "taking_damage"
    } else if r.contains("crime") {
        "crime_stat_increased"
    } else if r.starts_with("oxygen") {
        "oxygen_critical"
    } else if danger {
        "danger"
    } else {
        "warning"
    }
}

/// The Deck builder dialog's state.
struct DeckBuilder {
    open: bool,
    pages: Vec<(&'static str, &'static str, bool)>,
    rules: bool,
    message: Option<(String, bool)>, // text, ok
    devices: Vec<(String, usize)>,   // decks OpenDeck knows, with their key counts
    skip: std::collections::BTreeSet<String>, // decks not to build on this time
    old_keys: usize,                 // placed keys still on the plugin's old actions
    old_pages: usize,                // deck pages still named "SCN …" (from SC NetMon)
}

impl Default for DeckBuilder {
    fn default() -> Self {
        // SC_NETMON_VIEW=deck: open, for pictures of the window
        DeckBuilder { open: std::env::var("SC_NETMON_VIEW").is_ok_and(|v| v == "deck"), pages: crate::deckbuild::page_ids().into_iter().map(|(id, n)| (id, n, true)).collect(), rules: true, message: None, devices: Vec::new(), skip: Default::default(), old_keys: 0, old_pages: 0 }
    }
}

/// On-foot character picture (data/character.png, background removed), built into the program.
const CHARACTER_PNG: &[u8] = include_bytes!("../data/character.png");

/// The turret view's picture, the same for every ship: the Hammerhead's upper turret, rendered from
/// the game's model in plain steel (data/turret.png).
const TURRET_PNG: &[u8] = include_bytes!("../data/turret.png");
/// The same for the tool turrets, each the ship's front one with its stock tool: the MOLE's for mining,
/// the MOTH's for salvage (SCFORGE Data/ship_renders/render_turret.py). No other ship has any.
const MINING_TURRET_PNG: &[u8] = include_bytes!("../data/turret_mining.png");
const SALVAGE_TURRET_PNG: &[u8] = include_bytes!("../data/turret_salvage.png");

fn load_png(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, ci, egui::TextureOptions::LINEAR))
}

pub fn run(m: Monitor, interval: u64, overlay: bool) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Star-Panel")
            .with_app_id("star-panel")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([260.0, 160.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../packaging/linux/star-panel.png")).unwrap_or_default())
            .with_transparent(true), // the overlay can be see-through
        ..Default::default()
    };
    eframe::run_native(
        "Star-Panel",
        options,
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            crate::steel::load();
            let state = Arc::new(Mutex::new(String::from("{}")));
            let live = Arc::new(Mutex::new(telemetry::Live::default()));
            let port_up = Arc::new(AtomicBool::new(false));
            telemetry::spawn(Arc::clone(&live), Arc::clone(&port_up));
            {
                let state = Arc::clone(&state);
                let ctx = cc.egui_ctx.clone();
                crate::spawn_monitor(m, interval, port_up, move |j| {
                    if let Ok(mut s) = state.lock() {
                        *s = j;
                    }
                    ctx.request_repaint();
                });
            }
            let voice = voice_ui::VoiceUi::new(&cc.egui_ctx, Arc::clone(&live), Arc::clone(&state));
            crate::read_link::serve(cc.egui_ctx.clone()); // the deck's Read terminal key
            Ok(Box::new(Cockpit {
                voice,
                state,
                live,
                snap: Value::Null,
                ship_images: crate::ships::ShipImages::new(),
                character: load_png(&cc.egui_ctx, "character", CHARACTER_PNG),
                turret_pic: load_png(&cc.egui_ctx, "turret", TURRET_PNG),
                mining_turret_pic: load_png(&cc.egui_ctx, "turret-mining", MINING_TURRET_PNG),
                salvage_turret_pic: load_png(&cc.egui_ctx, "turret-salvage", SALVAGE_TURRET_PNG),
                radr_lit: false,
                radr_since: None,
                pending_alert: None,
                sound_on: crate::alerts::sound_enabled(),
                sound_toggle_clicked: false,
                insights: crate::smart::Insights::default(),
                patch: crate::patch::Patch::new(),
                update: crate::update::Update::new(),
                plugin: crate::plugin::Plugin::default(),
                session: crate::session::Session::new(true),
                demo_summary_shown: false,
                game_no_port_since: None,
                port_hint_dismissed: false,
                check_open: std::env::var_os("SC_NETMON_CHECK").is_some(), // (pictures)
                check: None,
                phrase: Default::default(),
                game_pc: (telemetry::game_pc().unwrap_or_default(), ""),
                deck: DeckBuilder::default(),
                autosize: AutoSize::default(),
                top_height: 60.0,
                voice_open: std::env::var("SC_NETMON_VIEW").is_ok_and(|v| v == "sound"), // (screenshots)
                toast: None,
                was: Was::default(),
                overlay,
                overlay_alpha: 0.85,
                overlay_toggle: false,
                overlay_applied: None,
                refinery: refinery_ui::RefineryUi::load(),
                layouts: {
                    let l = crate::layout::Layouts::load();
                    cc.egui_ctx.set_zoom_factor(l.scale());
                    l
                },
                arrange: Arrange { situation: "ship", on: std::env::var_os("SC_NETMON_ARRANGE").is_some(), ..Default::default() }, // (pictures)
                web: crate::web::Web::new(),
                web_open: std::env::var_os("SC_NETMON_WEB").is_some(), // (pictures)
                web_ship: String::new(),
                about_open: std::env::var("SC_NETMON_VIEW").is_ok_and(|v| v == "about"),
                pills_left: f32::INFINITY,
                blueprints: blueprints_ui::BlueprintsUi::new(),
                wikelo: wikelo_ui::WikeloUi::load(),
                store: storage_ui::StorageUi::page_ui(),
                keybinds: {
                    crate::kb_backup::start(); // a copy of each channel's bindings whenever the game changes them
                    keybinds_ui::KeybindsUi::page_ui()
                },
                // SC_NETMON_VIEW=map: open on the map (pictures, and the Windows check on GitHub)
                map: crate::map_view::MapView::new(std::env::var("SC_NETMON_VIEW").is_ok_and(|v| v == "map")),
            }))
        }),
    )
}

pub(crate) fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = TRACK;
    v.override_text_color = Some(TEXT);
    // always the dark one: a desktop in light mode would bring egui's own light colours in
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(v);
    ctx.style_mut(|s| s.spacing.item_spacing = Vec2::new(8.0, 6.0));
}

/// The live sections we draw from. A section is dropped once the game stops sending it.
struct Data<'a> {
    actor: Option<&'a Value>,
    vehicle: Option<&'a Value>,
    weapons: Option<&'a Value>,
    turret: Option<&'a Value>,
}

impl Cockpit {
    /// Every full-window page shut (before one is opened).
    fn close_pages(&mut self) {
        (self.refinery.open, self.blueprints.open, self.voice.open, self.wikelo.open, self.store.open, self.map.open) = (false, false, false, false, false, false);
        self.keybinds.open = false;
    }
}

impl eframe::App for Cockpit {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.voice.shut_down();
        self.session.finish(); // closing the window mid-session still saves it
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        crate::resources::MAP_INSIDE.store(crate::map_view::INSIDE, std::sync::atomic::Ordering::Relaxed);
        if self.map.poll() {
            // a Map button: the map comes to the front
            self.close_pages();
            self.map.open = true;
        }
        self.draw(ctx);
        crate::steel::restyle(ctx);
        // last: the map view goes where its space was drawn
        self.map.sync(ctx, frame);
    }
}

impl Cockpit {
    fn draw(&mut self, ctx: &egui::Context) {
        if let Ok(raw) = self.state.lock().map(|s| s.clone()) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if v.get("now").is_some() {
                    self.snap = v;
                }
            }
        }
        self.voice.tick(ctx, &self.snap);
        // asked to read the refinery terminal by voice or a deck key: it's checked on that page
        if crate::read_link::take_show() {
            self.close_pages();
            self.refinery.open = true;
        }
        // SC_NETMON_DEMO=summary: the session summary window for a made-up two-hour session
        // (=summarymenu: with 12 minutes in menus)
        let demo = std::env::var("SC_NETMON_DEMO").unwrap_or_default();
        if demo.starts_with("summary") && !self.demo_summary_shown {
            self.demo_summary_shown = true;
            self.session = crate::session::demo_finished();
            if demo == "summarymenu" {
                self.session.menu_secs = 720.0;
            }
        }
        // SC_NETMON_DEMO=1: show the built-in 5.0 sample (seated in a ship) instead of the game,
        // to check layouts without flying
        let live = if let Some(mode) = std::env::var_os("SC_NETMON_DEMO") {
            let mut v = crate::telemetry::sample_50(true);
            // the warning lights as a Perseus sent them (PTU 5.0, 2026-12-18), with SHLD amber
            if v.pointer("/sections/vehicle/data/state/annunciators").is_none_or(Value::is_null) {
                if let Some(st) = v.pointer_mut("/sections/vehicle/data/state") {
                    st["annunciators"] = serde_json::json!({ "pwr": 1, "wpn": 4, "thr": 1, "shld": 4, "cool": 2, "qdrv": 2, "radr": 1, "prox": 1, "hit": 1, "misl": 1 });
                }
            }
            // SC_NETMON_CONTRACT="title~giver~objective" (screenshots): the tracked contract
            if let Some(c) = std::env::var("SC_NETMON_CONTRACT").ok() {
                let mut p = c.split('~');
                if let Some(d) = v.pointer_mut("/sections/actor/data/state/tracked_contract/details") {
                    d["title"] = serde_json::json!(p.next().unwrap_or(""));
                    d["giver_name"] = serde_json::json!(p.next().unwrap_or(""));
                    d["current_objective"]["text"] = serde_json::json!(p.next().unwrap_or(""));
                }
            }
            // the demo ship's quantum tank (the sample sends only hydrogen)
            if let Some(ins) = v.pointer_mut("/sections/vehicle/data/state/flight/instruments") {
                if ins.get("quantum_fuel").is_none_or(Value::is_null) {
                    ins["quantum_fuel"] = serde_json::json!(0.62);
                }
            }
            // SC_NETMON_PLACE="Stanton System~Stanton~MIC-L1 Shallow Frontier Station": where the game says
            // you are, out of any jump
            if let Ok(p) = std::env::var("SC_NETMON_PLACE") {
                v["sections"]["actor"]["data"]["state"]["location"]["hierarchy"] = p.split('~').map(|n| serde_json::json!({ "id": n, "display_name": n })).collect();
                v["sections"]["vehicle"]["data"]["state"]["quantum_travel"]["state"] = serde_json::json!(2);
                crate::resources::follow(&v);
            }
            // SC_NETMON_SHIP=<class>~<name> (screenshots): another ship than the sample's
            if let Ok(ship) = std::env::var("SC_NETMON_SHIP") {
                let (class, name) = ship.split_once('~').unwrap_or((&ship, &ship));
                v["sections"]["vehicle"]["data"]["state"]["class_name"] = serde_json::json!(class);
                v["sections"]["vehicle"]["data"]["state"]["name"] = serde_json::json!(name);
            }
            // SC_NETMON_DEMO=spool: drive selected and spooling up (aligning, not travelling yet)
            if mode == "spool" {
                let st = &mut v["sections"]["vehicle"]["data"]["state"];
                st["quantum_travel"]["state"] = serde_json::json!(3);
                st["quantum_travel"]["spool_ratio"] = serde_json::json!(0.64);
                st["quantum_travel"]["calibration_ratio"] = serde_json::json!(0.41);
                st["quantum_travel"]["eta_seconds"] = serde_json::json!(68.0);
                st["quantum_travel"]["remaining_distance_m"] = serde_json::json!(5.37e9);
                st["flight"]["instruments"]["speed"] = serde_json::json!(214.0);
                st["flight"]["state"]["vtol"] = serde_json::json!(3); // a VTOL ship, VTOL down
            }
            // SC_NETMON_DEMO=lowpass: skimming the ground at 20 m and 60 m/s, sinking 3 m/s
            if mode == "lowpass" {
                let st = &mut v["sections"]["vehicle"]["data"]["state"];
                st["quantum_travel"]["state"] = serde_json::json!(2);
                let t = ctx.input(|i| i.time);
                st["flight"]["instruments"]["speed"] = serde_json::json!(60.0);
                st["flight"]["instruments"]["vertical_speed_indicator"] = serde_json::json!(-3.0);
                st["flight"]["instruments"]["radar_altitude"] = serde_json::json!((40.0 - 3.0 * t).max(18.0));
                st["flight"]["instruments"]["altitude"] = serde_json::json!(812.0);
            }
            // SC_NETMON_DEMO=refinery: quantum travelling to ARC-L1 (the refinery card)
            // SC_NETMON_DEMO=mainmenu: connected, in the game's main menu (no character yet)
            if mode == "mainmenu" {
                v["sections"]["game"]["data"]["state"] = serde_json::json!(1);
                v["sections"]["actor"]["stale"] = serde_json::json!(true);
                v["sections"]["vehicle"]["stale"] = serde_json::json!(true);
                v["connected"] = serde_json::json!(true);
            }
            // SC_NETMON_DEMO=nodebug: Game Telemetry Debug Info off (no performance block)
            if mode == "nodebug" {
                v["sections"]["game"]["data"]["debug"] = serde_json::Value::Null;
            }
            // SC_NETMON_DEMO=foot: on foot (no vehicle), for the on-foot layout
            if mode == "foot" {
                v["sections"]["vehicle"]["stale"] = serde_json::json!(true);
                v["sections"]["actor"]["data"]["state"]["locomotion"] = serde_json::json!(1);
            }
            // SC_NETMON_DEMO=seat:<seat name>: a ground vehicle or suit, which sends only its seat
            if let Some(seat) = mode.to_str().and_then(|m| m.strip_prefix("seat:")) {
                v["sections"]["vehicle"]["stale"] = serde_json::json!(true);
                v["sections"]["actor"]["data"]["state"]["seat_name_raw"] = serde_json::json!(seat);
                v["sections"]["actor"]["data"]["state"]["operator_mode"] = Value::Null;
                v["sections"]["actor"]["data"]["state"]["crew_role"] = serde_json::json!(0);
            }
            // SC_NETMON_DEMO=turret: in an upper turret, missile incoming; =turretbare: a turret seat
            // whose ship sends no data
            if mode == "turret" || mode == "turretbare" {
                let st = &mut v["sections"]["actor"]["data"]["state"];
                st["seat_name_raw"] = serde_json::json!("RSI_Constellation_SCItem_SeatAccess_Turret_Upper_970500544743");
                st["seat_name"] = serde_json::json!("Turret upper seat");
                st["operator_mode"] = serde_json::json!(4);
                st["crew_role"] = serde_json::json!(2);
                v["sections"]["turret"] = serde_json::json!({ "stale": false, "data": { "light_amplification": true } });
                v["sections"]["weapons"] = serde_json::json!({ "stale": false, "data": {
                    "settings": { "staggered_fire": true, "gimbals_locked": false },
                    "weapons": [
                        { "name": "Bulldog Repeater", "is_powered": true, "ready_to_fire": true },
                        { "name": "Bulldog Repeater", "is_powered": true, "ready_to_fire": false }
                    ],
                    "countermeasures": [{ "type": 1, "amount": 24 }, { "type": 2, "amount": 6 }]
                } });
                if mode == "turretbare" {
                    v["sections"]["vehicle"]["stale"] = serde_json::json!(true);
                } else {
                    v["sections"]["vehicle"]["data"]["state"]["annunciators"]["misl"] = serde_json::json!(5);
                    v["sections"]["vehicle"]["data"]["state"]["annunciators"]["wpn"] = serde_json::json!(6);
                }
            }
            // the MOLE, whose lasers are in crewed turrets: its pilot, or the left turret's miner
            // (=mothturret...: the MOTH's left salvage turret; =moleturretbare: its ship sends no data; =moleturrettool: the laser sent as a weapon)
            let mode = mode.to_str().unwrap_or("");
            if mode == "molepilot" || mode.starts_with("moleturret") || mode.starts_with("mothturret") {
                let moth = mode.starts_with("moth");
                let (seat, role, op) = if mode == "molepilot" { ("ARGO_MOLE_SCItem_SeatAccess_970500544743", 1, 2) } else if moth { ("ARGO_MOTH_TurretLeft_SeatAccess_970500544743", 2, 11) } else { ("ARGO_MOLE_TurretLeft_SeatAccess_970500544743", 2, 7) };
                let st = &mut v["sections"]["actor"]["data"]["state"];
                st["seat_name_raw"] = serde_json::json!(seat);
                st["crew_role"] = serde_json::json!(role);
                st["operator_mode"] = serde_json::json!(op);
                let ship = &mut v["sections"]["vehicle"]["data"]["state"];
                ship["class_name"] = serde_json::json!(if moth { "ARGO_MOTH" } else { "ARGO_MOLE" });
                ship["name"] = serde_json::json!(if moth { "Argo MOTH" } else { "Argo MOLE" });
                if mode.ends_with("bare") {
                    v["sections"]["vehicle"]["stale"] = serde_json::json!(true);
                }
                if mode.ends_with("tool") {
                    v["sections"]["turret"] = serde_json::json!({ "stale": false, "data": { "light_amplification": false } });
                    v["sections"]["weapons"] = serde_json::json!({ "stale": false, "data": { "weapons": [{ "name": if moth { "Baler Salvage Head" } else { "Arbor MH2 Mining Laser" }, "is_powered": true, "ready_to_fire": true }] } });
                }
            }
            if mode == "refinery" {
                let st = &mut v["sections"]["vehicle"]["data"]["state"];
                st["quantum_travel"]["state"] = serde_json::json!(4);
                st["quantum_travel"]["destination"] = serde_json::json!({ "id": "arc-l1", "display_name": "ARC-L1" });
                st["quantum_travel"]["eta_seconds"] = serde_json::json!(42.0);
            }
            v
        } else {
            let v = self.live.lock().map(|l| l.to_value()).unwrap_or(Value::Null);
            crate::resources::follow(&v);
            v
        };
        let sec = |k: &str| -> Option<&Value> {
            let x = live.pointer(&format!("/sections/{k}"))?;
            (!b(x, "/stale")).then(|| &x["data"])
        };
        let data = Data { actor: sec("actor"), vehicle: sec("vehicle").map(|v| &v["state"]), weapons: sec("weapons"), turret: sec("turret") };
        // RADR warning light: one alert each time it comes on (caution or major), once it has
        // stayed on for LIGHT_HOLD, so a flicker doesn't sound
        let radr = data.vehicle.map(|v| matches!(annunciator(v, "radr"), 3..=6)).unwrap_or(false);
        if radr {
            let since = *self.radr_since.get_or_insert_with(std::time::Instant::now);
            if !self.radr_lit && since.elapsed() >= LIGHT_HOLD {
                if self.sound_on && !crate::alerts::say("radar_warning") {
                    crate::alerts::radr();
                }
                self.radr_lit = true;
            }
        } else {
            self.radr_since = None;
            self.radr_lit = false;
        }
        debug_screenshot(ctx);
        // derived insight: time left, threat level; beeps on escalation only
        self.insights.update(&live);
        self.session.update(&live, &self.insights);
        self.session.awards(&self.snap);
        // the phone and tablet page: what the window knows, ~5 times a second while it's on
        if self.web.due() {
            let class = data.vehicle.map(|v| s(v, "/class_name").to_string()).unwrap_or_default();
            if class != self.web_ship {
                self.web.set_ship(if class.is_empty() { None } else { self.ship_images.file(&class) });
                if class.is_empty() || self.ship_images.file(&class).is_some() {
                    self.web_ship = class; // (else asked again until the window has fetched it)
                }
            }
            let snap = self.web_snapshot(&live, &data);
            self.web.publish(snap);
        }
        // a session just ended (you logged off): show its summary once
        if let Some(text) = self.session.summary.clone() {
            let mut open = true;
            let mut close = false;
            egui::Window::new("Session summary")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(720.0)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(640.0).show(ui, |ui| {
                        session_graphs(ui, &self.session);
                        ui.add_space(8.0);
                        egui::CollapsingHeader::new(RichText::new("Details and timeline").size(12.5).color(DIM)).default_open(false).show(ui, |ui| {
                            ui.label(RichText::new(&text).monospace().size(12.0));
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if let Some(dir) = crate::session::sessions_dir() {
                            ui.label(RichText::new(format!("Saved in {}", dir.display())).size(11.5).color(DIM));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if !open || close {
                self.session.summary = None;
            }
        }
        if self.insights.threat_rose {
            let danger = self.insights.threat == crate::smart::Level::Red;
            let reason = self.insights.threat_reason.clone();
            let line = threat_line(&reason, danger);
            if from_light(&reason) {
                // a warning light must stay on for LIGHT_HOLD before it sounds
                self.pending_alert = Some((line, danger, reason, std::time::Instant::now()));
            } else if self.sound_on && !crate::alerts::say(line) {
                crate::alerts::threat(danger);
            }
        }
        if let Some((line, danger, reason, since)) = self.pending_alert.clone() {
            if self.insights.threat == crate::smart::Level::Calm || self.insights.threat_reason != reason {
                self.pending_alert = None; // the light went out (or something else took over) first
            } else if since.elapsed() >= LIGHT_HOLD {
                self.pending_alert = None;
                if self.sound_on && !crate::alerts::say(line) {
                    crate::alerts::threat(danger);
                }
            }
        }
        // radiation: Geiger ticking while exposed (silent when sound is off or no character data)
        let rad = data.actor.map(|a| f(a, "/environment/ambient_radiation_rate")).unwrap_or(0.0);
        crate::alerts::geiger(if self.sound_on { rad } else { 0.0 });
        if self.sound_on && self.insights.eta_turned_red && !crate::alerts::say("oxygen_critical") {
            crate::alerts::running_out();
        }
        self.callouts(&live);
        // the game is running but its telemetry port isn't open: Game Telemetry is off in its options
        let game_up = self.snap.pointer("/pid").and_then(Value::as_u64).is_some();
        let port_up = self.snap.pointer("/game_telemetry/state").and_then(Value::as_str) == Some("up");
        if game_up && !port_up {
            self.game_no_port_since.get_or_insert_with(std::time::Instant::now);
        } else {
            self.game_no_port_since = None;
        }
        let stuck = self.game_no_port_since.map(|t| t.elapsed() > std::time::Duration::from_secs(180)).unwrap_or(false);
        if stuck && !self.port_hint_dismissed {
            let mut dismiss = false;
            egui::TopBottomPanel::top("port-hint")
                .frame(Frame::new().fill(Color32::from_rgb(0x3a, 0x2e, 0x12)).inner_margin(Margin::symmetric(18, 8)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Label::new(RichText::new("Star Citizen is running but isn't sending telemetry. Turn on Game Telemetry in the game: Options > Comms, FOIP, VR & Head Tracking, at the bottom.").size(12.5).color(WARN)).wrap());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("OK").clicked() {
                                dismiss = true;
                            }
                            if ui.button("Fix this").clicked() {
                                self.check_open = true;
                            }
                        });
                    });
                });
            if dismiss {
                self.port_hint_dismissed = true;
            }
        }
        self.check_window(ctx, &live);
        self.update.tick();
        self.plugin_banner(ctx);
        self.patch.tick();
        if let Some(msg) = self.patch.notice() {
            let mut dismiss = false;
            let mut rebuild = false;
            egui::TopBottomPanel::top("patch")
                .frame(Frame::new().fill(Color32::from_rgb(0x3a, 0x2e, 0x12)).inner_margin(Margin::symmetric(18, 8)))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(msg).size(12.5).color(WARN));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Dismiss").clicked() {
                                dismiss = true;
                            }
                            if self.patch.can_rebuild() && ui.button("Rebuild names").on_hover_text("Re-run tools/gen_names.py on your game-data export (restart the window and OpenDeck afterwards)").clicked() {
                                rebuild = true;
                            }
                        });
                    });
                });
            if dismiss {
                self.patch.dismiss();
            }
            if rebuild {
                self.patch.rebuild_names();
            }
        }
        // a ground vehicle or power suit, known only from the seat (the game sends nothing else)
        let ride = if data.vehicle.is_none() { data.actor.and_then(|a| crate::names::ride(s(a, "/state/seat_name_raw"))) } else { None };
        let ship_tex = match (data.vehicle, ride) {
            (Some(v), _) => self.ship_images.get(ctx, s(v, "/class_name")),
            (None, Some(r)) => self.ship_images.get(ctx, r.class),
            _ => tool_turret(data.actor).and_then(|(_, (class, _))| self.ship_images.get(ctx, class)),
        };

        // overlay mode: apply window changes when it switches, then draw only the overlay
        if self.overlay_toggle {
            self.overlay_toggle = false;
            self.overlay = !self.overlay;
        }
        if self.overlay_applied != Some(self.overlay) {
            self.overlay_applied = Some(self.overlay);
            use egui::{ViewportCommand, WindowLevel};
            if self.overlay {
                ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(300.0, 250.0)));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(1280.0, 820.0)));
            }
        }
        if self.overlay {
            self.overlay_ui(ctx, &live, &data);
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        self.deck_dialog(ctx);
        self.web_dialog(ctx);
        self.voice_dialog(ctx);
        self.update_dialog(ctx);
        if self.about_open {
            let class = data.vehicle.map(|v| s(v, "/class_name")).or(ride.map(|r| r.class)).or(tool_turret(data.actor).map(|(_, (class, _))| class)).unwrap_or("");
            // closes by itself when you leave the seat
            self.about_open = crate::about::ship(class).is_some_and(|ship| crate::about::popup(ctx, ship, ship_tex.as_ref()));
        }

        let top = egui::TopBottomPanel::top("top")
            .frame(Frame::new().fill(BG).inner_margin(Margin { left: 18, right: 18, top: 14, bottom: 6 }))
            .show(ctx, |ui| {
                if self.arrange.on {
                    self.arrange_bar(ui);
                } else {
                    self.top_bar(ui, &live, &data);
                }
                // hazard stripe while the threat level is Alert or Danger
                if self.insights.threat != crate::smart::Level::Calm {
                    ui.add_space(4.0);
                    crate::steel::hazard(ui, 5.0);
                }
            });
        if self.sound_toggle_clicked {
            self.sound_toggle_clicked = false;
            self.sound_on = !self.sound_on;
            crate::alerts::set_sound_enabled(self.sound_on);
        }

        self.top_height = top.response.rect.height();
        let has_cards = data.actor.is_some() || data.vehicle.is_some();
        // the interface scale: Arrange mode's buttons and Ctrl+= / Ctrl+- both change it; kept
        let zoom = ctx.zoom_factor();
        if (zoom - self.layouts.scale()).abs() > 0.001 {
            self.layouts.scale = Some(zoom.clamp(crate::layout::SCALES.0, crate::layout::SCALES.1));
            self.layouts.save();
        }
        if self.arrange.on {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.arrange.on = false;
                self.arrange.dragging = None;
            }
            egui::TopBottomPanel::bottom("arrange-shelf")
                .frame(Frame::new().fill(Color32::from_rgb(10, 16, 22)).inner_margin(Margin::symmetric(18, 10)))
                .show(ctx, |ui| self.arrange_shelf(ui));
        }
        egui::CentralPanel::default().frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(18, 10))).show(ctx, |ui| {
            if self.voice.open {
                let full = ui.available_size();
                self.voice.view(ui, full, 8.0);
                return;
            }
            if self.blueprints.open {
                let full = ui.available_size();
                self.blueprints.view(ui, full, 8.0, &|| self.wikelo.wanted());
                return;
            }
            if self.map.open {
                self.map.view(ui);
                return;
            }
            if self.wikelo.open {
                let full = ui.available_size();
                self.wikelo.view(ui, full);
                return;
            }
            if self.store.open {
                let full = ui.available_size();
                self.store.page(ui, full, &|| self.blueprints.owned_ids());
                return;
            }
            if self.keybinds.open {
                let full = ui.available_size();
                self.keybinds.sticks_offered = self.update.sticks();
                self.keybinds.page(ui, full);
                return;
            }
            if self.refinery.open {
                let full = ui.available_size();
                self.refinery.view(ui, &live, full, 8.0);
                return;
            }
            if data.actor.is_none() && data.vehicle.is_none() {
                self.waiting(ui, &live);
                return;
            }
            let full = ui.available_size();
            // in a turret the centre column is the turret view, even if the ship itself sends nothing
            let gunner = in_turret(data.actor, data.turret);
            let situation = if ride.is_some() && data.actor.is_some() && !gunner {
                "ride"
            } else if gunner {
                "turret"
            } else if data.vehicle.is_some() {
                "ship"
            } else {
                "foot"
            };
            // Arrange mode shows the situation being arranged; otherwise the one you're in
            if !self.arrange.on {
                self.arrange.situation = situation; // Arrange starts on the situation you're in
            }
            let shown = if self.arrange.on { self.arrange.situation } else { situation };
            let arrangement = self.layouts.get(shown);
            let ctx_ = PanelCtx { live: &live, data: &data, ride, ship_tex: ship_tex.as_ref(), situation: shown, full_y: full.y };
            self.draw_columns(ui, &arrangement, full, &ctx_);
        });
        if self.arrange.on {
            self.arrange_drop(ctx);
        }

        // fit the window's height to the panels (top bar + central margins + tallest column)
        // the Blueprints (and missions) and Refinery views size the window too, game running or not
        let sized_view = self.blueprints.open || self.refinery.open || self.voice.open || self.wikelo.open || self.store.open || self.keybinds.open;
        let sized_view = sized_view && !self.map.open; // the map takes the window as it is
        self.autosize.tick(ctx, self.top_height + 20.0, has_cards || sized_view);

        // HIT warning light on: flash the whole window red along with it
        let hit = data.vehicle.map(|v| matches!(annunciator(v, "hit"), 3..=6)).unwrap_or(false);
        if hit {
            let on = (ctx.input(|inp| inp.time) * 4.0) as i64 % 2 == 0;
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("hit_flash")));
            let r = ctx.screen_rect();
            p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 40, 60, if on { 60 } else { 15 }));
            p.rect_stroke(
                r,
                0.0,
                Stroke::new(10.0_f32, Color32::from_rgba_unmultiplied(255, 60, 80, if on { 230 } else { 80 })),
                egui::StrokeKind::Inside,
            );
            ctx.request_repaint_after(Duration::from_millis(60));
        }

        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

fn column(ui: &mut Ui, id: &str, w: f32, h: f32, body: impl FnOnce(&mut Ui)) -> Rect {
    ui.allocate_ui_with_layout(Vec2::new(w, h), Layout::top_down(Align::Min), |ui| {
        ui.set_width(w);
        // a scroll bar (column taller than the window) floats over the panels instead of taking
        // room: otherwise the column grows ~20 pt wider than its panels' contents
        ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
        let out = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, true]).max_width(w).show(ui, |ui| {
            ui.set_width(w - 2.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            body(ui)
        });
        // the tallest column's content this frame, for auto-size
        let tallest = egui::Id::new("tallest-column");
        let hgt = out.content_size.y;
        ui.ctx().data_mut(|d| {
            let cur = d.get_temp::<f32>(tallest).unwrap_or(0.0);
            d.insert_temp(tallest, cur.max(hgt));
        });
    })
    .response
    .rect
}

/// Auto-size: the window's height follows the tallest column (width stays yours).
struct AutoSize {
    on: bool,
    pending: Option<(f32, std::time::Instant)>, // wanted height and since when
    sent: Option<(f32, std::time::Instant)>,    // last height we asked for, and when
}

impl Default for AutoSize {
    fn default() -> Self {
        AutoSize { on: true, pending: None, sent: None }
    }
}

impl AutoSize {
    const SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

    /// `chrome`: everything above and around the columns (top bar, margins).
    fn tick(&mut self, ctx: &egui::Context, chrome: f32, active: bool) {
        let tallest = ctx.data_mut(|d| d.remove_temp::<f32>(egui::Id::new("tallest-column"))).unwrap_or(0.0);
        if !self.on || !active || tallest <= 0.0 {
            self.pending = None;
            return;
        }
        // Wayland doesn't tell apps where their window is, so use the drawable area (always known)
        let inner = ctx.screen_rect();
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let now = std::time::Instant::now();
        // the user resized the window themselves: stop auto-sizing for this session
        if let Some((h, at)) = self.sent {
            if now.duration_since(at) > std::time::Duration::from_millis(1500) && (inner.height() - h).abs() > 6.0 {
                self.on = false;
                self.sent = None;
                return;
            }
        }
        let mut cap = monitor.map(|m| m.y - 60.0).unwrap_or(f32::MAX).max(400.0);
        // Windows: fit inside the screen minus the taskbar, title bar included, and move the
        // window up when its bottom would go past the taskbar
        let fit = screen_fit(ctx);
        if let Some(f) = fit {
            cap = (f.work_bottom - f.work_top - f.frame).max(400.0);
        }
        let want = (chrome + tallest + 6.0).round().clamp(400.0, cap);
        let new_top = fit.and_then(|f| {
            let bottom = f.top + f.frame + want;
            (bottom > f.work_bottom + 1.0).then(|| (f.work_bottom - f.frame - want).max(f.work_top))
        });
        if (want - inner.height()).abs() <= 6.0 && new_top.is_none() {
            self.pending = None;
            return;
        }
        match self.pending {
            Some((h, since)) if (h - want).abs() <= 6.0 => {
                if now.duration_since(since) >= Self::SETTLE {
                    if let (Some(y), Some(f)) = (new_top, fit) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(f.left, y)));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(inner.width(), want)));
                    self.sent = Some((want, now));
                    self.pending = None;
                }
            }
            _ => self.pending = Some((want, now)),
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// Where the window sits against the usable screen (Windows only; elsewhere None), in points.
#[derive(Clone, Copy)]
struct ScreenFit {
    left: f32,
    top: f32,
    /// title bar and borders: outer height minus inner height
    frame: f32,
    work_top: f32,
    work_bottom: f32,
}

#[cfg(windows)]
fn screen_fit(ctx: &egui::Context) -> Option<ScreenFit> {
    let (outer, inner, ppp) = ctx.input(|i| {
        let v = i.viewport();
        (v.outer_rect, v.inner_rect, v.native_pixels_per_point)
    });
    let (outer, inner) = (outer?, inner?);
    let ppp = ppp.unwrap_or(1.0).max(0.5);
    let cx = (outer.center().x * ppp) as i32;
    let cy = (outer.top() * ppp + 10.0) as i32;
    let (_, top, _, bottom) = crate::win::work_area(cx, cy)?;
    Some(ScreenFit {
        left: outer.left(),
        top: outer.top(),
        frame: (outer.height() - inner.height()).max(0.0),
        work_top: top as f32 / ppp,
        work_bottom: bottom as f32 / ppp,
    })
}

#[cfg(not(windows))]
fn screen_fit(_ctx: &egui::Context) -> Option<ScreenFit> {
    None
}

// ---------------------------------------------------------------- building blocks

/// A card: a polished steel plate holding a sunken well with the readings (see steel.rs).
fn card<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    crate::steel::plate(ui, Margin::symmetric(11, 9), body)
}

fn label(text: &str) -> RichText {
    RichText::new(text.to_uppercase()).size(11.0).color(DIM).strong()
}

fn header(ui: &mut Ui, left: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        crate::steel::nameplate(ui, left);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

fn big(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text.into()).size(size).strong().color(color)
}

fn bar(ui: &mut Ui, frac: f64, color: Color32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, TRACK);
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.0, 1.0) as f32);
    p.rect_filled(fill, 3.0, color);
}

/// At or below this a food, water, hydrogen or quantum fuel bar flashes.
const FLASH_AT: f64 = 0.15;

/// Between frames of what moves by itself (the heartbeat, a low bar's flash): about 10 a second.
/// Each one draws the whole window again, beside the game. egui takes a frame's time off the delay.
const MOVING: std::time::Duration = std::time::Duration::from_millis(100);

/// The flash pulse, 0..1, about 1.5 times a second (keeps the window repainting while used).
fn flash_pulse(ui: &Ui) -> f32 {
    ui.ctx().request_repaint_after(MOVING);
    let t = ui.input(|i| i.time) as f32;
    0.5 + 0.5 * (t * std::f32::consts::TAU * 1.5).sin()
}

/// A low bar's flash: the fill pulses between its colour and a bright warning white-red, and
/// the empty track glows red so a bar at 0 % still shows.
fn paint_flash(ui: &Ui, track: Rect, fill: Rect, color: Color32, round: f32) {
    let k = flash_pulse(ui);
    let p = ui.painter();
    p.rect_filled(track, round, Color32::from_rgba_unmultiplied(0xff, 0x5d, 0x6c, (25.0 + 175.0 * k) as u8));
    p.rect_stroke(track, round, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0xff, 0x5d, 0x6c, (80.0 + 150.0 * k) as u8)), egui::StrokeKind::Outside);
    let hot = Color32::from_rgb(0xff, 0xd0, 0xd4);
    p.rect_filled(fill, round, color.lerp_to_gamma(hot, k * 0.8));
}

/// A bar that flashes at or below FLASH_AT.
fn bar_flashing(ui: &mut Ui, frac: f64, color: Color32) {
    if frac > FLASH_AT {
        return bar(ui, frac, color);
    }
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.0, 1.0) as f32);
    paint_flash(ui, rect, fill, color, 3.0);
}

fn level(frac: f64) -> Color32 {
    if frac < 0.25 {
        BAD
    } else if frac < 0.4 {
        WARN
    } else {
        BLUE
    }
}

/// A step of the Telemetry check: fine, missing, or can't tell yet.
#[derive(Clone)]
struct Check {
    ok: Option<bool>,
    what: String,
    help: String,
}

/// The game's own actions (5.0): whether deck keys and voice commands use them now.
fn actions_check() -> Check {
    let k = crate::actions::shared().known();
    if !k.wanted {
        return Check { ok: None, what: "Deck keys and voice press keys".into(), help: "To have the game do the actions it offers itself, tick \"Use the game's own actions\" below.".into() };
    }
    if k.switch == Some(false) {
        return Check { ok: Some(false), what: "Game Telemetry Actions is off in the game".into(), help: "In the game: Options > FOIP, at the bottom: Game Telemetry Actions: Yes. Until then deck keys and voice commands press keys.".into() };
    }
    if k.on() {
        return Check { ok: Some(true), what: format!("The game offers {} actions: deck keys and voice use them", k.names.len()), help: String::new() };
    }
    let why = if !k.asked { "Asking the game…".to_string() } else { k.error.unwrap_or_else(|| "The game offers none now.".into()) };
    Check { ok: None, what: "No game actions yet: deck keys and voice press keys".into(), help: format!("{why} Asked again every 15 seconds.") }
}

fn pill(ui: &mut Ui, text: &str, fg: Color32, border: Color32) -> egui::Response {
    Frame::new()
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(11, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).strong().color(fg));
        })
        .response
}

/// Small labelled value.
fn kv(ui: &mut Ui, k: &str, v: RichText) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(label(k));
        ui.label(v);
    });
}

/// Label/value cells in a grid where every row's labels share one height: a label that
/// wraps to two lines pushes the shorter labels in its row down to its bottom line, so
/// all the numbers in the row sit on the same line.
fn kv_grid(ui: &mut Ui, cols: usize, items: &[(&str, RichText)]) {
    let gap = 8.0;
    let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let galley = |ui: &Ui, k: &str| {
        egui::WidgetText::from(label(k)).into_galley(ui, Some(egui::TextWrapMode::Wrap), w, egui::FontSelection::Default)
    };
    for row in items.chunks(cols) {
        let h = row.iter().map(|(k, _)| galley(ui, k).size().y).fold(0.0, f32::max);
        grid(ui, cols, row, |ui, (k, v)| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let g = galley(ui, k);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
                ui.painter().galley(pos2(rect.min.x, rect.max.y - g.size().y), g, DIM);
                ui.label(v.clone());
            });
        });
    }
}

/// Equal-width cells, `cols` per row.
/// How many chips per row fit: the first of `choices` (most first) that leaves each at least
/// `min` wide, in the width there is (8 between them, as `grid` lays them).
fn per_row(width: f32, min: f32, choices: &[usize]) -> usize {
    let fits = |n: usize| (width - 8.0 * (n as f32 - 1.0)) / n as f32 >= min;
    choices.iter().copied().find(|n| fits(*n)).unwrap_or(*choices.last().unwrap_or(&1))
}

fn grid<T>(ui: &mut Ui, cols: usize, items: &[T], mut cell: impl FnMut(&mut Ui, &T)) {
    // Each cell gets an exact rect, so columns line up from row to row and the first
    // column sits flush with the card's left edge.
    let gap = 8.0;
    let total = ui.available_width();
    let w = ((total - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    for row in items.chunks(cols) {
        let origin = ui.cursor().min;
        let mut height: f32 = 0.0;
        for (k, it) in row.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(origin.x + k as f32 * (w + gap), origin.y), Vec2::new(w, 10_000.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
            child.set_width(w);
            cell(&mut child, it);
            height = height.max(child.min_rect().height());
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(origin, Vec2::new(total, height)));
    }
}

// ---------------------------------------------------------------- top bar, waiting

impl Cockpit {
    /// The ship's name at the top left, with the ? that opens About this ship when it's one we know.
    fn title(&mut self, ui: &mut Ui, title: String, class: &str) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            if crate::about::ship(class).is_none() {
                ui.label(big(title, 20.0, TEXT));
                return;
            }
            let room = (self.pills_left - ui.cursor().left() - 40.0).max(60.0);
            let mut job = egui::text::LayoutJob::simple_singleline(title, egui::FontId::proportional(20.0), TEXT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let name = ui.fonts(|f| f.layout_job(job)); // laid out here: a label would use its own width
            ui.label(name); // cut short, it's whole on hover
            if crate::about::button(ui) {
                self.about_open = true;
            }
        });
    }

    fn top_bar(&mut self, ui: &mut Ui, live: &Value, d: &Data) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // your character's name (5.0 sends it), like a call sign over the ship
                let who = d.actor.map(|a| s(a, "/state/player_name")).unwrap_or("");
                if !who.is_empty() {
                    ui.label(RichText::new(who.to_uppercase()).size(11.0).strong().color(BLUE_TXT)).on_hover_text("Your character");
                }
                match d.vehicle {
                    Some(v) => {
                        let title = if s(v, "/name").is_empty() { "Vehicle" } else { s(v, "/name") };
                        self.title(ui, title.to_uppercase(), s(v, "/class_name"));
                        let mfr = s(v, "/manufacturer");
                        let ty = name(VTYPE, i(v, "/type"));
                        ui.label(RichText::new(if mfr.is_empty() { ty.to_string() } else { format!("{mfr} · {ty}") }).size(12.5).color(DIM));
                    }
                    None => {
                        let loco = d.actor.map(|a| i(a, "/state/locomotion")).unwrap_or(0);
                        let seat = d.actor.map(|a| s(a, "/state/seat_name_raw")).unwrap_or("");
                        let ride = crate::names::ride(seat);
                        if let Some((_, (class, ship))) = tool_turret(d.actor) {
                            // its ship may send nothing: the seat says which it is
                            self.title(ui, ship.to_uppercase(), class);
                            ui.label(RichText::new(crate::names::turret(seat)).size(12.5).color(DIM));
                            return;
                        }
                        let title = if let Some(r) = ride { r.name.to_uppercase() } else if d.actor.is_some() { name(LOCOMOTION, loco).to_uppercase() } else { "STAR-PANEL".into() };
                        self.title(ui, title, ride.map(|r| r.class).unwrap_or(""));
                        ui.label(RichText::new(match ride {
                            Some(r) if r.is_suit() => "Power suit · the game sends no vehicle data",
                            Some(_) => "Ground vehicle · the game sends no vehicle data",
                            None => "Character",
                        }).size(12.5).color(DIM));
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.options(ui);
                // Overlay pill hidden for now (the overlay still opens with --overlay)
                let (txt, fg, line) = if self.autosize.on { ("Auto size", OK, OK_LINE) } else { ("Auto size off", FAINT, LINE) };
                if pill(ui, txt, fg, line).interact(Sense::click()).on_hover_text("Fit the window's height to the panels. Resizing the window yourself turns it off; click to turn it back on.").clicked() {
                    self.autosize.on = !self.autosize.on;
                    self.autosize.sent = None;
                    self.autosize.pending = None;
                }
                let (rt, rf, rl) = if self.refinery.open { ("Refinery", BLUE_TXT, BLUE_LINE) } else { ("Refinery", DIM, LINE2) };
                if pill(ui, rt, rf, rl).interact(Sense::click()).on_hover_text("Refinery calculator: plan a job, compare the methods, start a countdown (Esc to go back)").clicked() {
                    let was = self.refinery.open;
                    self.close_pages();
                    self.refinery.open = !was;
                }
                let (st_t, st_f, st_l) = if self.store.open { ("Storage", BLUE_TXT, BLUE_LINE) } else { ("Storage", DIM, LINE2) };
                if pill(ui, st_t, st_f, st_l).interact(Sense::click()).on_hover_text("What you hold: a card for each material, with what the game says it is (Esc to go back)").clicked() {
                    let was = self.store.open;
                    self.close_pages();
                    self.store.open = !was;
                }
                let (kt, kf, kl) = if self.keybinds.open { ("Keybinds", BLUE_TXT, BLUE_LINE) } else { ("Keybinds", DIM, LINE2) };
                if pill(ui, kt, kf, kl).interact(Sense::click()).on_hover_text("Your control bindings over the game's defaults, with clashes and keyless actions (Esc to go back)").clicked() {
                    let was = self.keybinds.open;
                    self.close_pages();
                    self.keybinds.open = !was;
                }
                let (bt, bf, bl) = if self.blueprints.open { ("Blueprints", BLUE_TXT, BLUE_LINE) } else { ("Blueprints", DIM, LINE2) };
                if pill(ui, bt, bf, bl).interact(Sense::click()).on_hover_text("Your crafting blueprints: by type, what you're missing, what each takes to craft (Esc to go back)").clicked() {
                    let was = self.blueprints.open;
                    self.close_pages();
                    self.blueprints.open = !was;
                }
                // the map: in this window on Windows; elsewhere in its own window (the map viewer, else
                // the browser), as the mining card's Map button opens it
                let (mt, mf, ml) = if self.map.open { ("Map", BLUE_TXT, BLUE_LINE) } else { ("Map", DIM, LINE2) };
                let tip = if crate::map_view::INSIDE { "The harvestable map: where every ore, gem and salvage is found (Esc to go back)" } else { "The harvestable map: where every ore, gem and salvage is found (opens in its own window)" };
                if pill(ui, mt, mf, ml).interact(Sense::click()).on_hover_text(tip).clicked() {
                    if crate::map_view::INSIDE {
                        let was = self.map.open;
                        self.close_pages();
                        self.map.open = !was;
                    } else {
                        // at where you are, when the game says
                        let here = crate::resources::current_place(live).filter(|(_, g)| *g).map(|(p, _)| p);
                        let _ = crate::resources::open_map(here.as_deref());
                    }
                }
                let (wt, wf, wl) = if self.wikelo.open { ("Wikelo", BLUE_TXT, BLUE_LINE) } else { ("Wikelo", DIM, LINE2) };
                if pill(ui, wt, wf, wl).interact(Sense::click()).on_hover_text("Wikelo's trades: a checklist for each, so you have everything before you go (Esc to go back)").clicked() {
                    let was = self.wikelo.open;
                    self.close_pages();
                    self.wikelo.open = !was;
                }
                self.link_pill(ui, live);
                // the version, quietly; lit when a newer program or newer data is out
                let news = (self.update.available(), self.update.data_available(), self.update.job());
                let (txt, fg, line) = match news {
                    (_, _, crate::update::Job::Ready(_)) => ("Restart for new data".into(), OK, OK_LINE),
                    (Some(r), _, _) => (format!("Update · {}", r.version), BLUE_TXT, BLUE_LINE),
                    (None, Some(d), _) => (format!("Data update · {}", d.game), BLUE_TXT, BLUE_LINE),
                    _ => (format!("v{}", crate::update::RUNNING), FAINT, LINE),
                };
                if pill(ui, &txt, fg, line).interact(Sense::click()).on_hover_text("Star-Panel's version and game data, and what's newer").clicked() {
                    self.update.open = !self.update.open;
                }
                if let Some((t, at)) = &self.toast {
                    if at.elapsed().as_secs() < 6 {
                        pill(ui, t, WARN, WARN_LINE);
                    }
                }
                if d.vehicle.is_some() || d.actor.is_some() {
                    use crate::smart::Level;
                    let ins = &self.insights;
                    let (txt, fg, line) = match ins.threat {
                        Level::Calm => ("Calm".to_string(), OK, Color32::from_rgb(0x1f, 0x5a, 0x43)),
                        Level::Amber => (format!("Alert · {}", ins.threat_reason), WARN, WARN_LINE),
                        Level::Red => (format!("DANGER · {}", ins.threat_reason), BAD, BAD),
                    };
                    pill(ui, &txt, fg, line).on_hover_text("Threat level, from warning lights, shields, hull and health");
                    // (Landed, Powered off and Quantum are shown in the panels; Auto profile still uses them)
                    for (on, word) in [(ins.takeoff, "Taking off"), (ins.landing, "Landing"), (ins.combat, "Combat")] {
                        if on {
                            pill(ui, word, DIM, LINE2).on_hover_text("Worked out from the telemetry; Auto profile rules can use it");
                        }
                    }
                }
                // (master mode NAV / SCM / Stealth is shown in the Quantum panel's header)
                // (operator mode now has its own panel of lights above the ship view)
                if let Some(a) = d.actor {
                    // crew role only; the seat's name is its hover text
                    let seat = s(a, "/state/seat_name");
                    let role = i(a, "/state/crew_role");
                    if role != 0 {
                        let p = pill(ui, name(CREW, role), WARN, WARN_LINE);
                        if !seat.is_empty() {
                            p.on_hover_text(seat);
                        }
                    }
                }
                self.pills_left = ui.cursor().right();
            });
        });
    }

    /// One pill for voice control, the deck and sound. It also says when the microphone is open.
    fn options(&mut self, ui: &mut Ui) {
        let (text, fg, line) = match self.voice.status() {
            _ if self.voice.open => ("Options", BLUE_TXT, BLUE_LINE),
            Some((word, true)) => (word, OK, OK_LINE),
            Some((word, false)) => (word, WARN, WARN_LINE),
            None => ("Options", DIM, LINE2),
        };
        let text = if text == "Options" { text.to_string() } else { format!("Options · {text}") };
        let p = pill(ui, &text, fg, line).interact(Sense::click()).on_hover_text("Voice control, deck and sound");
        let menu = egui::Id::new("options-menu");
        if p.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        // SC_NETMON_OPTIONS=1: open, for pictures of the window
        if std::env::var_os("SC_NETMON_OPTIONS").is_some() {
            ui.memory_mut(|m| m.open_popup(menu));
        }
        egui::popup_below_widget(ui, menu, &p, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(230.0);
            // a name, and how it's set now
            let row = |ui: &mut Ui, name: &str, now: &str, tip: &str| {
                let r = ui.allocate_response(Vec2::new(ui.available_width(), 28.0), Sense::click());
                let col = if r.hovered() { TEXT } else { DIM };
                if r.hovered() {
                    ui.painter().rect_filled(r.rect, 4.0, LINE);
                }
                let (l, right) = (r.rect.left_center() + Vec2::new(8.0, 0.0), r.rect.right_center() - Vec2::new(8.0, 0.0));
                ui.painter().text(l, egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(14.0), TEXT);
                ui.painter().text(right, egui::Align2::RIGHT_CENTER, now, egui::FontId::proportional(12.0), col);
                r.on_hover_text(tip).clicked()
            };
            let voice = self.voice.status().map(|(w, _)| w).unwrap_or(if self.voice.is_on() { "on" } else { "off" });
            if row(ui, "Voice control", voice, "Say a command and it presses your key (Esc to go back)") {
                let was = self.voice.open;
                self.close_pages();
                self.voice.open = !was;
            }
            if row(ui, "Arrange panels", &format!("{:.0}%", ui.ctx().zoom_factor() * 100.0), "Move the panels between columns, hide them, add columns, and scale the window") {
                self.arrange.on = true;
                self.close_pages();
            }
            let web = if self.web.running() { "on" } else { "off" };
            if row(ui, "Phone and tablet", web, "Star-Panel in a phone's or tablet's browser, on your home network") {
                self.web_open = !self.web_open;
            }
            if row(ui, "Deck", crate::deckstyle::name(&crate::deckstyle::current()), "OpenDeck keys: style, and ready-made pages") {
                self.deck.open = !self.deck.open;
                self.deck.old_keys = crate::deckbuild::old_key_count();
                self.deck.old_pages = crate::deckbuild::old_page_count();
                self.deck.devices = crate::deckbuild::devices();
            }
            let look = crate::steel::look();
            ui.add_space(4.0);
            ui.separator();
            ui.label(RichText::new("Window style").size(11.5).color(DIM));
            for (l, _, name) in crate::steel::LOOKS {
                if row(ui, name, if l == look { "on" } else { "" }, "How Star-Panel's window looks (the deck keys have styles of their own)") {
                    crate::steel::choose(l);
                }
                let cols = crate::steel::colours(l);
                if l != look || cols.is_empty() {
                    continue;
                }
                // its colours, as dots under its name
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    for (i, c) in cols.iter().enumerate() {
                        let (r, hit) = ui.allocate_exact_size(Vec2::new(26.0, 24.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 7.0, c.swatch);
                        if i == crate::steel::colour_of(l) || hit.hovered() {
                            let a = if hit.hovered() { 255 } else { 190 };
                            ui.painter().circle_stroke(r.center(), 10.0, egui::Stroke::new(1.5_f32, Color32::from_white_alpha(a)));
                        }
                        if hit.on_hover_text(c.name).clicked() {
                            crate::steel::choose_colour(l, i);
                        }
                    }
                });
            }
            ui.separator();
            if row(ui, "Sound", if self.sound_on { "on" } else { "off" }, "Alert sounds and voice callouts") {
                self.voice_open = !self.voice_open;
            }
        });
    }

    fn link_pill(&mut self, ui: &mut Ui, live: &Value) {
        let running = has(&self.snap, "/pid");
        let port = s(&self.snap, "/game_telemetry/state");
        let remote = live.pointer("/remote").and_then(Value::as_str).filter(|r| !r.is_empty());
        let (text, fg, border, tip) = if b(live, "/connected") {
            use crate::smart::Where;
            let at = match crate::smart::game_where(live) {
                Some(Where::MainMenu) => "Main menu".to_string(),
                Some(Where::Loading) => "Loading".to_string(),
                _ => format!("{:.0} fps", f(live, "/rate")),
            };
            (
                format!("• Live · {at}"),
                OK,
                OK_LINE,
                format!("Reading Game Telemetry on {} since {}.", remote.unwrap_or("127.0.0.1:2942"), s(live, "/connected_at")),
            )
        } else if let Some(pc) = remote {
            ("• Game PC…".into(), WARN, WARN_LINE, format!("Looking for the game on {pc}: {}", s(live, "/status")))
        } else if port == "up" {
            ("• Connecting…".into(), WARN, WARN_LINE, s(live, "/status").to_string())
        } else if running {
            (
                "• Telemetry off".into(),
                WARN,
                WARN_LINE,
                "The game isn't serving Game Telemetry. Turn it on in the game: Options > FOIP, at the bottom.".into(),
            )
        } else if self.snap.is_null() {
            ("• Starting…".into(), DIM, LINE2, String::new())
        } else {
            ("• Game not running".into(), DIM, LINE2, "Start Star Citizen; this window picks it up on its own.".into())
        };
        let r = pill(ui, &text, fg, border).interact(Sense::click());
        if r.clicked() {
            self.check_open = !self.check_open;
        }
        r.on_hover_text(if tip.is_empty() { "Click to check telemetry".into() } else { format!("{tip} Click to check.") });
    }

    /// Each step from the setting to the stream, so it's plain which one is missing.
    fn checks(&self, live: &Value) -> Vec<Check> {
        // the demo (pictures) plays a running game serving telemetry
        let demo = std::env::var_os("SC_NETMON_DEMO").is_some();
        // the game on another PC: only the connection can be checked from here
        if let Some(pc) = telemetry::game_pc() {
            let on = b(live, "/connected");
            let mut v = vec![Check {
                ok: Some(on),
                what: if on { format!("Reading the game on {pc}") } else { format!("Can't reach the game on {pc}") },
                help: if on {
                    String::new()
                } else if s(live, "/status").starts_with(telemetry::LOCKED) {
                    "The game wants its passphrase: copy it on the game PC (Options > FOIP, at the bottom: Game Telemetry Passphrase) and paste it below.".into()
                } else {
                    format!("On the game PC, in Options > FOIP at the bottom: Game Telemetry on, and Local Services Access set to External. Its firewall must let other PCs reach port {}. ({})", pc.rsplit(':').next().unwrap_or("2942"), s(live, "/status"))
                },
            }];
            if on && crate::smart::sec_present(live, "game") && crate::smart::perf_block(live).is_none() {
                v.push(Check { ok: None, what: "Performance data is off".into(), help: "Turn on Game Telemetry Debug Info on the game PC (Options > FOIP, at the bottom).".into() });
            }
            if on {
                v.push(actions_check());
            }
            return v;
        }
        let running = has(&self.snap, "/pid") || demo;
        let port = if demo { "up" } else { s(&self.snap, "/game_telemetry/state") };
        let mut v = Vec::new();
        // 5.0 and later: the game's own switch, as its profile says
        if let Some(c) = crate::game_install::current().filter(crate::game_install::Channel::own_switch) {
            let s = crate::game_install::settings(&c.dir).unwrap_or_default();
            let on = s.enabled.unwrap_or(false);
            v.push(Check {
                ok: Some(on),
                what: if on { format!("Game Telemetry is on in {}", c.name) } else { format!("Game Telemetry is off in {}", c.name) },
                help: if on { String::new() } else { format!("In the game ({} {}): Options > FOIP, at the bottom: Game Telemetry: Yes.", c.name, c.version.as_deref().unwrap_or("")) },
            });
            if !demo {
                let pass = telemetry::passphrase().is_some();
                v.push(Check {
                    ok: if pass { Some(true) } else { None },
                    what: if telemetry::typed_passphrase().is_some() { "Passphrase: the one pasted below".into() } else if pass { "Passphrase: read from the game's profile".into() } else { "No passphrase yet".into() },
                    help: if pass { String::new() } else { "The game makes one when you turn Game Telemetry on. Or copy it in the game (Game Telemetry Passphrase) and paste it below.".into() },
                });
            }
        }
        v.push(Check { ok: if running { Some(true) } else { None }, what: if running { "Star Citizen is running".into() } else { "Star Citizen isn't running".into() }, help: String::new() });
        if running {
            v.push(Check {
                ok: Some(port == "up"),
                what: if port == "up" { "The game serves telemetry on port 2942".into() } else if port == "other" { "Port 2942 is in use by another program".into() } else { "The game doesn't serve telemetry".into() },
                help: match port {
                    "up" => String::new(),
                    "other" => "The game can't use it while that program has it. Restart the PC if you don't know which one it is.".into(),
                    _ => "Turn on Game Telemetry in the game: Options > FOIP, at the bottom. It starts as you enter the verse. If it's on already, restart the game.".into(),
                },
            });
        }
        if port == "up" {
            let on = b(live, "/connected") || demo;
            v.push(Check { ok: Some(on), what: if on { "Star-Panel is reading it".into() } else { "Star-Panel can't read it".into() }, help: if on {
                String::new()
            } else if s(live, "/status").starts_with(telemetry::LOCKED) {
                "The game wants its passphrase. In the game: Options > FOIP, at the bottom: Game Telemetry Passphrase. Click it to copy it, then paste it below.".into()
            } else {
                s(live, "/status").to_string()
            } });
            // 5.0 sends the game block; its performance part only with Debug Info on
            if on && crate::smart::sec_present(live, "game") {
                let perf = crate::smart::perf_block(live).is_some();
                v.push(Check {
                    ok: if perf { Some(true) } else { None },
                    what: if perf { "Performance data is coming in".into() } else { "Performance data is off".into() },
                    help: if perf { String::new() } else { "For ping, server and frame rates, turn on Game Telemetry Debug Info in the game (Options > FOIP, at the bottom). Everything else works without it.".into() },
                });
            }
            if on && !demo && crate::game_install::current().is_some_and(|c| c.own_switch()) {
                v.push(actions_check());
            }
        }
        v
    }

    fn check_window(&mut self, ctx: &egui::Context, live: &Value) {
        if !self.check_open {
            self.check = None;
            return;
        }
        if self.check.as_ref().is_none_or(|(at, _)| at.elapsed().as_secs() >= 1) {
            self.check = Some((std::time::Instant::now(), self.checks(live)));
        }
        let list = self.check.as_ref().map(|c| c.1.clone()).unwrap_or_default();
        let (mut open, mut copy) = (true, false);
        egui::Window::new("Telemetry check").open(&mut open).collapsible(false).resizable(false).default_width(460.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            for c in &list {
                ui.horizontal(|ui| {
                    let (mark, col) = match c.ok { Some(true) => ("OK", OK), Some(false) => ("NO", BAD), None => ("--", WARN) };
                    ui.label(RichText::new(mark).monospace().size(13.0).color(col));
                    ui.add(Label::new(RichText::new(&c.what).size(13.5).color(TEXT)).wrap());
                });
                if !c.help.is_empty() {
                    ui.add(Label::new(RichText::new(&c.help).size(12.0).color(DIM)).wrap());
                }
                ui.add_space(3.0);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Passphrase").size(12.5).color(DIM)).on_hover_text("In the game: Options > FOIP, at the bottom: Game Telemetry Passphrase. It's read from there by itself; paste one only to use another.");
                let have = telemetry::typed_passphrase().is_some();
                let from_game = !have && telemetry::passphrase().is_some();
                let hint = if have { "saved; paste another to replace it" } else if from_game { "read from the game: nothing to paste" } else { "paste it here" };
                let edit = ui.add(egui::TextEdit::singleline(&mut self.phrase.0).password(true).hint_text(hint).desired_width(220.0));
                if edit.changed() {
                    self.phrase.1 = "";
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(!self.phrase.0.trim().is_empty(), egui::Button::new("Save")).clicked() || enter) && !self.phrase.0.trim().is_empty() {
                    self.phrase.1 = if telemetry::set_passphrase(&self.phrase.0) {
                        self.phrase.0.clear();
                        "Saved"
                    } else {
                        "That can't be it"
                    };
                }
                if have && ui.button("Forget").clicked() {
                    telemetry::set_passphrase("");
                    self.phrase.1 = "Forgotten";
                }
                ui.label(RichText::new(self.phrase.1).size(12.0).color(DIM));
            });
            // the game on another PC of the network
            ui.horizontal(|ui| {
                ui.label(RichText::new("Game PC").size(12.5).color(DIM)).on_hover_text("To run Star-Panel on another PC than the game (a laptop, a second screen): the game PC's network address, such as 192.168.1.20. Leave it empty when the game runs on this PC.\n\nIf you gave the game another port (grpc.client.server.port in user.cfg), add it: 192.168.1.20:2950, or 127.0.0.1:2950 for this PC.\n\nOn the game PC: Options > FOIP, at the bottom: Local Services Access: External. That lets any PC on your network read the game and trigger its actions, and the passphrase crosses the network unencrypted: only on a network you trust.");
                let edit = ui.add(egui::TextEdit::singleline(&mut self.game_pc.0).hint_text("this PC").desired_width(220.0));
                if edit.changed() {
                    self.game_pc.1 = "";
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Save").clicked() || enter {
                    self.game_pc.1 = if telemetry::set_game_pc(&self.game_pc.0) {
                        self.game_pc.0 = telemetry::game_pc().unwrap_or_default();
                        if self.game_pc.0.is_empty() { "This PC" } else { "Saved" }
                    } else {
                        "Not an address"
                    };
                }
                ui.label(RichText::new(self.game_pc.1).size(12.0).color(DIM));
            });
            // the game's own actions for the deck keys and voice commands (5.0)
            let mut use_actions = crate::actions::wanted();
            if ui
                .checkbox(&mut use_actions, RichText::new("Use the game's own actions for deck keys and voice").size(12.5))
                .on_hover_text("Where the game offers an action itself, a deck key or voice command asks the game to do it instead of pressing its key: it works without the game window in front, from another PC too, and with no key bound. Everything the game doesn't offer is still a key press.

Nothing is ever done by itself: only what you press or say. Needs Game Telemetry Actions on in the game (Options > FOIP, at the bottom).")
                .changed()
            {
                crate::actions::set_wanted(use_actions);
                crate::actions::shared().relist();
                self.check = None;
            }
            if telemetry::game_pc().is_some() {
                ui.add(Label::new(RichText::new("From another PC, the session can't read the game's log: contract pay and blueprints won't show up.").size(11.5).color(FAINT)).wrap());
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                copy = ui.button("Copy for a report").on_hover_text("These lines, with your versions. Nothing personal in them.").clicked();
            });
        });
        if copy {
            let mut t = format!("Star-Panel {} on {}\n", crate::update::RUNNING, std::env::consts::OS);
            for c in &list {
                t += &format!("[{}] {}\n", match c.ok { Some(true) => "ok", Some(false) => "NO", None => "--" }, c.what);
            }
            ctx.copy_text(t);
            self.toast = Some(("Copied".into(), std::time::Instant::now()));
        }
        self.check_open = open;
    }

    fn waiting(&mut self, ui: &mut Ui, live: &Value) {
        ui.add_space(ui.available_height() * 0.3);
        ui.vertical_centered(|ui| {
            let connected = b(live, "/connected");
            let remote = live.pointer("/remote").and_then(Value::as_str).filter(|r| !r.is_empty());
            use crate::smart::Where;
            let at = crate::smart::game_where(live);
            let title = match (connected, at) {
                (true, Some(Where::MainMenu)) => "Main menu",
                (true, Some(Where::Loading)) => "Loading",
                (true, _) => "Waiting for the game",
                (false, _) if remote.is_some() => "Looking for the game PC",
                _ => "No telemetry yet",
            };
            ui.label(big(title, 22.0, TEXT));
            ui.add_space(4.0);
            let msg = if connected {
                match at {
                    Some(Where::MainMenu) => "Connected. Choose a game mode and enter the verse; the cockpit fills in when you're in.".to_string(),
                    Some(Where::Loading) => "Connected. The cockpit fills in once the game has loaded.".to_string(),
                    _ => "Connected. Spawn your character and the cockpit fills in.".to_string(),
                }
            } else if let Some(pc) = remote {
                format!("Reading the game on {pc}: {}", s(live, "/status"))
            } else if self.snap.is_null() {
                "Starting…".to_string()
            } else if !has(&self.snap, "/pid") {
                "Star Citizen isn't running.".to_string()
            } else if s(&self.snap, "/game_telemetry/state") != "up" {
                "The game isn't serving Game Telemetry. Turn it on in the game: Options > FOIP, at the bottom.".to_string()
            } else {
                format!("Connecting: {}", s(live, "/status"))
            };
            ui.label(RichText::new(msg).size(14.0).color(DIM));
            if !connected && !self.snap.is_null() {
                ui.add_space(10.0);
                if ui.button("Check telemetry").on_hover_text("Each step from the setting to the game, and what to do about the one that's missing").clicked() {
                    self.check_open = true;
                }
            }
        });
    }

    // ------------------------------------------------------------ columns

    fn flight_card(&self, ui: &mut Ui, v: &Value) {
        let ins = |k: &str| format!("/flight/instruments/{k}");
        card(ui, |ui| {
            header(ui, "Flight", |ui| {
                if has(v, &ins("g_meter")) {
                    let (g, gmax) = (f(v, &ins("g_meter/current")), f(v, &ins("g_meter/max")));
                    let txt = if gmax > 0.0 { format!("G {g:.1} / {gmax:.1}") } else { format!("G {g:.1}") };
                    pill(ui, &txt, TEXT, LINE2).on_hover_text("Current G / most G the ship allows");
                }
            });
            ui.horizontal(|ui| {
                ui.label(big(format!("{:.0}", f(v, &ins("speed"))), 38.0, TEXT));
                ui.label(RichText::new("M/S").size(12.0).color(DIM));
            });
            // The game sends the largest float (3.4e38) when it has no altitude reading,
            // for example inside a hangar or out of range of a planet.
            let dash = || "—".to_string();
            // climb rate: the game's vertical speed, signed (+ green climbing, - amber descending)
            let vsi = f(v, &ins("vertical_speed_indicator"));
            let (climb, climb_col) = if vsi > 0.5 {
                (format!("+{vsi:.0} m/s"), OK)
            } else if vsi < -0.5 {
                (format!("-{:.0} m/s", -vsi), WARN)
            } else {
                ("0 m/s".to_string(), TEXT)
            };
            let radar_col = match self.insights.landing_cue {
                crate::smart::Level::Red => BAD,
                crate::smart::Level::Amber => WARN,
                crate::smart::Level::Calm => TEXT,
            };
            let items = [
                ("Hdg", format!("{:.0}°", f(v, &ins("heading")) % 360.0), TEXT),
                ("Alt", reading(f(v, &ins("altitude"))).map(distance).unwrap_or_else(dash), TEXT),
                ("Radar", reading(f(v, &ins("radar_altitude"))).map(distance).unwrap_or_else(dash), radar_col),
                ("Climb", climb, climb_col),
            ];
            let items: Vec<(&str, RichText)> = items.iter().map(|(k, val, col)| (*k, big(val.clone(), 15.0, *col))).collect();
            kv_grid(ui, 4, &items);
            // second row: air density, terrain closure, and transformation when the ship has it
            let mut more: Vec<(&str, String, Color32)> = vec![("Air density", format!("{:.2}", f(v, &ins("atmospheric_density"))), TEXT)];
            if let Some(c) = self.insights.closure {
                // how fast the ground is coming up (from radar altitude); the landing cue colours it
                let txt = if c > 0.5 { format!("{c:.0} m/s") } else if c < -0.5 { format!("-{:.0} m/s", -c) } else { "0 m/s".into() };
                more.push(("Closure", txt, if radar_col == TEXT { DIM } else { radar_col }));
            }
            for (lbl, key) in [("Transform", "transformation")] { // (VTOL is shown with the lights)
                if has(v, &format!("/flight/state/{key}")) {
                    let st = i(v, &format!("/flight/state/{key}"));
                    let col = match st {
                        3 => OK,
                        2 | 4 => WARN,
                        _ => TEXT,
                    };
                    more.push((lbl, name(DEPLOY, st).to_string(), col));
                }
            }
            ui.add_space(4.0);
            let more: Vec<(&str, RichText)> = more.iter().map(|(k, val, col)| (*k, big(val.clone(), 15.0, *col))).collect();
            kv_grid(ui, 4, &more);
        });
    }
}

/// The flight assists the ship has, and light amplification (the turret's too, in a ship that has one).
fn assists_card(ui: &mut Ui, v: &Value, turret: Option<&Value>) {
    {
        let enabled: Vec<(&str, bool)> = ASSIST
            .iter()
            .filter(|(_, key)| b(v, &format!("/flight/settings/{key}/enabled")))
            .map(|(lbl, key)| (*lbl, b(v, &format!("/flight/settings/{key}/active"))))
            .collect();
        let mut enabled = enabled;
        enabled.push(("Light amp", b(v, "/flight/settings/flight_light_amplification")));
        if let Some(t) = turret {
            enabled.push(("Turret light amp", b(t, "/light_amplification")));
        }
        card(ui, |ui| {
            grid(ui, 2, &enabled, |ui, (lbl, on)| toggle(ui, lbl, *on));
        });
    }
}

/// The four other vitals: (label, fraction for the bar, value text, bar colour).
fn other_vitals(a: &Value) -> [(&'static str, f64, String, Color32); 4] {
    let oxy = frac(a, "/vitals/oxygen");
    let food = frac(a, "/vitals/hunger");
    let water = frac(a, "/vitals/thirst");
    let t = f(a, "/vitals/body_temperature/current");
    let tcol = if (35.0..=38.5).contains(&t) { BLUE } else if (33.0..=40.0).contains(&t) { WARN } else { BAD };
    [
        ("O2", oxy, format!("{:.0}%", oxy * 100.0), level(oxy)),
        ("Temp", ((t - 30.0) / 12.0).clamp(0.0, 1.0), format!("{t:.1}°"), tcol),
        ("Food", food, format!("{:.0}%", food * 100.0), level(food)),
        ("Water", water, format!("{:.0}%", water * 100.0), level(water)),
    ]
}

fn body_card(ui: &mut Ui, a: &Value, figure_height: f32, picture: Option<&egui::TextureHandle>, ins: &crate::smart::Insights) {
    let h = frac(a, "/vitals/health");
    let (status, col) = if h >= 0.75 {
        ("Healthy", OK)
    } else if h >= 0.4 {
        ("Injured", WARN)
    } else {
        ("Critical", BAD)
    };
    card(ui, |ui| {
        // the character fills the bay; the nameplate and status sit on the glass
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, figure_height + 10.0), Sense::hover());
        match picture {
            Some(tex) => {
                // character picture, fitted to the bay; tinted amber/red as health drops
                let size = tex.size_vec2();
                let area = rect.shrink2(Vec2::new(0.0, 4.0));
                let scale = (area.width() / size.x).min(area.height() / size.y);
                let img = Rect::from_center_size(area.center(), size * scale);
                let tint = if h >= 0.75 {
                    Color32::WHITE
                } else if h >= 0.4 {
                    Color32::from_rgb(255, 225, 170)
                } else {
                    Color32::from_rgb(255, 160, 160)
                };
                ui.painter().image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            }
            None => {
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                body_figure(&mut inner, if h >= 0.75 { BLUE } else { col }, figure_height);
            }
        }
        crate::steel::bay_glass(ui, rect); // suit-bay glass: scan lines and a reflection
        crate::steel::nameplate_at(ui, rect.left_top() + Vec2::new(6.0, 6.0), "Body");
        ui.painter().text(rect.right_top() + Vec2::new(-8.0, 8.0), Align2::RIGHT_TOP, status.to_uppercase(), FontId::proportional(11.0), col);
        side_gauges(ui, rect, a); // oxygen, body temp, food, water on the glass
        vitals_strip(ui, a);
        {
            // time left while oxygen or body temperature runs down
            if let Some(e) = &ins.oxygen {
                // amber, red under a minute; the rate and when the low / critical warnings come
                let mut detail = ins.o2_rate.map(|r| format!("falling {:.0}% a minute", r * 6000.0)).unwrap_or_default();
                if e.secs > 180.0 {
                    detail += &format!(" · low in {}", crate::session::dur(e.secs - 180.0));
                }
                if e.secs > 60.0 {
                    detail += &format!(" · critical in {}", crate::session::dur(e.secs - 60.0));
                }
                callout_box(ui, if e.secs < 60.0 { BAD } else { WARN }, &format!("Oxygen: {} left", crate::session::dur(e.secs)), detail.trim_start_matches(" · "));
            }
            if let Some(e) = &ins.body_temp {
                let txt = if e.secs <= 0.0 { format!("Body temp {}", e.text) } else { format!("Body temp reaches {} in {}", e.what, e.text) };
                ui.label(RichText::new(txt).size(12.0).strong().color(eta_color(e.level)));
            }
        }
    });
}

/// Vertical med-bay gauges on the glass either side of the figure: O2 and Temp on the left,
/// Food and Water on the right.
fn side_gauges(ui: &Ui, rect: Rect, a: &Value) {
    let p = ui.painter();
    let v = other_vitals(a);
    // sized from the bay: the ship's small panel and the big on-foot one look alike
    let s = (rect.width() / 290.0).clamp(1.0, 1.7);
    let (bw, gap, label_px, value_px) = (12.0 * s, 40.0 * s, 10.0 * s.min(1.3), 12.5 * s.min(1.3));
    let top = rect.top() + 40.0;
    let h = (rect.height() - 70.0 - value_px).max(80.0);
    let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, 200);
    for (k, (name, fr, txt, c)) in v.iter().enumerate() {
        let left_side = k < 2;
        let slot = (k % 2) as f32;
        let x = if left_side { rect.left() + 16.0 * s + slot * gap } else { rect.right() - 16.0 * s - bw - (1.0 - slot) * gap };
        let bar = Rect::from_min_size(pos2(x, top + 16.0 * s.min(1.3)), Vec2::new(bw, h));
        p.text(pos2(bar.center().x + 1.0, top + 1.0), Align2::CENTER_TOP, name.to_uppercase(), FontId::proportional(label_px), shadow);
        p.text(pos2(bar.center().x, top), Align2::CENTER_TOP, name.to_uppercase(), FontId::proportional(label_px), Color32::from_rgb(0xa8, 0xb6, 0xc8));
        p.rect_filled(bar, CornerRadius::same(3), Color32::from_rgba_unmultiplied(0x0a, 0x10, 0x18, 200));
        let fill = Rect::from_min_max(pos2(bar.left(), bar.bottom() - bar.height() * *fr as f32), bar.max);
        if matches!(*name, "Food" | "Water") && *fr <= FLASH_AT {
            paint_flash(ui, bar, fill, *c, 3.0); // food / water at 15 % or less
        } else {
            p.rect_filled(fill, CornerRadius::same(3), *c);
        }
        for t in 1..4 {
            let y = bar.bottom() - bar.height() * t as f32 / 4.0;
            p.line_segment([pos2(bar.left(), y), pos2(bar.right(), y)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 140)));
        }
        let tc = if *c == BLUE || *c == OK { TEXT } else { *c };
        p.text(pos2(bar.center().x + 1.0, bar.bottom() + 5.0), Align2::CENTER_TOP, txt, FontId::proportional(value_px), shadow);
        p.text(pos2(bar.center().x, bar.bottom() + 4.0), Align2::CENTER_TOP, txt, FontId::proportional(value_px), tc);
    }
}

/// Med-bay readout under the character: health with its bar, heart rate with a live trace.
fn vitals_strip(ui: &mut Ui, a: &Value) {
    let h = frac(a, "/vitals/health");
    let hr = f(a, "/vitals/heart_rate");
    ui.add_space(4.0);
    let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([sep.left_center(), sep.right_center()], Stroke::new(1.0_f32, Color32::from_white_alpha(28)));
    ui.add_space(4.0);
    ui.columns(2, |cols| {
        // health: number and bar
        cols[0].horizontal(|ui| {
            kv(ui, "Health", big(format!("{:.0}", f(a, "/vitals/health/current")), 28.0, TEXT));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(26.0);
                bar(ui, h, if h >= 0.75 { OK } else if h >= 0.4 { WARN } else { BAD });
            });
        });
        // heart: number and a heartbeat trace that beats at the real rate
        cols[1].horizontal(|ui| {
            kv(ui, "Heart", big(format!("♥ {hr:.0}"), 28.0, HEART));
            ui.add_space(6.0);
            let w = ui.available_width().max(40.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 44.0), Sense::hover());
            heartbeat(ui, r, hr);
        });
    });
}

/// One heartbeat shape over a beat (0..1): small P wave, sharp QRS spike, rounded T wave.
fn ecg(t: f32) -> f32 {
    let bump = |c: f32, w: f32, h: f32| h * (-((t - c) / w).powi(2)).exp();
    bump(0.15, 0.035, 0.12) - bump(0.30, 0.012, 0.18) + bump(0.33, 0.012, 1.0) - bump(0.36, 0.014, 0.32) + bump(0.62, 0.06, 0.26)
}

/// The heartbeat trace. Smooth like a monitor: the beat phase is integrated frame to frame
/// (a new heart-rate reading changes the speed, never jumps the trace), the rate itself is
/// eased over a few seconds, and the trace scrolls at a fixed 45 px/s like ECG paper, so
/// beats keep the same spacing however wide the strip is.
fn heartbeat(ui: &Ui, r: Rect, bpm: f64) {
    const SWEEP: f32 = 45.0; // px per second
    let p = ui.painter_at(r);
    let mid = r.center().y + 6.0;
    let id = egui::Id::new("heartbeat-state");
    let now = ui.input(|i| i.time);
    // (phase in beats, last time, eased rate in beats per second)
    let (mut phase, last, mut rate) = ui.ctx().data(|d| d.get_temp::<(f64, f64, f64)>(id)).unwrap_or((0.0, now, bpm / 60.0));
    let dt = (now - last).clamp(0.0, 0.25);
    let target = (bpm / 60.0).max(0.0);
    rate += (target - rate) * (dt / 2.5).min(1.0); // ease towards the new reading over ~2.5 s
    phase += rate * dt;
    ui.ctx().data_mut(|d| d.insert_temp(id, (phase, now, rate)));
    if bpm <= 0.0 && rate < 0.05 {
        p.line_segment([pos2(r.left(), mid), pos2(r.right(), mid)], Stroke::new(1.5_f32, FAINT));
        return;
    }
    let pts: Vec<Pos2> = (0..=r.width() as i32)
        .map(|x| {
            let ago = (r.width() - x as f32) / SWEEP; // seconds ago at this pixel
            let ph = (phase - rate * ago as f64).rem_euclid(1.0) as f32;
            pos2(r.left() + x as f32, mid - ecg(ph) * 20.0)
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(1.6_f32, HEART)));
    ui.ctx().request_repaint_after(MOVING);
}

fn eta_color(l: crate::smart::Level) -> Color32 {
    match l {
        crate::smart::Level::Red => BAD,
        crate::smart::Level::Amber => WARN,
        crate::smart::Level::Calm => DIM,
    }
}

/// Wallet plus this session: earnings, aUEC/h, time, and the latest timeline entries.
fn session_card(ui: &mut Ui, a: &Value, sess: &crate::session::Session) {
    use crate::session::{clock, dur};
    card(ui, |ui| {
        header(ui, "Session", |ui| {
            if sess.active {
                ui.label(RichText::new(dur(sess.elapsed())).size(12.0).strong().color(DIM));
            }
        });
        ui.horizontal(|ui| {
            ui.label(label("Wallet"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match i(a, "/state/uec_balance") {
                    0 => ui.label(RichText::new("not sent").size(14.0).color(DIM)).on_hover_text("The game isn't sending your balance (or it's 0). Earnings are added up from the mission payments in its log."),
                    b => ui.label(RichText::new(format!("{} aUEC", thousands(b))).monospace().size(14.0)),
                };
            });
        });
        let earned = sess.earned();
        let col = if earned > 0 { OK } else if earned < 0 { BAD } else { DIM };
        ui.horizontal(|ui| {
            ui.label(label("Earned"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(h) = sess.per_hour() {
                    ui.label(RichText::new(format!("{}/h", thousands(h as i64))).size(11.5).color(DIM));
                }
                ui.label(RichText::new(format!("{}{} aUEC", if earned > 0 { "+" } else { "" }, thousands(earned))).monospace().size(14.0).color(col));
            });
        });
        if !sess.trail().is_empty() {
            ui.add(Label::new(RichText::new(format!("Route: {}", sess.trail().join(" › "))).size(11.5).color(DIM)).truncate());
        }
        let recent: Vec<&(u64, String)> = sess.timeline.iter().rev().take(4).collect();
        if !recent.is_empty() {
            ui.add_space(2.0);
            for (t, s) in recent {
                ui.add(Label::new(RichText::new(format!("{}  {s}", clock(*t))).size(11.5).color(DIM)).truncate());
            }
        }
    });
}

/// What can be harvested here, exactly as the harvestable map lists it, for the ship you're in
/// (mining / salvage / ground vehicle) or on foot. Location from the game (5.0) or picked here.
/// The refinery card while you are at a refinery or quantum travelling to one (5.0), otherwise
/// the Resources card.
fn resources_or_refinery(ui: &mut Ui, live: &Value) {
    let Some((r, eta)) = crate::refinery::here(live) else {
        resources_card(ui, live, false);
        return;
    };
    // both are of use at a refinery: the card you switch to stays until you leave this one
    let id = egui::Id::new("mining-at-refinery");
    let harvest = crate::resources::category(live).is_some();
    let mining = harvest && ui.data(|d| d.get_temp::<String>(id)).is_some_and(|p| p == r.id);
    let switch = if mining { resources_card(ui, live, true) } else { refinery_card(ui, r, eta, harvest) };
    if switch {
        ui.data_mut(|d| if mining { d.remove::<String>(id) } else { d.insert_temp(id, r.id.clone()) });
    }
}

fn pct(v: i32) -> String {
    if v > 0 { format!("+{v}%") } else { format!("−{}%", -v) }
}

/// `harvest`: there's a mining card to switch to; true when that was clicked.
fn refinery_card(ui: &mut Ui, r: &crate::refinery::Refinery, eta: Option<f64>, harvest: bool) -> bool {
    let mut switch = false;
    card(ui, |ui| {
        header(ui, "Refinery", |ui| {
            // (this card stands where the mining card is elsewhere, so it has its Map button too)
            if ui.small_button("Map").on_hover_text("Open the harvestable map here").clicked() {
                crate::resources::open_map(Some(&r.place));
            }
            if harvest && ui.small_button("Mining").on_hover_text("What can be harvested around here").clicked() {
                switch = true;
            }
            match eta {
                Some(s) => {
                    pill(ui, &format!("Arriving · {}", if s >= 60.0 { format!("{:.0}m {:02.0}s", (s / 60.0).floor(), s % 60.0) } else { format!("{s:.0}s") }), BLUE_TXT, LINE2);
                }
                None => {
                    pill(ui, "Here", OK, OK_LINE);
                }
            }
        });
        ui.label(big(crate::resources::place_name(&r.place), 15.0, TEXT));
        if r.bonuses.is_empty() {
            ui.label(RichText::new("No ore bonuses here.").size(12.0).color(DIM));
            return;
        }
        for (ore, v) in &r.bonuses {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ore).size(13.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(pct(*v)).size(12.0).monospace().color(if *v > 0 { OK } else { BAD }));
                });
            });
        }
        ui.label(RichText::new("Other ores: no bonus").size(10.5).color(FAINT));
    });
    switch
}

/// The resource signatures a scan can show for the rocks here: a ship rock's number for each cluster
/// size the game spawns it in (the likeliest highlighted, the odds on hover); ROC and hand deposits
/// read one number each, so their row counts them.
fn rs_list(ui: &mut Ui, cat: &str, rows: &[&crate::resources::Entry]) {
    /// signatures shown up to this many rocks or deposits
    const MAX_RS: u32 = 6;
    use crate::resources as res;
    let sig = res::signatures();
    let chip = |ui: &mut Ui, n: u32, value: u32, best: bool, tip: String| {
        let text = RichText::new(thousands(value as i64)).size(12.0).monospace().color(if best { OK } else { TEXT });
        let f = Frame::new().fill(if best { Color32::from_rgb(0x14, 0x2c, 0x22) } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(3)).inner_margin(Margin::symmetric(4, 1));
        f.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.add(Label::new(RichText::new(format!("×{n}")).size(10.0).color(DIM)).extend());
                ui.add(Label::new(text).extend());
            });
        })
        .response
        .on_hover_text(tip);
    };
    // a chip's width before it's drawn (its frame's margins included)
    let chip_w = |ui: &Ui, n: u32, value: u32| -> f32 {
        let v = ui.painter().layout_no_wrap(thousands(value as i64), FontId::monospace(12.0), TEXT).size().x;
        let l = ui.painter().layout_no_wrap(format!("×{n}"), FontId::proportional(10.0), DIM).size().x;
        v + l + 3.0 + 8.0 + 2.0
    };
    // chips in rows that fit the card: a row ends before a chip would run past the edge
    // (horizontal_wrapped can't know a frame's width until it's drawn, so it let them overflow)
    let rows_of = |ui: &mut Ui, indent: f32, items: Vec<(u32, u32, bool, String)>| {
        let room = ui.available_width() - indent;
        let mut lines: Vec<Vec<(u32, u32, bool, String)>> = vec![Vec::new()];
        let mut used = 0.0;
        for it in items {
            let w = chip_w(ui, it.0, it.1) + 2.0;
            if used + w > room && !lines.last().unwrap().is_empty() {
                lines.push(Vec::new());
                used = 0.0;
            }
            used += w;
            lines.last_mut().unwrap().push(it);
        }
        for line in lines {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                if indent > 0.0 {
                    ui.add_space(indent);
                }
                for (n, v, best, tip) in line {
                    chip(ui, n, v, best, tip);
                }
            });
        }
    };
    match cat {
        "ship" | "both" => {
            let here: Vec<(&str, &res::ShipRock)> = rows.iter().filter_map(|r| sig.ship.get(&r.item).map(|s| (r.item.as_str(), s))).collect();
            if here.is_empty() {
                return;
            }
            ui.add_space(4.0);
            ui.label(RichText::new("RS SIGNATURES").size(10.5).strong().color(DIM))
                .on_hover_text("What your scan shows: a rock's number times the rocks in the cluster. Only the cluster sizes the game spawns each rock in; the likeliest in green.");
            let w = ui.available_width();
            let name_w = (w * 0.34).clamp(80.0, 130.0);
            // every row the same way: the numbers beside the names if all of them fit, else under each
            let width_of = |rock: &res::ShipRock| -> f32 { rock.sizes.iter().filter(|s| s.0 <= MAX_RS).map(|&(n, _)| chip_w(ui, n, rock.rs * n)).sum() };
            let beside = here.iter().all(|(_, r)| name_w + width_of(r) <= w);
            let mut seen = Vec::new();
            for (name, rock) in here {
                if seen.contains(&name) {
                    continue;
                }
                seen.push(name);
                let best = rock.sizes.iter().filter(|s| s.0 <= MAX_RS).max_by_key(|s| s.1).map(|s| s.0).unwrap_or(1);
                let items: Vec<(u32, u32, bool, String)> = rock
                    .sizes
                    .iter()
                    .filter(|s| s.0 <= MAX_RS)
                    .map(|&(n, p)| {
                        let what = if n == 1 { "a single rock".to_string() } else { format!("{n} rocks") };
                        (n, rock.rs * n, n == best, format!("{name}: {what}, {p} % of its clusters"))
                    })
                    .collect();
                if beside {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(name_w, 18.0), Sense::hover());
                        ui.painter().with_clip_rect(r).text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(12.0), TEXT);
                        for (n, v, b, tip) in items {
                            chip(ui, n, v, b, tip);
                        }
                    });
                } else {
                    ui.label(RichText::new(name).size(12.0).color(TEXT));
                    rows_of(ui, 8.0, items);
                }
            }
        }
        "vehicle" | "hand" => {
            let d = if cat == "vehicle" { &sig.vehicle } else { &sig.hand };
            if d.rs == 0 {
                return;
            }
            ui.add_space(4.0);
            let what = if cat == "vehicle" { "ROC deposit" } else { "hand deposit" };
            ui.label(RichText::new("RS SIGNATURES").size(10.5).strong().color(DIM))
                .on_hover_text(format!("Every {what} reads {}, so the number counts them, not which mineral.", thousands(d.rs as i64)));
            rows_of(ui, 0.0, (1..=MAX_RS).map(|n| (n, d.rs * n, false, format!("{n} {what}{}", if n == 1 { "" } else { "s" }))).collect());
            let groups: Vec<String> = rows.iter().filter_map(|r| res::deposit_group(d, &r.item).map(|(a, b)| format!("{} {a}–{b}", r.item))).collect();
            if !groups.is_empty() {
                ui.add(Label::new(RichText::new(format!("Every {what} reads {}. Groups here: {}.", thousands(d.rs as i64), groups.join(", "))).size(10.5).color(FAINT)).wrap());
            }
        }
        _ => {}
    }
}

/// `refinery`: there's a refinery card to switch back to; true when that was clicked.
fn resources_card(ui: &mut Ui, live: &Value, refinery: bool) -> bool {
    use crate::resources as res;
    let Some((cat, title)) = res::category(live) else { return false };
    let mut switch = false;
    let table = res::get();
    let found = res::current_place(live);
    // the game says where you are (5.0): that's shown, and another place can be looked at until you
    // move (the game's place changes); without it, the place picked by hand, saved
    let game_here = found.as_ref().filter(|(_, g)| *g).map(|(p, _)| p.clone());
    let look_id = egui::Id::new("res-look");
    let look: Option<(String, String)> = ui.data(|d| d.get_temp(look_id)).filter(|(_, at): &(String, String)| game_here.as_deref() == Some(at.as_str()));
    let here = match (&look, &found) {
        (Some((other, _)), _) => Some((other.clone(), false)),
        (None, f) => f.clone(),
    };
    card(ui, |ui| {
        header(ui, title, |ui| {
            if ui.small_button("Map").on_hover_text("Open the harvestable map here").clicked() {
                res::open_map(here.as_ref().map(|(p, _)| p.as_str()));
            }
            if refinery && ui.small_button("Refinery").on_hover_text("This station's refinery bonuses").clicked() {
                switch = true;
            }
        });
        let shown = here.as_ref().map(|(p, _)| p.clone());
        let current = match (&shown, &game_here) {
            (Some(p), Some(g)) if p == g => format!("{}  · {}", res::place_name(p), if res::place_from_game(live).is_some() { "here" } else { "near here" }),
            (Some(p), _) => res::place_name(p),
            (None, _) => "Pick your location".into(),
        };
        let mut pick: Option<String> = None;
        egui::ComboBox::from_id_salt("res-place").selected_text(current).width(ui.available_width() - 8.0).height(420.0).show_ui(ui, |ui| {
            if let Some(g) = &game_here {
                if ui.selectable_label(shown.as_ref() == Some(g), RichText::new(format!("Where you are: {}", res::place_name(g))).strong()).clicked() {
                    pick = Some(g.clone());
                }
                ui.separator();
            }
            let mut last = (String::new(), "");
            for (sys, group, id, label) in table.picker() {
                if sys != last.0 {
                    ui.label(RichText::new(sys.to_uppercase()).size(11.0).strong().color(DIM));
                }
                if (sys != last.0 || group != last.1) && !label.starts_with(group) {
                    ui.label(RichText::new(group).size(10.5).color(FAINT));
                }
                last = (sys.clone(), group);
                if ui.selectable_label(shown.as_ref() == Some(&id), &label).clicked() {
                    pick = Some(id);
                }
            }
        });
        if let Some(id) = pick {
            match &game_here {
                Some(g) if *g == id => ui.data_mut(|d| d.remove::<(String, String)>(look_id)),
                Some(g) => ui.data_mut(|d| d.insert_temp(look_id, (id, g.clone()))),
                None => res::set_picked(&id),
            }
        }
        if look.is_some() {
            ui.label(RichText::new("Not where you are: back to it when you move, or pick \"Where you are\".").size(10.5).color(FAINT));
        }
        let Some((place, _)) = here else {
            ui.label(RichText::new("The game isn't naming a place here: pick where you are above. It's followed by itself after your next jump or station.").size(11.5).color(DIM));
            return;
        };
        let rows = table.rows_for(&place, cat);
        if rows.is_empty() {
            ui.label(RichText::new(format!("The map lists no {} here.", title.to_lowercase())).size(12.0).color(DIM));
            return;
        }
        // grouped by the map's sections (Nyx I has one per ground type)
        let mut section = String::new();
        let mut shown = 0;
        for r in &rows {
            if shown >= 14 {
                break;
            }
            if r.section != section {
                section = r.section.clone();
                if section != title || rows.iter().any(|x| x.section != section) {
                    ui.label(RichText::new(&section).size(10.5).color(DIM));
                }
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(&r.item).size(13.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(&r.value).size(11.5).monospace().color(DIM)).truncate());
                });
            });
            shown += 1;
        }
        if rows.len() > shown {
            ui.label(RichText::new(format!("+{} more on the map", rows.len() - shown)).size(11.0).color(FAINT));
        }
        rs_list(ui, cat, &rows);
        // where each mineable ore here refines best (mining only; salvage isn't refined)
        if cat != "salvage" {
            let mut seen: Vec<String> = Vec::new();
            let best: Vec<(String, &str, i32)> = rows
                .iter()
                .filter_map(|r| {
                    let ore = r.item.clone();
                    if seen.contains(&ore) {
                        return None;
                    }
                    seen.push(ore.clone());
                    crate::refinery::best(&ore).map(|(st, v)| (ore, st, v))
                })
                .take(6)
                .collect();
            if !best.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("BEST REFINERY").size(10.5).strong().color(DIM));
                for (ore, st, v) in best {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(ore).size(12.0).color(DIM));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(pct(v)).size(11.5).monospace().color(OK));
                            ui.label(RichText::new(st).size(11.5).monospace().color(TEXT));
                        });
                    });
                }
            }
        }
        let notes = table.notes_for(&place, cat);
        for n in notes {
            ui.add(Label::new(RichText::new(n).size(10.5).color(FAINT)).wrap());
        }
        if let Some(p) = table.resolve(&place).filter(|p| !p.note.is_empty()) {
            ui.add(Label::new(RichText::new(&p.note).size(10.5).color(FAINT)).wrap());
        }
    });
    switch
}

impl Cockpit {
    /// Deck builder dialog: pick pages, optionally set the Auto profile rules, build.
    /// Voice callouts for things that just changed, and the notices from the session log.
    fn callouts(&mut self, live: &Value) {
        use crate::alerts::say;
        // a refinery countdown reached zero (said once, also when several finish together)
        if self.refinery.newly_finished() > 0 && self.sound_on {
            say("job_complete");
        }
        let ins = &self.insights;
        if self.sound_on && ins.o2_turned_amber {
            say("oxygen_low");
        }
        // too low and too fast: "Terrain", repeated every 5 s while it lasts (say() won't repeat a
        // line sooner than that)
        if self.sound_on && ins.too_low_fast {
            say("altitude");
        }
        // diving at the ground: "Check altitude", once per dive
        if self.sound_on && ins.check_altitude {
            say("check_altitude");
        }
        // radar altitude callouts on the way down: "Five hundred" … "Five"
        if let (true, Some(h)) = (self.sound_on, ins.radar_callout) {
            say(&format!("radar_{h}"));
        }
        let actor = live.pointer("/sections/actor").filter(|x| !x["stale"].as_bool().unwrap_or(true)).map(|x| &x["data"]);
        let vs = live.pointer("/sections/vehicle").filter(|x| !x["stale"].as_bool().unwrap_or(true)).map(|x| &x["data"]["state"]);
        let radiation = actor.map(|a| f(a, "/environment/ambient_radiation_rate") > 0.0).unwrap_or(false);
        let qt_ready = vs.map(|v| matches!(i(v, "/quantum_travel/state"), 2 | 3) && f(v, "/quantum_travel/spool_ratio") >= 0.99).unwrap_or(false);
        let connected = b(live, "/connected");
        let w = &mut self.was;
        let mut lines: Vec<&'static str> = Vec::new();
        if radiation && !w.radiation {
            lines.push("radiation_detected");
        }
        let qt_state = vs.and_then(|v| v.pointer("/quantum_travel/state")).and_then(Value::as_i64);
        lines.extend(quantum_lines(w.qt_state, qt_state, w.quantum, ins.quantum));
        w.qt_state = qt_state;
        if ins.arriving {
            lines.push("arriving");
        }
        if qt_ready && !w.qt_ready && !ins.quantum {
            lines.push("quantum_ready");
        }
        if connected && !w.connected {
            lines.push("telemetry_connected");
        }
        (w.radiation, w.quantum, w.qt_ready, w.connected) = (radiation, ins.quantum, qt_ready, connected);
        for (line, text) in std::mem::take(&mut self.session.notices) {
            lines.push(line);
            self.toast = Some((text, std::time::Instant::now()));
        }
        if self.sound_on {
            for l in lines {
                say(l);
            }
        }
    }

    /// Voice settings: on/off, volume, categories, test.
    fn voice_dialog(&mut self, ctx: &egui::Context) {
        if !self.voice_open {
            return;
        }
        let mut open = true;
        let mut s = crate::alerts::voice_settings();
        let before = s.clone();
        let mut sound = self.sound_on;
        egui::Window::new("Sound").open(&mut open).collapsible(false).resizable(false).default_width(320.0).show(ctx, |ui| {
            ui.checkbox(&mut sound, "Sound on").on_hover_text("All alert sounds: tones, Geiger ticking and voice callouts");
            ui.separator();
            ui.add_enabled_ui(sound, |ui| {
            ui.checkbox(&mut s.on, "Speak callouts (instead of tones where there's a line)");
            ui.horizontal(|ui| {
                ui.label("Volume");
                ui.add(egui::Slider::new(&mut s.volume, 0.1..=1.0).show_value(false));
            });
            ui.add_space(4.0);
            for (k, name) in crate::alerts::VOICE_CATEGORIES.iter().enumerate() {
                ui.checkbox(&mut s.categories[k], *name);
            }
            ui.add_space(4.0);
            let voices = crate::alerts::VOICES;
            let chosen = voices.iter().find(|v| v.id == s.voice).unwrap_or(&voices[0]);
            let mut picked = None;
            ui.horizontal(|ui| {
                ui.label("Voice");
                egui::ComboBox::from_id_salt("callout-voice").selected_text(format!("{} · {}", chosen.name, chosen.about)).show_ui(ui, |ui| {
                    for v in voices {
                        if ui.selectable_label(v.id == chosen.id, format!("{} · {}", v.name, v.about)).clicked() {
                            picked = Some(v.id);
                        }
                    }
                });
                if ui.button("Test").clicked() {
                    crate::alerts::set_voice_settings(s.clone());
                    crate::alerts::say("quantum_ready");
                }
            });
            if let Some(id) = picked {
                // a new voice: say something in it straight away
                s.voice = id.to_string();
                crate::alerts::set_voice_settings(s.clone());
                crate::alerts::say("quantum_ready");
            }
            let chosen = voices.iter().find(|v| v.id == s.voice).unwrap_or(&voices[0]);
            ui.label(RichText::new(format!("Voice: {}.", chosen.credit)).size(10.5).color(FAINT));
            });
        });
        if sound != self.sound_on {
            self.sound_toggle_clicked = true;
        }
        if s != before {
            crate::alerts::set_voice_settings(s);
        }
        if !open {
            self.voice_open = false;
        }
    }

    /// The OpenDeck plugin was left behind by an update: say so, and offer to renew it.
    fn plugin_banner(&mut self, ctx: &egui::Context) {
        self.plugin.tick();
        let p = &self.plugin;
        let (msg, col) = match (&p.result, &p.behind) {
            _ if p.dismissed => return,
            (Some((m, ok)), _) => (m.clone(), if *ok { OK } else { WARN }),
            (None, Some(v)) => {
                let what = format!("Your OpenDeck plugin is still {v}; this window is {}. New keys and fixes are missing on the deck.", crate::update::RUNNING);
                let how = match (p.can_update, p.opendeck_running) {
                    (false, _) => " Install the plugin from the download to renew it.",
                    (true, true) => " Close OpenDeck (also in the tray) to update it.",
                    (true, false) => " Your placed keys stay as they are.",
                };
                (what + how, WARN)
            }
            (None, None) => return,
        };
        let done = matches!(p.result, Some((_, true)));
        let ready = p.behind.is_some() && p.can_update && !p.opendeck_running;
        let (mut update, mut dismiss) = (false, false);
        egui::TopBottomPanel::top("plugin").frame(Frame::new().fill(Color32::from_rgb(0x3a, 0x2e, 0x12)).inner_margin(Margin::symmetric(18, 8))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    dismiss = ui.button(if done { "OK" } else { "Not now" }).clicked();
                    if !done && self.plugin.can_update {
                        update = ui.add_enabled(ready, egui::Button::new("Update plugin")).clicked();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(&msg).size(12.5).color(col)).wrap());
                    });
                });
            });
        });
        if update {
            self.plugin.update();
        }
        if dismiss {
            self.plugin.dismissed = true; // until the next start
        }
    }

    /// The version and the game data in use; what's new when a newer program or newer data is out.
    fn update_dialog(&mut self, ctx: &egui::Context) {
        use crate::update::Job;
        if !self.update.open {
            return;
        }
        let mut open = true;
        let at = ctx.screen_rect().center_top() + Vec2::new(-200.0, 160.0);
        let (app, data, job) = (self.update.available(), self.update.data_available(), self.update.job());
        let small = |t: String| RichText::new(t).size(11.5).color(DIM);
        egui::Window::new("Version and data").default_pos(at).open(&mut open).collapsible(false).resizable(false).default_width(400.0).show(ctx, |ui| {
            let using = crate::datapack::in_use();
            ui.label(small(format!("Star-Panel {}", crate::update::RUNNING)));
            ui.label(small(format!("Game data: {} (set {})", using.game, using.pack)));
            if let Some(r) = &app {
                ui.separator();
                ui.label(big(format!("Star-Panel {} is available", r.version), 15.0, TEXT));
                if !r.notes.is_empty() {
                    ui.add(Label::new(RichText::new(&r.notes).size(12.5)).wrap());
                }
                ui.label(small("Download it and install it over this one. Your settings are kept.".into()));
                ui.horizontal(|ui| {
                    if ui.button("Open the download page").clicked() {
                        crate::resources::open_url(crate::update::DOWNLOAD_PAGE);
                    }
                    if ui.button("Not now").on_hover_text("Says nothing more until the version after this one").clicked() {
                        self.update.dismiss(&r.version);
                    }
                });
            }
            match &job {
                Job::Busy => {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Getting and checking the new data…");
                    });
                }
                Job::Ready(game) => {
                    ui.separator();
                    ui.label(big(if game.is_empty() { "Going back to the data before".into() } else { format!("Data for {game} is ready") }, 15.0, OK));
                    ui.add(Label::new(small("It's used from the next start. Deck keys use it once OpenDeck is restarted too.".into())).wrap());
                    if ui.button("Restart Star-Panel now").on_hover_text("In the game: your session is saved and a new one starts").clicked() {
                        if crate::update::restart() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.toast = Some(("Couldn't restart: close Star-Panel and open it again".into(), std::time::Instant::now()));
                        }
                    }
                }
                Job::None | Job::Failed(_) => {
                    if let Some(d) = &data {
                        ui.separator();
                        ui.label(big(format!("New game data: {}", d.game), 15.0, TEXT));
                        ui.add(Label::new(small(format!("Blueprints, missions, names, resources and the map. {:.1} MB; Star-Panel itself stays as it is.", d.size as f64 / 1e6))).wrap());
                        ui.horizontal(|ui| {
                            if ui.button("Update").clicked() {
                                self.update.get_data();
                            }
                            if ui.button("Not now").on_hover_text("Says nothing more until there's newer data").clicked() {
                                self.update.dismiss_data(d.pack);
                            }
                        });
                    }
                    if let Job::Failed(e) = &job {
                        ui.add(Label::new(RichText::new(format!("{e} Nothing was changed.")).size(12.0).color(BAD)).wrap());
                    }
                    if app.is_none() && data.is_none() {
                        ui.label(small("Nothing newer is out. Star-Panel looks when it starts.".into()));
                    }
                    if crate::datapack::can_go_back() {
                        ui.separator();
                        if ui.button("Go back to the previous data").clicked() {
                            self.update.go_back();
                        }
                    }
                }
            }
        });
        if !open {
            self.update.open = false;
        }
    }

    fn deck_dialog(&mut self, ctx: &egui::Context) {
        if !self.deck.open {
            return;
        }
        let mut open = true;
        let running = crate::deckbuild::opendeck_running();
        egui::Window::new("Deck").open(&mut open).collapsible(false).resizable(false).default_width(440.0).show(ctx, |ui| {
            // the plugin itself: nothing below does anything without it
            {
                use crate::plugin::Place;
                let place = crate::plugin::place();
                let line = |t: &str, c: Color32| RichText::new(t.to_string()).size(12.0).color(c);
                match &place {
                    Place::There(_) => {}
                    Place::NoOpenDeck => {
                        ui.add(Label::new(line("OpenDeck isn't set up on this PC. Install it, start it once, then come back here to add Star-Panel's keys.", DIM)).wrap());
                    }
                    Place::Missing(false) => {
                        ui.add(Label::new(line("Star-Panel's plugin isn't in OpenDeck yet, and it isn't beside this program. Unpack the whole download and start Star-Panel from there.", WARN)).wrap());
                    }
                    Place::Missing(true) => {
                        ui.add(Label::new(line("Star-Panel's plugin isn't in OpenDeck yet.", WARN)).wrap());
                        if ui.button("Install plugin").on_hover_text("Copies Star-Panel's keys into OpenDeck").clicked() {
                            self.deck.message = Some(match crate::plugin::install() {
                                Ok(m) => (m, true),
                                Err(e) => (format!("Couldn't install the plugin: {e}"), false),
                            });
                        }
                    }
                }
                if !matches!(place, Place::There(_)) {
                    ui.add_space(6.0);
                    ui.separator();
                }
            }
            ui.label(RichText::new("STYLE").size(10.5).color(DIM));
            let cur = crate::deckstyle::current();
            ui.horizontal_wrapped(|ui| {
                for (id, name) in crate::deckstyle::STYLES {
                    let on = cur == *id;
                    let b = egui::Button::new(RichText::new(*name).size(12.0).color(if on { BLUE_TXT } else { TEXT }))
                        .min_size(Vec2::new(96.0, 34.0))
                        .stroke(Stroke::new(1.0_f32, if on { BLUE_TXT } else { LINE2 }))
                        .selected(on);
                    if ui.add(b).clicked() {
                        crate::deckstyle::set(id);
                    }
                }
            });
            ui.label(RichText::new("Applies to every Star-Panel key at once. Keys given their own style keep it.").size(11.0).color(FAINT));
            ui.add_space(6.0);
            ui.separator();
            ui.label(RichText::new("DECK BUILDER").size(10.5).color(DIM));
            // one tick box per deck: build on the new deck only, or on all of them
            for (dev, n) in &self.deck.devices {
                let dials = crate::deckbuild::dial_count(dev);
                let (c, r) = crate::deckbuild::grid(*n);
                let what = format!("{} · {n} keys ({c} x {r}){} · {dev}", crate::deckbuild::model(*n, dials),
                    if dials > 0 { format!(", {dials} dials") } else { String::new() });
                let mut on = !self.deck.skip.contains(dev);
                if ui.checkbox(&mut on, RichText::new(what).size(11.5).color(DIM)).changed() {
                    if on {
                        self.deck.skip.remove(dev);
                    } else {
                        self.deck.skip.insert(dev.clone());
                    }
                }
            }
            if self.deck.devices.len() > 1 {
                ui.label(RichText::new("Pages get the same name on every deck, so Auto and the Profile keys switch them together.").size(11.0).color(FAINT));
            }
            ui.label(RichText::new("Makes new OpenDeck pages with Star-Panel keys already placed. Your existing pages are never changed: if a name is taken, the new page gets a number.").size(12.0).color(DIM));
            ui.add_space(6.0);
            for (_, name, on) in self.deck.pages.iter_mut() {
                ui.checkbox(on, *name);
            }
            ui.add_space(4.0);
            ui.checkbox(&mut self.deck.rules, "Also set the Auto profile rules to switch between these pages")
                .on_hover_text("Replaces your current rules; the old ones are saved as a .bak file");
            ui.add_space(6.0);
            if running {
                ui.label(RichText::new("Close OpenDeck first: it would overwrite new pages when it exits.").size(12.0).color(WARN));
            }
            ui.horizontal(|ui| {
                let any = self.deck.pages.iter().any(|(_, _, on)| *on) && self.deck.devices.iter().any(|(d, _)| !self.deck.skip.contains(d));
                if ui.add_enabled(!running && any, egui::Button::new("Build my deck")).clicked() {
                    let pages: Vec<&str> = self.deck.pages.iter().filter(|(_, _, on)| *on).map(|(id, _, _)| *id).collect();
                    self.deck.message = Some(match crate::deckbuild::build(&pages, self.deck.rules, &self.deck.devices.iter().map(|(d, _)| d.clone()).filter(|d| !self.deck.skip.contains(d)).collect::<Vec<_>>()) {
                        Ok(m) => (m, true),
                        Err(e) => (e, false),
                    });
                }
            });
            if self.deck.old_keys > 0 {
                ui.add_space(8.0);
                ui.label(RichText::new(format!("{} of your keys use Star-Panel's old keys (Power, Fuel, Vital…). Move them to the grouped keys:", self.deck.old_keys)).size(12.0).color(WARN));
                if ui.add_enabled(!running, egui::Button::new("Move my old keys")).on_hover_text("Your profiles are backed up first").clicked() {
                    self.deck.message = Some(match crate::deckbuild::migrate_old_keys() {
                        Ok(m) => (m, true),
                        Err(e) => (e, false),
                    });
                    self.deck.old_keys = crate::deckbuild::old_key_count();
                }
            }
            if self.deck.old_pages > 0 {
                ui.add_space(8.0);
                ui.label(RichText::new(format!("{} of your deck pages still have the old SCN names. Rename them to SP (Profile keys and Auto rules follow):", self.deck.old_pages)).size(12.0).color(WARN));
                if ui.add_enabled(!running, egui::Button::new("Rename my pages")).on_hover_text("Your profiles are backed up first").clicked() {
                    self.deck.message = Some(match crate::deckbuild::migrate_old_pages() {
                        Ok(m) => (m, true),
                        Err(e) => (e, false),
                    });
                    self.deck.old_pages = crate::deckbuild::old_page_count();
                }
            }
            if let Some((m, ok)) = &self.deck.message {
                ui.add(Label::new(RichText::new(m).size(12.0).color(if *ok { OK } else { BAD })).wrap());
            }
        });
        if !open {
            self.deck.open = false;
        }
    }

    /// The compact overlay: threat, shields/hull, fuel, quantum, contract. Drag to move.
    fn overlay_ui(&mut self, ctx: &egui::Context, live: &Value, data: &Data) {
        use crate::smart::Level;
        let fill = Color32::from_rgba_unmultiplied(BG.r(), BG.g(), BG.b(), (self.overlay_alpha * 255.0) as u8);
        egui::CentralPanel::default().frame(Frame::new().fill(fill).inner_margin(Margin::same(10))).show(ctx, |ui| {
            // drag anywhere on the background to move the window
            let bg = ui.interact(ui.max_rect(), egui::Id::new("overlay-drag"), Sense::drag());
            if bg.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.horizontal(|ui| {
                let ins = &self.insights;
                let (txt, col) = match ins.threat {
                    Level::Calm => ("CALM".to_string(), OK),
                    Level::Amber => (format!("ALERT · {}", ins.threat_reason), WARN),
                    Level::Red => (format!("DANGER · {}", ins.threat_reason), BAD),
                };
                ui.label(RichText::new(txt).size(14.0).strong().color(col));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("⤢").on_hover_text("Back to the full window").clicked() {
                        self.overlay_toggle = true;
                    }
                });
            });
            if data.actor.is_none() && data.vehicle.is_none() {
                ui.label(RichText::new(if b(live, "/connected") { "Waiting for the game…" } else { "No telemetry" }).size(12.0).color(DIM));
            }
            if let Some(v) = data.vehicle {
                let row = |ui: &mut Ui, k: &str, x: f64, col: Color32, extra: String| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(k).size(11.5).color(DIM));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{:.0}%{}", x * 100.0, extra)).size(12.5).strong().color(col));
                        });
                    });
                    bar(ui, x, col);
                };
                if has(v, "/shields") {
                    let x = as_frac(f(v, "/shields/level"));
                    row(ui, "Shields", x, if x < 0.25 { BAD } else { BLUE }, String::new());
                }
                if let Some(h) = v.pointer("/health").and_then(Value::as_f64) {
                    let x = as_frac(h);
                    row(ui, "Hull", x, level_hull(x), String::new());
                }
                if let Some(h2) = v.pointer("/flight/instruments/hydrogen_fuel").and_then(Value::as_f64).map(|x| x.clamp(0.0, 1.0)) {
                    let eta = self.insights.hydrogen.as_ref().map(|e| format!(" · {} left", e.text)).unwrap_or_default();
                    row(ui, "H2", h2, if h2 < 0.2 { BAD } else { BLUE }, eta);
                }
                if i(v, "/quantum_travel/state") == 4 {
                    let t = f(v, "/quantum_travel/eta_seconds");
                    ui.label(RichText::new(format!("Quantum · {}", crate::session::dur(t))).size(12.5).strong().color(VIOLET));
                } else if self.insights.quantum {
                    ui.label(RichText::new("Quantum jump").size(12.5).strong().color(VIOLET));
                }
            }
            if let Some(a) = data.actor {
                if data.vehicle.is_none() {
                    let o2 = frac(a, "/vitals/oxygen");
                    let eta = self.insights.oxygen.as_ref().map(|e| format!(" · {} left", e.text)).unwrap_or_default();
                    ui.label(RichText::new(format!("O2 {:.0}%{eta}", o2 * 100.0)).size(12.5).strong().color(level(o2)));
                }
                let c = "/state/tracked_contract/details";
                if let Some(end) = a.pointer(&format!("{c}/ends_at_unix_ms")).and_then(Value::as_i64) {
                    let left = end / 1000 - crate::now_secs() as i64;
                    let col = if left < 120 { BAD } else if left < 600 { WARN } else { DIM };
                    ui.label(RichText::new(format!("Contract · {}", if left > 0 { crate::session::dur(left as f64) } else { "time up".into() })).size(12.0).color(col));
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Opacity").size(10.5).color(FAINT));
                ui.add(egui::Slider::new(&mut self.overlay_alpha, 0.2..=1.0).show_value(false));
            });
        });
    }
}

/// Hydrogen and quantum fuel side by side in one slim strip (with hydrogen time left).
fn fuel_strip(ui: &mut Ui, v: &Value, ins: &crate::smart::Insights) {
    crate::steel::plate(ui, Margin::symmetric(10, 6), |ui| {
        // two equal columns that never exceed the plate (a wider strip widened the column)
        ui.columns(2, |cols| {
            for (ui, (k, key, col)) in cols.iter_mut().zip([("H2", "hydrogen_fuel", BLUE), ("QT", "quantum_fuel", VIOLET)]) {
                let known = v.pointer(&format!("/flight/instruments/{key}")).and_then(Value::as_f64);
                let x = known.unwrap_or(0.0).clamp(0.0, 1.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(label(k));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(if known.is_some() { format!("{:.0}%", x * 100.0) } else { "—".into() }).size(12.5).strong());
                        if key == "hydrogen_fuel" {
                            if let Some(e) = &ins.hydrogen {
                                ui.label(RichText::new(format!("{} left", e.text)).size(11.0).strong().color(eta_color(e.level)));
                            }
                        }
                    });
                });
                // (not known with the engines off: empty, no warning)
                if known.is_some() { bar_flashing(ui, x, if x < 0.2 { BAD } else { col }) } else { bar(ui, 0.0, col) } // flashes at 15 %
            }
        });
    });
}


/// Location, jurisdiction, armistice and crime stat (5.0). Hidden when the game doesn't send them.
fn location_card(ui: &mut Ui, a: &Value) {
    let loc = "/state/location";
    let places: Vec<&str> = arr(a, &format!("{loc}/hierarchy"))
        .iter()
        .map(|p| s(p, "/display_name"))
        .filter(|n| !n.is_empty())
        .collect();
    let jurisdiction = s(a, &format!("{loc}/jurisdiction/display_name"));
    let armistice = b(a, &format!("{loc}/armistice_zone"));
    let has_crime = has(a, "/state/crime_stat") || has(a, "/state/location");
    if places.is_empty() && jurisdiction.is_empty() && !has_crime {
        return;
    }
    let crime = i(a, "/state/crime_stat");
    card(ui, |ui| {
        header(ui, "Location", |ui| {
            if armistice {
                pill(ui, "Armistice", OK, OK_LINE);
            }
        });
        if let Some((here, above)) = places.split_last() {
            ui.add(Label::new(big(*here, 16.0, TEXT)).wrap());
            if !above.is_empty() {
                ui.add(Label::new(RichText::new(above.join(" › ")).size(12.0).color(DIM)).wrap());
            }
        } else {
            ui.label(RichText::new("Unknown").size(13.0).color(FAINT));
        }
        ui.add_space(4.0);
        let crime_col = match crime {
            0 => OK,
            1..=2 => WARN,
            _ => BAD,
        };
        let items = [
            ("Jurisdiction", RichText::new(if jurisdiction.is_empty() { "—" } else { jurisdiction }).size(13.0).strong()),
            ("Crime stat", big(if crime == 0 { "None".to_string() } else { format!("CS {crime}") }, 15.0, crime_col)),
        ];
        grid(ui, 2, &items, |ui, (k, v)| kv(ui, k, v.clone()));
    });
}

/// The contract you're tracking (5.0), and what it pays from the game data. Some(mission) when
/// "In Blueprints" is clicked.
fn contract_card(ui: &mut Ui, a: &Value, veh: Option<&Value>, owns: &dyn Fn(&str) -> bool) -> Option<usize> {
    let c = "/state/tracked_contract/details";
    if !has(a, c) {
        return None;
    }
    card(ui, |ui| {
        let done = i(a, &format!("{c}/objectives_completed"));
        let total = i(a, &format!("{c}/objectives_total"));
        header(ui, "Contract", |ui| {
            if total > 0 {
                ui.label(RichText::new(format!("{done}/{total}")).size(12.0).strong().color(DIM));
            }
        });
        let title = s(a, &format!("{c}/title"));
        let shown = crate::contracts::shown_title(title);
        ui.add(Label::new(big(if shown.is_empty() { "Untitled contract" } else { shown.as_str() }, 15.0, TEXT)).wrap());
        let giver = s(a, &format!("{c}/giver_name"));
        if !giver.is_empty() {
            ui.label(RichText::new(giver).size(12.0).color(DIM));
        }
        let obj = s(a, &format!("{c}/current_objective/text"));
        if !obj.is_empty() {
            ui.add_space(2.0);
            Frame::new().fill(INSET).corner_radius(CornerRadius::same(7)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(Label::new(RichText::new(format!("› {obj}")).size(12.5).color(BLUE_TXT)).wrap());
            });
        }
        if total > 0 {
            bar(ui, done as f64 / total as f64, BLUE);
        }
        if let Some(end) = a.pointer(&format!("{c}/ends_at_unix_ms")).and_then(Value::as_i64) {
            let left = end / 1000 - crate::now_secs() as i64;
            let txt = if left <= 0 {
                "Time's up".to_string()
            } else if left >= 3600 {
                format!("{}h {:02}m left", left / 3600, left % 3600 / 60)
            } else {
                format!("{}m {:02}s left", left / 60, left % 60)
            };
            ui.label(RichText::new(txt).size(12.0).color(if left < 300 { WARN } else { DIM }));
            if let Some((col, head, detail)) = veh.and_then(|v| on_time(v, obj, left as f64)) {
                callout_box(ui, col, &head, &detail);
            }
        }
        contract_rewards(ui, title, giver, owns)
    })
}


/// A place name as compared: lower case, letters and digits, single spaces.
fn place_key(t: &str) -> String {
    t.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Will the contract be done in time? Only while the quantum destination is the place the current
/// objective names: the jump's ETA plus a landing allowance, against the time left.
fn on_time(v: &Value, objective: &str, left_secs: f64) -> Option<(Color32, String, String)> {
    let q = "/quantum_travel";
    if !matches!(i(v, &format!("{q}/state")), 2..=4) || left_secs <= 0.0 {
        return None;
    }
    let dest = place_key(s(v, &format!("{q}/destination/display_name")));
    if dest.len() < 4 || !format!(" {} ", place_key(objective)).contains(&format!(" {dest} ")) {
        return None;
    }
    let eta = v.pointer(&format!("{q}/eta_seconds")).and_then(Value::as_f64)?;
    // time to land: the middle one of your last landings after a jump (3 minutes until there are 3)
    let (landing, from) = crate::landing::allowance();
    let spare = left_secs - eta - landing;
    let mins = |x: f64| if x.abs() < 60.0 { "under a minute".to_string() } else { format!("about {:.0} min", (x.abs() / 60.0).round()) };
    let land = if landing < 90.0 { format!("~{:.0} s", landing) } else { format!("~{:.0} min", (landing / 60.0).round()) };
    let detail = if from > 0 {
        format!("quantum ETA {} + {land} to land (your usual, from {from} landings)", crate::session::dur(eta))
    } else {
        format!("quantum ETA {} + {land} to land", crate::session::dur(eta))
    };
    Some(if spare >= landing {
        (OK, format!("On time: {} to spare", mins(spare)), detail)
    } else if spare >= 0.0 {
        (WARN, format!("Tight: {} to spare", mins(spare)), detail)
    } else {
        (BAD, format!("Won't make it: {} short", mins(spare).replace("about ", "~")), detail)
    })
}

/// The tracked contract's rewards: pay, reputation and blueprints from the game data (the
/// telemetry sends none), with the pool's blueprints you have ticked.
fn contract_rewards(ui: &mut Ui, title: &str, giver: &str, owns: &dyn Fn(&str) -> bool) -> Option<usize> {
    let mut open = None;
    ui.add_space(2.0);
    ui.separator();
    ui.label(label("Rewards"));
    let row = |ui: &mut Ui, k: &str, v: RichText, tip: Option<&str>| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(k).size(12.0).color(DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui.add(Label::new(v).truncate());
                if let Some(t) = tip {
                    r.on_hover_text(t);
                }
            });
        });
    };
    let Some(r) = crate::contracts::rewards(title, giver) else {
        ui.label(RichText::new("Unknown").size(13.0).color(TEXT));
        ui.add(Label::new(RichText::new("Not in Star-Panel's mission data (event contract), so pay and blueprints aren't known.").size(11.0).color(FAINT)).wrap());
        return None;
    };
    let pay = match r.pay {
        Some((lo, hi)) if lo == hi => RichText::new(format!("{} aUEC", thousands(lo))).color(OK),
        Some((lo, hi)) => RichText::new(format!("{} – {} aUEC", thousands(lo), thousands(hi))).color(OK),
        None if r.route => RichText::new("by the route").color(DIM),
        None => RichText::new("not listed").color(DIM),
    };
    let tip = (r.route && r.pay.is_none()).then_some("Hauling pays by the route the game picks when it offers the contract");
    row(ui, "Pay", pay.size(12.5).monospace(), tip);
    for (fac, lo, hi) in &r.reputation {
        let short = fac.split_whitespace().next().unwrap_or(fac);
        let n = if lo == hi { format!("+{lo}") } else { format!("+{lo} – {hi}") };
        row(ui, "Reputation", RichText::new(format!("{n} {short}")).size(12.5).monospace().color(TEXT), Some(fac.as_str()));
    }
    if r.pools.is_empty() {
        row(ui, "Blueprint", RichText::new("none").size(12.5).monospace().color(DIM), None);
        return None;
    }
    for (pool, chance) in &r.pools {
        row(ui, "Blueprint", RichText::new(crate::contracts::pool_text(pool, *chance)).size(12.5).monospace().color(TEXT), None);
    }
    // the pool's blueprints: the ones you still need first
    let mut list = crate::contracts::pool_blueprints(&r.pools);
    let have = list.iter().filter(|b| owns(&b.id)).count();
    list.sort_by_key(|b| owns(&b.id));
    ui.add_space(2.0);
    ui.label(label(&format!("You have {have} of the {}", list.len())));
    const SHOWN: usize = 6;
    for b in list.iter().take(SHOWN) {
        let own = owns(&b.id);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
            let p = ui.painter();
            p.rect_stroke(rect.shrink(0.5), CornerRadius::same(2), Stroke::new(1.0_f32, if own { OK } else { LINE2 }), egui::StrokeKind::Inside);
            if own {
                p.line(vec![rect.left_center() + Vec2::new(3.0, 0.0), rect.center_bottom() + Vec2::new(-1.0, -3.0), rect.right_top() + Vec2::new(-3.0, 3.0)], Stroke::new(2.0_f32, OK));
            }
            ui.add(Label::new(RichText::new(crate::blueprints::shown_name(&b.name)).size(12.0).color(if own { DIM } else { TEXT })).truncate());
        });
    }
    if list.len() > SHOWN {
        ui.label(RichText::new(format!("+ {} more", list.len() - SHOWN)).size(11.0).color(FAINT));
    }
    if let Some(&k) = r.missions.iter().find(|&&k| !crate::blueprints::missions()[k].pools.is_empty()) {
        ui.add_space(2.0);
        if ui.button("In Blueprints  ›").on_hover_text("This mission's card in Blueprints").clicked() {
            open = Some(k);
        }
    }
    open
}

/// On/off light in the style of the flight assist switches (display only).
fn toggle(ui: &mut Ui, text: &str, on: bool) {
    Frame::new()
        .fill(if on { BLUE_BG } else { INSET })
        .stroke(Stroke::new(1.0_f32, if on { BLUE_LINE } else { LINE }))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // light on the right first, so a long label shortens with "…" instead of overflowing
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, if on { BLUE } else { LINE2 });
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(text.to_uppercase()).size(12.0).strong().color(if on { BLUE_TXT } else { DIM })).truncate())
                            .on_hover_text(text);
                    });
                });
            });
        });
}

/// A real reading, or None for the game's "no value" sentinel (largest float) or junk.
fn reading(x: f64) -> Option<f64> {
    (x.is_finite() && x.abs() < 1.0e9).then_some(x)
}

fn distance(m: f64) -> String {
    if m.abs() >= 10_000.0 {
        format!("{:.1} km", m / 1000.0)
    } else {
        format!("{:.0} m", m + 0.0)
    }
}

/// 0..1 for values the game may send as a fraction or as a percentage.
fn as_frac(x: f64) -> f64 {
    if x <= 1.0 {
        x.max(0.0)
    } else {
        (x / 100.0).min(1.0)
    }
}

fn weapons(ui: &mut Ui, w: &Value) {
    header(ui, "Weapons", |_| {});
    let ws = arr(w, "/weapons");
    if ws.is_empty() {
        ui.label(RichText::new("None reported").size(12.5).color(FAINT));
    }
    // identical weapons in the same state are shown once with a count
    let mut groups: Vec<(&str, &str, Color32, usize)> = Vec::new();
    for x in ws {
        let (st, col) = if b(x, "/ready_to_fire") {
            ("READY", OK)
        } else if b(x, "/is_powered") {
            ("POWERED", BLUE_TXT)
        } else {
            ("OFF", FAINT)
        };
        let nm = if s(x, "/name").is_empty() { "Weapon" } else { s(x, "/name") };
        match groups.iter_mut().find(|g| g.0 == nm && g.1 == st) {
            Some(g) => g.3 += 1,
            None => groups.push((nm, st, col, 1)),
        }
    }
    for (nm, st, col, count) in groups {
        Frame::new().fill(INSET).corner_radius(CornerRadius::same(7)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if count > 1 {
                    ui.label(RichText::new(format!("{count}×")).size(13.0).strong().color(DIM));
                }
                ui.add(Label::new(RichText::new(nm).size(13.0).strong()).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(st).size(11.0).strong().color(col));
                });
            });
        });
    }
    countermeasures_and_modes(ui, w);
}

fn countermeasures_and_modes(ui: &mut Ui, w: &Value) {
    let cms = arr(w, "/countermeasures");
    if !cms.is_empty() {
        let items: Vec<(&str, i64)> = cms.iter().map(|c| (name(CM, i(c, "/type")), i(c, "/amount"))).collect();
        grid(ui, 2, &items, |ui, (k, n)| {
            Frame::new().fill(INSET).corner_radius(CornerRadius::same(7)).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(label(k));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(big(n.to_string(), 16.0, TEXT));
                    });
                });
            });
        });
    }
    let modes = [("Staggered fire", b(w, "/settings/staggered_fire")), ("Gimbals locked", b(w, "/settings/gimbals_locked"))];
    grid(ui, 2, &modes, |ui, (lbl, on)| toggle(ui, lbl, *on));
}

/// Quantum travel (5.0): shown while the drive is doing something.
/// Server and performance (the game's debug block, 5.0): your FPS and GPU, the network, and
/// the server, with a one-minute ping graph. Hidden when the game doesn't send it.
fn perf_card(ui: &mut Ui, live: &Value, ins: &crate::smart::Insights, sess: &crate::session::Session) {
    let Some(d) = crate::smart::perf_block(live) else { return };
    let g = |p: &str| d.pointer(p).and_then(Value::as_f64).unwrap_or(0.0);
    card(ui, |ui| {
        header(ui, "Server and performance", |ui| {
            let shard = d.pointer("/shard_name").and_then(Value::as_str).unwrap_or("");
            if !shard.is_empty() {
                ui.label(RichText::new(shard).size(11.0).color(DIM));
            }
        });
        let (ping, loss, sfps) = (g("/network/ping_ms"), g("/network/packet_loss_percent"), g("/server/fps"));
        // colours follow the reading; a bad spell lasting 10 s (ping over 250 ms or loss over 2 %,
        // server under 10 fps) holds them red with a line below (these used to be voice callouts)
        let pc = if ins.connection_poor || ping >= 150.0 { BAD } else if ping >= 80.0 { WARN } else { OK };
        let sc = if ins.server_degraded || sfps < 10.0 { BAD } else if sfps < 20.0 { WARN } else { OK };
        // the server's slowest frame: a stutter you feel even when the average fps is fine
        let worst = g("/server/max_frame_time_ms");
        let wc = if worst >= 250.0 { BAD } else if worst >= 100.0 { WARN } else { TEXT };
        // which side holds your frame back: the slower of the CPU's threads, or the GPU
        let (cpu, gpu) = (g("/main_thread_ms").max(g("/render_thread_ms")), g("/gpu_ms"));
        let bound = if cpu <= 0.0 || gpu <= 0.0 { "CPU / GPU" } else if gpu >= cpu { "CPU / GPU · GPU-bound" } else { "CPU / GPU · CPU-bound" };
        let mbit = |p: &str| g(p) / 1_000_000.0;
        let items = [
            ("Ping", RichText::new(format!("{ping:.0} ms")).size(15.0).strong().color(pc)),
            ("Loss", RichText::new(format!("{loss:.1}%")).size(15.0).strong().color(if loss > 0.0 || ins.connection_poor { BAD } else { TEXT })),
            ("Server", RichText::new(format!("{sfps:.0} fps · {:.0} hitches", g("/server/hitch_count"))).size(13.0).strong().color(sc)),
            ("Server worst frame", RichText::new(format!("{worst:.0} ms")).size(13.0).strong().color(wc)),
            ("Your FPS", RichText::new(format!("{:.0} · {:.1} ms", g("/fps"), g("/frame_time_ms"))).size(13.0).strong()),
            (bound, RichText::new(format!("{cpu:.1} · {gpu:.1} ms")).size(13.0).strong()),
            ("Network Mbit/s", RichText::new(format!("in {:.2} · out {:.2}", mbit("/network/bits_per_second_in"), mbit("/network/bits_per_second_out"))).size(13.0).strong()),
            ("VRAM", RichText::new(format!("{:.1} / {:.0} GB", g("/vram/used_mb") / 1024.0, g("/vram/budget_mb") / 1024.0)).size(13.0).strong()),
        ];
        grid(ui, 2, &items, |ui, (k, v)| kv(ui, k, v.clone()));
        // one-minute ping graph
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::hover());
        let p = ui.painter_at(r);
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0_f32, LINE));
        let h = &ins.perf.ping;
        if h.len() > 1 {
            let pts: Vec<Pos2> = h
                .iter()
                .enumerate()
                .map(|(k, v)| pos2(r.right() - (h.len() - 1 - k) as f32 * r.width() / 59.0, r.bottom() - (v / 250.0).clamp(0.0, 1.0) * r.height()))
                .collect();
            p.add(Shape::line(pts, Stroke::new(1.5_f32, pc)));
        }
        if let Some(avg) = sess.server_fps() {
            ui.label(RichText::new(format!("Session average: {avg:.0} server fps")).size(11.0).color(DIM));
        }
        if ins.server_degraded {
            ui.label(RichText::new("Server struggling: expect desync and rubber-banding").size(11.5).color(BAD));
        }
        if ins.connection_poor {
            ui.label(RichText::new("Connection unstable: high ping or packet loss").size(11.5).color(BAD));
        }
    });
}

/// Quantum status: the jump in progress on top (5.0: state, destination, progress, ETA, spool;
/// LIVE: a jump timer worked out from speed), and the session's trip log below.
fn quantum_panel(ui: &mut Ui, v: Option<&Value>, sess: &crate::session::Session, ins: &crate::smart::Insights) {
    use crate::session::{dist, dur};
    let q = "/quantum_travel";
    let live_qt = v.filter(|v| has(v, q) && i(v, &format!("{q}/state")) > 1);
    let has_trip = sess.distance_m >= 1.0 || !sess.flights.is_empty() || !sess.jumps.is_empty();
    let master = v.filter(|v| has(v, "/master_mode"));
    if live_qt.is_none() && !ins.quantum && !has_trip && master.is_none() {
        return;
    }
    let (word, col) = match live_qt.map(|v| i(v, &format!("{q}/state"))) {
        Some(2) => ("Ready", OK),
        Some(3) => ("Aligning", WARN),
        Some(4) => ("Traveling", VIOLET),
        Some(5) => ("Cooldown", BLUE_TXT),
        _ if ins.quantum => ("Jumping", VIOLET),
        _ => ("", DIM),
    };
    card(ui, |ui| {
        header(ui, "Quantum", |ui| {
            // master mode pills (5.0); the drive state is on the destination line below
            if let Some(m) = master {
                let mode = i(m, "/master_mode/mode");
                let spooled = b(m, "/master_mode/spooled");
                for (value, label, lit) in [(3, "STEALTH", VIOLET), (2, "SCM", BLUE_TXT), (1, "NAV", OK)] {
                    let current = mode == value;
                    // current mode lit in its colour; amber while it's still spooling
                    let (fg, line) = match (current, spooled) {
                        (true, true) => (lit, lit),
                        (true, false) => (WARN, WARN),
                        _ => (FAINT, LINE),
                    };
                    Frame::new()
                        .stroke(Stroke::new(if current { 1.5_f32 } else { 1.0_f32 }, line))
                        .corner_radius(CornerRadius::same(255))
                        .inner_margin(Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(label).size(10.5).strong().color(fg));
                        })
                        .response
                        .on_hover_text(if current && !spooled { "Master mode spooling" } else { "Master mode" });
                }
            }
        });
        if let Some(v) = live_qt {
            let dest = s(v, &format!("{q}/destination/display_name"));
            ui.horizontal(|ui| {
                if !dest.is_empty() {
                    ui.label(big(dest, 15.0, TEXT));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(word.to_uppercase()).size(12.0).strong().color(col));
                });
            });
            let state = i(v, &format!("{q}/state"));
            let remaining = v.pointer(&format!("{q}/remaining_distance_m")).and_then(Value::as_f64);
            if state == 4 {
                // progress: what's behind you of the whole way
                if let (Some(rem), Some((_, gone))) = (remaining, sess.jump_now()) {
                    bar(ui, (gone / (gone + rem).max(1.0)).clamp(0.0, 1.0), VIOLET);
                }
            } else {
                for (k, key) in [("Spool", "spool_ratio"), ("Calibration", "calibration_ratio")] {
                    let x = f(v, &format!("{q}/{key}")).clamp(0.0, 1.0);
                    ui.horizontal(|ui| {
                        ui.label(label(k));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("{:.0}%", x * 100.0)).strong());
                        });
                    });
                    bar(ui, x, VIOLET);
                }
            }
            let mut items = Vec::new();
            if has(v, &format!("{q}/eta_seconds")) {
                items.push(("ETA", dur(f(v, &format!("{q}/eta_seconds")))));
            }
            if let Some(d) = remaining {
                items.push(("Remaining", dist(d)));
            }
            if let Some((_, gone)) = sess.jump_now().filter(|(_, m)| state == 4 && *m > 0.0) {
                items.push(("Covered", dist(gone)));
            }
            if !items.is_empty() {
                grid(ui, 2, &items, |ui, (k, val)| kv(ui, k, big(val.clone(), 15.0, TEXT)));
            }
            // before the jump: does the tank cover it?
            if matches!(state, 2 | 3) {
                let qt_now = v.pointer("/flight/instruments/quantum_fuel").and_then(Value::as_f64);
                if let (Some(d), Some(rate), Some(have)) = (remaining.filter(|d| *d > 1.0e6), crate::fuel::rate(s(v, "/class_name")), qt_now) {
                    let have = have.clamp(0.0, 1.0);
                    let (need, reach) = crate::fuel::jump_check(&rate, d, have);
                    if need > have {
                        callout_box(ui, BAD, "Not enough quantum fuel for this jump", &format!("needs ~{:.0}% QT · you have {:.0}% · reaches ~{}", need * 100.0, have * 100.0, if reach >= 1.0e9 { format!("{:.0} Gm", reach / 1.0e9) } else { dist(reach) }));
                    } else {
                        ui.label(RichText::new(format!("This jump: ~{:.0}% QT of your {:.0}%", need * 100.0, have * 100.0)).size(11.5).color(DIM));
                    }
                }
            }
        } else if ins.quantum {
            let t = sess.jump_now().map(|(s, _)| s).unwrap_or(0.0);
            ui.label(big(format!("Jumping · {}", dur(t)), 15.0, VIOLET));
        }
        // fuel: how far the quantum tank gets you, and minutes of hydrogen at the current rate
        if let Some(v) = v.filter(|v| has(v, "/flight/instruments")) {
            fuel_range(ui, v, sess, ins);
        }
        if has_trip {
            if live_qt.is_some() || ins.quantum {
                ui.add_space(4.0);
                let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().line_segment([sep.left_center(), sep.right_center()], Stroke::new(1.0_f32, Color32::from_white_alpha(28)));
                ui.add_space(2.0);
            }
            let h2: f64 = sess.flights.iter().map(|f| f.h2_used).sum();
            let (jt, jm, jq) = sess.jump_totals();
            let n = sess.jumps.len();
            let items = [
                ("Distance", dist(sess.distance_m)),
                ("Flights", format!("{} · H2 {:.0}%", sess.flights.len(), h2 * 100.0 + 0.0)),
                ("Jumps", if n == 0 { "0".into() } else { format!("{n} · {} · {}", dur(jt), dist(jm)) }),
                ("QT used", if n == 0 { "—".into() } else { format!("{:.0}% of a tank", jq * 100.0 + 0.0) }),
                ("Avg jump", if n == 0 { "—".into() } else { format!("{} · {}", dur(jt / n as f64), dist(jm / n as f64)) }),
            ];
            grid(ui, 2, &items, |ui, (k, v)| kv(ui, k, RichText::new(v.clone()).size(13.0).strong()));
            if let Some(j) = sess.jumps.last() {
                ui.label(RichText::new(format!("Last jump{}: {} · {}{}", if j.to.is_empty() { String::new() } else { format!(" to {}", j.to) }, dur(j.secs), if j.estimated { "~" } else { "" }.to_string() + &dist(j.distance_m), if j.qt_used > 0.0 { format!(" · QT {:.0}%", j.qt_used * 100.0) } else { String::new() })).size(11.5).color(DIM));
            }
            if let Some(fl) = sess.flights.last() {
                ui.label(RichText::new(format!("Last flight: {} · {} · H2 {:.0}%", dur(fl.secs), dist(fl.distance_m), fl.h2_used * 100.0 + 0.0)).size(11.5).color(DIM));
            }
        }
    });
}

/// A coloured box with a bold first line and a detail line (fuel short, time running out).
fn callout_box(ui: &mut Ui, col: Color32, head: &str, detail: &str) {
    let (fill, line) = if col == BAD {
        (Color32::from_rgb(0x3c, 0x14, 0x1c), Color32::from_rgb(0x6e, 0x28, 0x32))
    } else if col == WARN {
        (Color32::from_rgb(0x30, 0x24, 0x0e), WARN_LINE)
    } else {
        (Color32::from_rgb(0x0e, 0x30, 0x24), OK_LINE)
    };
    Frame::new().fill(fill).stroke(Stroke::new(1.0_f32, line)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(9, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(Label::new(RichText::new(head).size(12.5).strong().color(col)).wrap());
        if !detail.is_empty() {
            ui.add(Label::new(RichText::new(detail).size(11.5).color(TEXT)).wrap());
        }
    });
}

/// The Quantum card's fuel rows: QT left and how far it gets you (from your jumps in this ship, or
/// its stock drive), H2 left and minutes of flying at the current rate.
fn fuel_range(ui: &mut Ui, v: &Value, sess: &crate::session::Session, ins: &crate::smart::Insights) {
    use crate::session::dist;
    let qt = v.pointer("/flight/instruments/quantum_fuel").and_then(Value::as_f64).map(|x| x.clamp(0.0, 1.0));
    let h2 = v.pointer("/flight/instruments/hydrogen_fuel").and_then(Value::as_f64).map(|x| x.clamp(0.0, 1.0));
    if qt.is_none() && h2.is_none() {
        // parked with the engines off: the game says nothing of the tanks, but a full one is known
        if let Some(r) = crate::fuel::rate(s(v, "/class_name")) {
            ui.add(Label::new(RichText::new(format!("A full QT tank gets you ~{:.0} Gm. What's in it shows once the engines are on.", 1.0 / r.per_gm)).size(11.5).color(DIM)).wrap());
        }
        return;
    }
    if b(v, "/flight/instruments/fuel_held") {
        ui.label(RichText::new("Engines off: as it was when they last ran").size(10.5).color(FAINT));
    }
    let rate = crate::fuel::rate(s(v, "/class_name"));
    ui.add_space(2.0);
    ui.label(label("Fuel"));
    let row = |ui: &mut Ui, k: &str, x: f64, col: Color32, right: String| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(k).size(12.0).strong().color(col));
            ui.label(RichText::new(format!("{:.0}%", x * 100.0)).size(12.0).monospace());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(right).size(12.0).color(TEXT));
            });
        });
        bar(ui, x, if x < 0.2 { BAD } else { col });
    };
    if let Some(x) = qt {
        let right = match &rate {
            Some(r) => {
                let reach = x / r.per_gm * 1.0e9;
                let jumps = r.avg_jump_m.filter(|a| *a > 0.0).map(|a| format!(" · ~{} jump{}", (reach / a).floor() as i64, if (reach / a).floor() as i64 == 1 { "" } else { "s" })).unwrap_or_default();
                // an estimate: whole Gm once it's that far
                let far = if reach >= 1.0e9 { format!("{:.0} Gm", reach / 1.0e9) } else { dist(reach) };
                format!("~{far}{jumps}")
            }
            None => String::new(),
        };
        row(ui, "QT", x, VIOLET, right);
    }
    if let Some(x) = h2 {
        // the live trend while flying, else the session's last ten minutes
        let mins = ins.hydrogen.as_ref().map(|e| e.secs / 60.0).or_else(|| sess.h2_minutes_left());
        let right = mins.map(|m| if m < 1.5 { format!("~{:.0} s at this rate", m * 60.0) } else { format!("~{:.0} min at this rate", m) }).unwrap_or_default();
        row(ui, "H2", x, BLUE, right);
    }
    let src = match rate.as_ref().map(|r| &r.source) {
        Some(crate::fuel::Source::Recorded(n)) => format!("QT range from your last {n} jumps in this ship: {:.2}% per Gm.", rate.as_ref().unwrap().per_gm * 100.0),
        Some(crate::fuel::Source::Stock(d)) => format!("QT range from the stock {d} drive: {:.2}% per Gm, until you've made 2 jumps in this ship.", rate.as_ref().unwrap().per_gm * 100.0),
        None => "No QT range yet: unknown ship, and no jumps recorded in it.".into(),
    };
    ui.add(Label::new(RichText::new(src).size(10.5).color(FAINT)).wrap());
}

/// Shields and hull (5.0). Face order isn't documented, so faces are numbered.
fn shields_hull(ui: &mut Ui, v: &Value, ins: &crate::smart::Insights) {
    let faces: Vec<f64> = arr(v, "/shields/faces").iter().filter_map(Value::as_f64).collect();
    let has_shield = has(v, "/shields");
    let hull = v.pointer("/health").and_then(Value::as_f64);
    if !has_shield && hull.is_none() {
        return;
    }
    card(ui, |ui| {
        header(ui, "Shields and hull", |_| {});
        ui.horizontal_top(|ui| {
            // ring of shield faces as seen from above, nose up: each face sits where its face-map
            // name says (F top, Rt right, R bottom, L left); top / bottom faces are the inner arcs
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(128.0), Sense::hover());
            let p = ui.painter_at(rect);
            let c = rect.center();
            let n = faces.len().max(1);
            let names = crate::shields::map(n);
            let arcs = shield_arcs(&names);
            for k in 0..n {
                let val = faces.get(k).copied().map(as_frac);
                let col = match val {
                    Some(x) if x >= 0.5 => BLUE,
                    Some(x) if x >= 0.2 => WARN,
                    Some(x) if x > 0.0 => BAD,
                    _ => LINE2,
                };
                let (a0, a1, r, w) = arcs[k];
                let pts: Vec<Pos2> = (0..=24)
                    .map(|t| {
                        let a = a0 + (a1 - a0) * t as f32 / 24.0;
                        c + Vec2::new(a.cos(), a.sin()) * r
                    })
                    .collect();
                p.add(Shape::line(pts, Stroke::new(w, col)));
                // face label from the face map: outside the outer arcs, at the end of inner ones
                if faces.len() > 1 {
                    let (am, lr) = if r > 40.0 { ((a0 + a1) / 2.0, r + 13.0) } else { (a0 - 0.32, r) };
                    let at = c + Vec2::new(am.cos(), am.sin()) * lr;
                    p.text(at, Align2::CENTER_CENTER, crate::shields::short(&names[k]), FontId::proportional(10.0), DIM);
                }
            }
            let level = f(v, "/shields/level");
            p.text(c, Align2::CENTER_CENTER, if has_shield { format!("{:.0}%", as_frac(level) * 100.0) } else { "—".into() }, FontId::proportional(18.0), TEXT);

            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if has_shield {
                    kv(ui, "Shield level", big(format!("{:.0}%", as_frac(level) * 100.0), 17.0, TEXT));
                    bar(ui, as_frac(level), BLUE);
                }
                if let Some(h) = hull {
                    let x = as_frac(h);
                    kv(ui, "Hull", big(format!("{:.0}%", x * 100.0), 17.0, if x < 0.25 { BAD } else if x < 0.5 { WARN } else { TEXT }));
                    bar(ui, x, level_hull(x));
                }
                if !faces.is_empty() {
                    let names = crate::shields::map(faces.len());
                    let txt: Vec<String> = faces.iter().zip(names.iter()).map(|(x, n)| format!("{} {:.0}%", crate::shields::short(n), as_frac(*x) * 100.0)).collect();
                    ui.label(RichText::new(format!("Faces  {}", txt.join(" · "))).size(11.5).color(DIM));
                }
            });
        });
        // while shields or hull are falling: time until they're gone
        if let Some((e, r)) = &ins.shields_eta {
            let mut detail = format!("losing {:.0}% a second", r * 100.0);
            // the weakest face, by name only once you've set the face map
            if faces.len() > 1 && crate::shields::confirmed(faces.len()) {
                let names = crate::shields::map(faces.len());
                if let Some((k, x)) = faces.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)) {
                    detail += &format!(" · weakest: {} {:.0}%", crate::shields::label(&names[k]).to_lowercase(), as_frac(*x) * 100.0);
                }
            }
            callout_box(ui, if e.secs <= 20.0 { BAD } else { WARN }, &format!("Shields down in {}", e.text), &detail);
        }
        match &ins.hull_eta {
            Some((e, r)) => callout_box(ui, if e.secs <= 20.0 { BAD } else { WARN }, &format!("Hull: {} left", e.text), &format!("losing {:.1}% a second", r * 100.0)),
            None if ins.shields_eta.is_some() && hull.is_some() => {
                ui.label(RichText::new("Hull: holding").size(11.5).color(DIM));
            }
            None => {}
        }
        // checking the face map: which face dropped last, and a way to rename faces
        if faces.len() > 1 {
            let names = crate::shields::map(faces.len());
            if let Some((idx, at)) = ins.last_hit_face.filter(|(_, at)| at.elapsed().as_secs() < 30) {
                ui.label(
                    RichText::new(format!("Last hit: face {} ({}) · {}s ago", idx + 1, crate::shields::label(&names.get(idx).cloned().unwrap_or_default()), at.elapsed().as_secs()))
                        .size(11.0)
                        .color(WARN),
                );
            }
            egui::CollapsingHeader::new(RichText::new("Face map").size(11.0).color(DIM)).id_salt("face-map").show(ui, |ui| {
                ui.label(RichText::new("The game doesn't say which face is which. Take a hit from a known side and set the face that drops.").size(10.5).color(FAINT));
                ui.horizontal_wrapped(|ui| {
                    for (k, n) in names.iter().enumerate() {
                        egui::ComboBox::from_id_salt(("face", k)).selected_text(format!("{}: {}", k + 1, crate::shields::label(n))).width(96.0).show_ui(ui, |ui| {
                            for opt in crate::shields::NAMES {
                                if ui.selectable_label(n == opt, crate::shields::label(opt)).clicked() {
                                    crate::shields::set(faces.len(), k, opt);
                                }
                            }
                        });
                    }
                });
            });
        }
    });
}

fn level_hull(x: f64) -> Color32 {
    if x < 0.25 {
        BAD
    } else if x < 0.5 {
        WARN
    } else {
        OK
    }
}

fn on_foot_card(ui: &mut Ui, a: &Value) {
    let air = b(a, "/environment/breathable_atmosphere");
    // air as a pill in the header, so the readings fit on one row
    header(ui, "Environment", |ui| {
        if air {
            pill(ui, "Breathable", OK, OK_LINE);
        } else {
            pill(ui, "Not breathable", BAD, BAD);
        }
    });
    let rad = f(a, "/environment/ambient_radiation_rate");
    let mut items = vec![
        ("Outside", {
            let t = f(a, "/environment/external_temperature");
            big(format!("{t:.1}°C"), 18.0, if (10.0..=30.0).contains(&t) { OK } else { TEXT })
        }),
        ("Radiation", big(format!("{rad:.2}"), 18.0, if rad > 0.0 { WARN } else { TEXT })),
        ("Gravity", big(format!("{:.2} g", f(a, "/vitals/gravity")), 18.0, TEXT)),
        ("Pressure", big(format!("{:.2}", f(a, "/vitals/pressure")), 18.0, TEXT)),
    ];
    let intox = i(a, "/vitals/intoxication_level");
    if intox != 0 {
        items.push(("Intoxication", big(intox.to_string(), 18.0, WARN)));
    }
    let cols = if ui.available_width() < 380.0 { 2 } else { items.len() };
    grid(ui, cols, &items, |ui, (k, v)| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(label(k));
            ui.add(Label::new(v.clone()).truncate());
        });
    });
}

// ---------------------------------------------------------------- ship column

/// Operator mode (5.0, ActorState.operator_mode) as a row of lights; the current mode is lit.
/// Hidden when the game doesn't send it (LIVE 4.10).
fn operator_lights(ui: &mut Ui, a: &Value) {
    let Some(op) = a.pointer("/state/operator_mode").and_then(Value::as_i64) else { return };
    // (mode value, label, lit colour, lit background)
    const MODES: [(i64, &str, Color32, Color32); 9] = [
        (2, "FLIGHT", OK, Color32::from_rgb(0x0f, 0x2a, 0x20)),
        (3, "COMBAT", Color32::WHITE, BAD_BG),
        (4, "TURRET", Color32::WHITE, BAD_BG),
        (5, "MISSILE", Color32::WHITE, BAD_BG),
        (6, "SCAN", BLUE_TXT, BLUE_BG),
        (7, "MINING", BLUE_TXT, BLUE_BG),
        (8, "QUANTUM", VIOLET, Color32::from_rgb(0x22, 0x1a, 0x3a)),
        (9, "REFUEL", BLUE_TXT, BLUE_BG),
        (11, "SALVAGE", BLUE_TXT, BLUE_BG),
    ];
    card(ui, |ui| {
        header(ui, "Operator mode", |ui| {
            if op <= 1 {
                ui.label(RichText::new("INACTIVE").size(11.0).strong().color(FAINT));
            }
        });
        // one row of 9 where they fit; in a 1-wide column 3 rows of 3
        let n = per_row(ui.available_width(), 46.0, &[9, 3]);
        grid(ui, n, &MODES, |ui, (m, label, fg, bg)| {
            let lit = *m == op;
            Frame::new()
                .fill(if lit { *bg } else { INSET })
                .stroke(Stroke::new(if lit { 1.5_f32 } else { 1.0_f32 }, if lit { *fg } else { LINE }))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(0, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // the longest word (7 letters) fits the light: smaller type in a narrow column, never wrapped
                    let size = (ui.available_width() / (7.0 * 0.62)).clamp(8.0, 11.0);
                    ui.vertical_centered(|ui| {
                        ui.add(Label::new(RichText::new(*label).monospace().size(size).strong().color(if lit { *fg } else { FAINT })).extend())
                    });
                });
        });
    });
}

/// The picture of a ground vehicle or power suit, with its name.
fn ride_view(ui: &mut Ui, r: crate::names::Ride, picture: Option<&egui::TextureHandle>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 420.0), Sense::hover());
    crate::steel::panel(ui, rect);
    match picture {
        Some(tex) => {
            let area = rect.shrink2(Vec2::new(34.0, 34.0));
            let size = tex.size_vec2();
            let img = Rect::from_center_size(area.center(), size * (area.width() / size.x).min(area.height() / size.y));
            ui.painter_at(rect).image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "No picture of this one", FontId::proportional(13.0), DIM);
        }
    }
    crate::steel::nameplate_at(ui, rect.left_top() + Vec2::new(26.0, 26.0), r.name);
}

/// Sitting in a turret: the seat's name says so, the game is in turret mode, or a gunner's seat is
/// sending turret data (the pilot's own turret data, if any, doesn't count).
fn in_turret(actor: Option<&Value>, turret: Option<&Value>) -> bool {
    let Some(a) = actor else { return false };
    // a mining or salvage turret has a view like a gunner's
    if tool_turret(actor).is_some() {
        return true;
    }
    // the Reclaimer's salvage seats have no guns to show: the ship's own view
    if crate::names::tool_seat(s(a, "/state/seat_name_raw")).is_some() {
        return false;
    }
    s(a, "/state/seat_name_raw").to_lowercase().contains("turret")
        || i(a, "/state/operator_mode") == 4
        || (turret.is_some() && i(a, "/state/crew_role") == 2)
}

/// Sitting in one of the MOLE's mining turrets or the MOTH's salvage turrets: the tool, and the ship's
/// class and name.
fn tool_turret(actor: Option<&Value>) -> Option<(Tool, (&'static str, &'static str))> {
    crate::names::tool_turret(s(actor?, "/state/seat_name_raw"))
}

/// The mining laser or salvage head among what the game sends as weapons, if it does.
fn turret_tool(weapons: &[Value]) -> Option<&Value> {
    let named = |w: &&Value| {
        let n = s(w, "/name").to_lowercase();
        ["mining", "laser", "salvage"].iter().any(|k| n.contains(k))
    };
    weapons.iter().find(named).or(if let [one] = weapons { Some(one) } else { None })
}

/// The centre column in a turret: turret picture with guns, light amp, threat and ship speed in the
/// corners, then the weapons, shields and hull, and warning lights. Parts the game doesn't send are left out.
fn turret_view(ui: &mut Ui, v: &Value, weapons: Option<&Value>, turret: Option<&Value>, seat: &str, picture: Option<&egui::TextureHandle>, ins: &crate::smart::Insights) {
    use crate::smart::Level;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 380.0), Sense::hover());
    crate::steel::panel(ui, rect);
    if let Some(tex) = picture {
        let area = rect.shrink2(Vec2::new(90.0, 84.0));
        let size = tex.size_vec2();
        let img = Rect::from_center_size(area.center() + Vec2::new(16.0, 8.0), size * (area.width() / size.x).min(area.height() / size.y));
        ui.painter_at(rect).image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    let tool = crate::names::tool_turret(seat).map(|(t, _)| t);
    crate::steel::nameplate_centred(ui, pos2(rect.center().x, rect.top() + 26.0), &crate::names::turret(seat));
    let (bh, m) = (70.0, 26.0);
    let (left, right, top, bottom) = (rect.left() + m, rect.right() - m, rect.top() + m, rect.bottom() - m);
    let guns = weapons.map(|w| arr(w, "/weapons")).unwrap_or(&[]);
    if let Some(tool) = tool {
        if let Some(l) = turret_tool(guns) {
            let (word, col) = if b(l, "/ready_to_fire") {
                ("Ready", OK)
            } else if b(l, "/is_powered") {
                ("Powered", BLUE_TXT)
            } else {
                ("Off", DIM)
            };
            let title = if tool == Tool::Mining { "Laser" } else { "Salvage head" };
            status_box(ui, Rect::from_min_size(pos2(left, top), Vec2::new(116.0, 54.0)), title, word, "", col, false);
        }
    } else if !guns.is_empty() {
        let ready = guns.iter().filter(|g| b(g, "/ready_to_fire")).count();
        let (word, col) = if ready == guns.len() {
            ("Ready".to_string(), OK)
        } else if ready > 0 {
            (format!("{ready} ready"), WARN)
        } else {
            ("Not ready".to_string(), DIM)
        };
        // the game can call the guns ready while WPN is lit (seen on a Perseus until its weapon pips
        // were raised), so a lit WPN light takes over the colour and adds a hint
        let light = gun_light(annunciator(v, "wpn"));
        let (h, w) = if light.is_some() { (bh + 16.0, 166.0) } else { (bh, 150.0) };
        let r = Rect::from_min_size(pos2(left, top), Vec2::new(w, h));
        status_box(ui, r, "Guns", &word, &format!("{ready} of {} ready to fire", guns.len()), light.unwrap_or(col), false);
        if let Some(c) = light {
            ui.painter().text(pos2(r.left() + 12.0, r.top() + 66.0), Align2::LEFT_TOP, "Check weapon power", FontId::proportional(11.5), c);
        }
    }
    if let Some(t) = turret {
        let on = b(t, "/light_amplification");
        status_box(ui, Rect::from_min_size(pos2(right - 104.0, top), Vec2::new(104.0, 54.0)), "Light amp", if on { "On" } else { "Off" }, "", if on { BLUE_TXT } else { DIM }, false);
    }
    if !v.is_null() {
        let (word, col) = match ins.threat {
            Level::Calm => ("Calm", OK),
            Level::Amber => ("Alert", WARN),
            Level::Red => ("Danger", BAD),
        };
        let why = if ins.threat == Level::Calm { "" } else { ins.threat_reason.as_str() };
        status_box(ui, Rect::from_min_size(pos2(left, bottom - bh), Vec2::new(170.0, bh)), "Threat", word, why, col, false);
        let speed = f(v, "/flight/instruments/speed");
        // quantum speeds in km/s, to fit the box
        let speed = if speed >= 10_000.0 { format!("{:.0} km/s", speed / 1000.0) } else { format!("{speed:.0} m/s") };
        status_box(ui, Rect::from_min_size(pos2(right - 136.0, bottom - 54.0), Vec2::new(136.0, 54.0)), "Ship speed", &speed, "", TEXT, false);
        if ins.threat == Level::Red {
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(2.0_f32, BAD), egui::StrokeKind::Outside);
        }
    }
}

/// The Guns box colour while the WPN light is lit: amber for caution, red for major.
fn gun_light(wpn: i64) -> Option<Color32> {
    match wpn {
        3 | 4 => Some(WARN),
        5 | 6 => Some(BAD),
        _ => None,
    }
}

/// One tile per gun, then countermeasures and the fire settings.
fn turret_weapons(ui: &mut Ui, w: &Value) {
    header(ui, "Weapons", |_| {});
    let guns: Vec<(usize, &Value)> = arr(w, "/weapons").iter().enumerate().collect();
    if guns.is_empty() {
        ui.label(RichText::new("None reported").size(12.5).color(FAINT));
    }
    grid(ui, 2, &guns, |ui, (k, x)| {
        let (st, col) = if b(x, "/ready_to_fire") {
            ("READY", OK)
        } else if b(x, "/is_powered") {
            ("POWERED", BLUE_TXT)
        } else {
            ("OFF", FAINT)
        };
        Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(7)).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label(&format!("Gun {}", k + 1)));
            let nm = if s(x, "/name").is_empty() { "Weapon" } else { s(x, "/name") };
            ui.add(Label::new(RichText::new(nm).size(14.0)).truncate());
            ui.label(big(st.to_string(), 17.0, col));
        });
    });
    // a turret seat reports 0 decoys and 0 noise whatever the ship carries, so leave those out
    if arr(w, "/countermeasures").iter().all(|c| i(c, "/amount") == 0) {
        let mut w = w.clone();
        w["countermeasures"] = Value::Array(Vec::new());
        countermeasures_and_modes(ui, &w);
    } else {
        countermeasures_and_modes(ui, w);
    }
}

fn ship_view(ui: &mut Ui, v: &Value, picture: Option<&egui::TextureHandle>, ins: &crate::smart::Insights) {
    // ship view with four status boxes in the corners
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 380.0), Sense::hover());
    crate::steel::panel(ui, rect); // steel plate and well, like the cards
    match picture {
        Some(tex) => {
            // scorg.tools iso render, fitted between the status boxes
            let area = rect.shrink2(Vec2::new(16.0, 46.0));
            let size = tex.size_vec2();
            let scale = (area.width() / size.x).min(area.height() / size.y);
            let img = Rect::from_center_size(area.center(), size * scale);
            ui.painter_at(rect).image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            // (renders by Star-Destroyer at scorg.tools: credited in the README)
        }
        None => ship_outline(&ui.painter_at(rect), rect.shrink2(Vec2::new(90.0, 70.0))),
    }

    let fl = "/flight/state";
    let landed = ins.landed;
    let (bw, bh, m) = (170.0, 70.0, 26.0); // inside the steel bezel
    let tl = Rect::from_min_size(rect.min + Vec2::splat(m), Vec2::new(bw, bh));
    let tr = Rect::from_min_size(pos2(rect.right() - m - bw, rect.top() + m), Vec2::new(bw, bh));
    let bl = Rect::from_min_size(pos2(rect.left() + m, rect.bottom() - m - bh), Vec2::new(bw, bh));
    let br = Rect::from_min_size(pos2(rect.right() - m - bw, rect.bottom() - m - bh), Vec2::new(bw, bh));

    if has(v, &format!("{fl}/gear")) {
        let g = i(v, &format!("{fl}/gear"));
        // gear: up = green, down = red, moving = amber
        let col = match g {
            1 => OK,
            3 => BAD,
            2 | 4 => WARN,
            _ => TEXT,
        };
        let word = match g {
            1 => "Up",
            2 => "Down…", // deploying
            3 => "Down",
            4 => "Up…",   // retracting
            _ => "—",
        };
        // gear and landed / airborne side by side, same size; landed green, airborne blue
        status_cells(ui, rect.left() + 22.0, tl.top(), false, &[("Gear", word.to_string(), col), landed_cell(landed, ins.space)]);
    } else {
        status_cells(ui, rect.left() + 22.0, tl.top(), false, &[landed_cell(landed, ins.space)]);
    }
    let lights = b(v, "/lights_enabled");
    // lights and (when the ship has it) VTOL side by side, in a short box tucked into the
    // top-right corner so it stays clear of the ship picture
    let mut cells = vec![("Lights", if lights { "On" } else { "Off" }.to_string(), if lights { BLUE_TXT } else { DIM })];
    if has(v, "/flight/state/vtol") {
        let (word, col) = match i(v, "/flight/state/vtol") {
            3 => ("On", BLUE_TXT),
            2 => ("On…", WARN),  // deploying
            4 => ("Off…", WARN), // retracting
            _ => ("Off", DIM),
        };
        cells.push(("VTOL", word.to_string(), col));
    }
    status_cells(ui, rect.right() - 22.0, tr.top(), true, &cells);
    if has(v, "/doors") {
        let open = i(v, "/doors/open_state");
        status_box(ui, bl, "Doors", name(DOOR, open), name(LOCK, i(v, "/doors/lock_state")), if open == 1 { WARN } else { TEXT }, open == 1);
    } else {
        status_box(ui, bl, "Doors", "Not reported", "Not reported from this seat", DIM, false);
    }
    let bi = "/flight/instruments/boost";
    if has(v, bi) {
        let engaged = b(v, &format!("{bi}/engaged"));
        let crit = b(v, &format!("{bi}/critical"));
        let (word, col) = if crit {
            ("Critical", BAD)
        } else if engaged {
            ("Engaged", BLUE_TXT)
        } else {
            ("Ready", TEXT)
        };
        let reserve = if engaged {
            format!("Output {:.0}% · reserve {:.0}%", f(v, &format!("{bi}/output")) * 100.0, f(v, &format!("{bi}/reserves")) * 100.0)
        } else {
            format!("Reserve {:.0}%", f(v, &format!("{bi}/reserves")) * 100.0)
        };
        status_box(ui, br, "Boost", word, &reserve, col, false);
    }

}

/// The ship's power switches.
fn power_card(ui: &mut Ui, v: &Value) {
    if has(v, "/power") {
        card(ui, |ui| {
            header(ui, "Power", |_| {});
            let items: Vec<(&str, bool)> = POWER.iter().map(|(l, k)| (*l, b(v, &format!("/power/{k}")))).collect();
            // one row of 9 where they fit; in a 1-wide column 3 rows of 3
            let n = per_row(ui.available_width(), 46.0, &[9, 3]);
            grid(ui, n, &items, |ui, (l, on)| chip(ui, l, *on));
        });
    }
}

fn warning_lights(ui: &mut Ui, v: &Value) {
    if has(v, "/annunciators") {
        card(ui, |ui| {
            header(ui, "Warning lights", |_| {});
            let flash_on = (ui.input(|inp| inp.time) * 2.0) as i64 % 2 == 0;
            let items: Vec<(&str, i64)> = ANNUNCIATORS.iter().map(|k| (*k, annunciator(v, k))).collect();
            // one row where all 11 fit; else the ship's systems on one row and the threats on the next
            let one_row = per_row(ui.available_width(), 38.0, &[11, 6]) == 11;
            let rows: Vec<&[(&str, i64)]> = if one_row { vec![&items[..]] } else { vec![&items[..6], &items[6..]] };
            for (r, row) in rows.into_iter().enumerate() {
                if r > 0 {
                    ui.add_space(8.0);
                }
                warning_row(ui, row, if one_row { 11 } else { 6 }, flash_on);
            }
        });
    }
}

/// One row of warning lights, `cols` to the row.
fn warning_row(ui: &mut Ui, items: &[(&str, i64)], cols: usize, flash_on: bool) {
    {
        {
            grid(ui, cols, items, |ui, &(k, st): &(&str, i64)| {
                let st = &st;
                let lit = !matches!(st, 3 | 5) || flash_on;
                let (fg, bg, line) = match (*st, lit) {
                    (1, _) => (OK, INSET, LINE),
                    (3 | 4, true) => (WARN, INSET, WARN_LINE),
                    (5 | 6, true) => (Color32::WHITE, BAD_BG, BAD),
                    _ => (FAINT, INSET, LINE),
                };
                Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, line))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(0, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // 5 letters (BOOST) fit the light: smaller type in a narrow column
                        let size = (ui.available_width() / (5.0 * 0.68)).clamp(8.5, 12.0);
                        ui.vertical_centered(|ui| ui.label(RichText::new(k.to_uppercase()).monospace().size(size).strong().color(fg)));
                    });
            });
        }
    }
}

fn chip(ui: &mut Ui, text: &str, on: bool) {
    Frame::new()
        .fill(if on { BLUE_BG } else { INSET })
        .stroke(Stroke::new(1.0_f32, if on { BLUE_LINE } else { LINE }))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(0, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(text.to_uppercase()).size(10.5).strong().color(if on { BLUE_TXT } else { FAINT }))
            });
        });
}

/// Landed (green), airborne (blue), or in space (violet: no altitude reading and no air), for
/// the ship view.
/// Where each shield face is drawn on the ring: (start angle, end angle, radius, width), angles
/// in radians with 0 = right and -90° = up. Faces go to their face-map direction (front up,
/// right right, back down, left left), each sharing its side evenly with any other face mapped
/// there; top and bottom are short inner arcs (upper and lower). One face is the whole ring.
fn shield_arcs(names: &[String]) -> Vec<(f32, f32, f32, f32)> {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let n = names.len();
    if n <= 1 {
        return vec![(0.0, TAU, 44.0, 8.0); n];
    }
    let flat: Vec<&str> = names.iter().map(String::as_str).filter(|s| matches!(*s, "front" | "right" | "back" | "left")).collect();
    // the sides in use, clockwise from the nose; each gets an equal share of the ring
    let sides: Vec<(&str, f32)> = [("front", -FRAC_PI_2), ("right", 0.0), ("back", FRAC_PI_2), ("left", PI)].into_iter().filter(|(s, _)| flat.contains(s)).collect();
    let span = TAU / sides.len().max(1) as f32;
    let gap = 0.08;
    names
        .iter()
        .enumerate()
        .map(|(k, name)| match name.as_str() {
            "top" => (-FRAC_PI_2 - 0.9, -FRAC_PI_2 + 0.9, 30.0, 5.0),
            "bottom" => (FRAC_PI_2 - 0.9, FRAC_PI_2 + 0.9, 30.0, 5.0),
            s => {
                let centre = sides.iter().find(|(x, _)| *x == s).map(|(_, a)| *a).unwrap_or(-FRAC_PI_2);
                // faces mapped to the same side split it
                let same: Vec<usize> = (0..n).filter(|&j| names[j] == *name).collect();
                let part = span / same.len() as f32;
                let i = same.iter().position(|&j| j == k).unwrap_or(0) as f32;
                let a0 = centre - span / 2.0 + part * i;
                (a0 + gap, a0 + part - gap, 44.0, 8.0)
            }
        })
        .collect()
}

/// Landed / Space / Airborne, as worked out in smart.rs (station pads and orbit included).
fn landed_cell(landed: bool, space: bool) -> (&'static str, String, Color32) {
    if landed {
        ("Status", "Landed".into(), OK)
    } else if space {
        ("Status", "Space".into(), VIOLET)
    } else {
        ("Status", "Airborne".into(), BLUE_TXT)
    }
}

/// A short see-through box with a few title/value pairs side by side (e.g. Gear | Landed,
/// Lights | VTOL). Each cell is as wide as its text. Placed at `top` y, starting at `x` (or
/// ending at `x` when `from_right`).
fn status_cells(ui: &mut Ui, x: f32, top: f32, from_right: bool, cells: &[(&str, String, Color32)]) {
    let p = ui.painter();
    let label_col = Color32::from_rgb(0xa8, 0xb6, 0xc8);
    let widths: Vec<f32> = cells
        .iter()
        .map(|(t, v, _)| {
            let wt = p.layout_no_wrap(t.to_uppercase(), FontId::proportional(11.0), label_col).size().x;
            let wv = p.layout_no_wrap(v.to_uppercase(), FontId::proportional(19.0), label_col).size().x;
            wt.max(wv).max(46.0)
        })
        .collect();
    let gap = 18.0;
    let w = widths.iter().sum::<f32>() + gap * (cells.len().saturating_sub(1)) as f32 + 24.0;
    let left = if from_right { x - w } else { x };
    let r = Rect::from_min_size(pos2(left, top), Vec2::new(w, 52.0));
    p.rect(r, 9.0, Color32::from_rgba_unmultiplied(0x0b, 0x11, 0x19, 70), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x2a, 0x3a, 0x4e, 160)), egui::StrokeKind::Inside);
    let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, 200);
    let mut cx = r.left() + 12.0;
    for (k, ((title, value, col), cw)) in cells.iter().zip(&widths).enumerate() {
        if k > 0 {
            let lx = cx - gap / 2.0;
            p.line_segment([pos2(lx, r.top() + 10.0), pos2(lx, r.bottom() - 10.0)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x2a, 0x3a, 0x4e, 200)));
        }
        let text = |y: f32, t: String, size: f32, c: Color32| {
            p.text(pos2(cx + 1.0, r.top() + y + 1.0), Align2::LEFT_TOP, &t, FontId::proportional(size), shadow);
            p.text(pos2(cx, r.top() + y), Align2::LEFT_TOP, &t, FontId::proportional(size), c);
        };
        text(9.0, title.to_uppercase(), 11.0, label_col);
        text(24.0, value.to_uppercase(), 19.0, *col);
        cx += cw + gap;
    }
}

fn status_box(ui: &mut Ui, r: Rect, title: &str, value: &str, sub: &str, color: Color32, highlight: bool) {
    // See-through so the ship picture shows behind; text gets a 1 px dark shadow to stay crisp.
    let p = ui.painter();
    let stroke = if highlight { Stroke::new(1.5_f32, WARN) } else { Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x2a, 0x3a, 0x4e, 160)) };
    p.rect(r, 9.0, Color32::from_rgba_unmultiplied(0x0b, 0x11, 0x19, 70), stroke, egui::StrokeKind::Inside);
    let x = r.left() + 12.0;
    let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, 200);
    let text = |y: f32, t: String, size: f32, col: Color32| {
        p.text(pos2(x + 1.0, r.top() + y + 1.0), Align2::LEFT_TOP, &t, FontId::proportional(size), shadow);
        p.text(pos2(x, r.top() + y), Align2::LEFT_TOP, &t, FontId::proportional(size), col);
    };
    text(10.0, title.to_uppercase(), 11.0, Color32::from_rgb(0xa8, 0xb6, 0xc8));
    text(26.0, value.to_uppercase(), 19.0, color);
    if !sub.is_empty() {
        text(50.0, sub.to_string(), 11.5, Color32::from_rgb(0xa8, 0xb6, 0xc8));
    }
}

/// Generic top-down ship outline (the stream has no ship art).
fn ship_outline(p: &egui::Painter, area: Rect) {
    let pts: [(f32, f32); 11] = [
        (100.0, 10.0),
        (110.0, 44.0),
        (160.0, 98.0),
        (163.0, 116.0),
        (122.0, 106.0),
        (116.0, 130.0),
        (84.0, 130.0),
        (78.0, 106.0),
        (37.0, 116.0),
        (40.0, 98.0),
        (90.0, 44.0),
    ];
    let scale = (area.width() / 200.0).min(area.height() / 140.0);
    let off = area.center() - Vec2::new(100.0, 70.0) * scale;
    let map = |(x, y): (f32, f32)| -> Pos2 { off + Vec2::new(x, y) * scale };
    let hull: Vec<Pos2> = pts.iter().copied().map(map).collect();
    // fan of triangles from an interior point, since the outline is concave
    let c = map((100.0, 95.0));
    for k in 0..hull.len() {
        let (a, bb) = (hull[k], hull[(k + 1) % hull.len()]);
        p.add(Shape::convex_polygon(vec![c, a, bb], HULL, Stroke::NONE));
    }
    p.add(Shape::closed_line(hull, Stroke::new(1.5_f32, HULL_LINE)));
    let canopy: Vec<Pos2> = [(100.0, 26.0), (106.0, 52.0), (94.0, 52.0)].into_iter().map(map).collect();
    p.add(Shape::convex_polygon(canopy, Color32::from_rgb(0x24, 0x38, 0x4c), Stroke::NONE));
}

/// Simple line figure, coloured by health.
fn body_figure(ui: &mut Ui, color: Color32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter_at(rect);
    let scale = (rect.height() - 10.0) / 110.0;
    let off = pos2(rect.center().x - 30.0 * scale, rect.top() + 5.0);
    let map = |(x, y): (f32, f32)| -> Pos2 { off + Vec2::new(x, y) * scale };
    let stroke = Stroke::new(1.8_f32, color);
    p.circle_stroke(map((30.0, 10.0)), 7.0 * scale, stroke);
    let body: [(f32, f32); 17] = [
        (22.0, 20.0),
        (38.0, 20.0),
        (43.0, 24.0),
        (47.0, 52.0),
        (42.0, 53.0),
        (38.0, 32.0),
        (38.0, 56.0),
        (41.0, 106.0),
        (34.0, 106.0),
        (30.0, 66.0),
        (26.0, 106.0),
        (19.0, 106.0),
        (22.0, 56.0),
        (22.0, 32.0),
        (18.0, 53.0),
        (13.0, 52.0),
        (17.0, 24.0),
    ];
    p.add(Shape::closed_line(body.iter().copied().map(map).collect(), stroke));
    for (x1, y1, x2, y2) in [(22.0, 40.0, 38.0, 40.0), (22.0, 56.0, 38.0, 56.0)] {
        p.line_segment([map((x1, y1)), map((x2, y2))], Stroke::new(1.0_f32, color.gamma_multiply(0.5)));
    }
}

#[cfg(test)]
mod turret_tests {
    use super::{gun_light, in_turret, tool_turret, turret_tool, Tool, BAD, WARN};
    use serde_json::json;

    #[test]
    fn guns_box_follows_the_wpn_light() {
        assert_eq!((gun_light(1), gun_light(2)), (None, None)); // on and fine, off
        assert_eq!((gun_light(4), gun_light(6)), (Some(WARN), Some(BAD)));
    }

    #[test]
    fn turret_view_only_in_a_turret() {
        let t = json!({ "light_amplification": false });
        let a = |seat: &str, op: i64, role: i64| json!({ "state": { "seat_name_raw": seat, "operator_mode": op, "crew_role": role } });
        assert!(in_turret(Some(&a("RSI_Polaris_SCItem_SeatAccess_Turret_Side_Left", 0, 0)), None));
        assert!(in_turret(Some(&a("", 4, 0)), None));
        assert!(in_turret(Some(&a("", 0, 2)), Some(&t)));
        assert!(!in_turret(Some(&a("ANVL_Arrow_Seat_Pilot", 2, 1)), Some(&t)));
        assert!(!in_turret(Some(&a("", 0, 2)), None));
        assert!(!in_turret(None, Some(&t)));
        // the MOLE's miners and the MOTH's salvagers have a view like a gunner's; their pilots and the
        // Reclaimer's salvage seats don't
        for (ship, op, tool) in [("MOLE", 7, Tool::Mining), ("MOTH", 11, Tool::Salvage)] {
            for side in ["Front", "Left", "Right"] {
                let seat = a(&format!("ARGO_{ship}_Turret{side}_SeatAccess_970500544743"), op, 2);
                assert!(in_turret(Some(&seat), None) && tool_turret(Some(&seat)).is_some_and(|t| t.0 == tool), "{ship} {side}");
            }
        }
        for seat in ["ARGO_MOLE_SCItem_SeatAccess_1", "ARGO_MOTH_SCItem_SeatAccess_1", "AEGS_Reclaimer_SCItem_SeatAccess_CoPilot_1"] {
            assert!(!in_turret(Some(&a(seat, 0, 2)), None), "{seat}");
        }
        assert!(tool_turret(Some(&a("RSI_Polaris_SCItem_SeatAccess_Turret_Side_Left", 0, 0))).is_none());
    }

    #[test]
    fn the_tool_among_the_weapons() {
        let w = json!([{ "name": "Decoy" }, { "name": "Arbor MH2 Mining Laser", "is_powered": true }]);
        assert_eq!(turret_tool(w.as_array().unwrap()).unwrap()["is_powered"], true);
        assert!(turret_tool(&[json!({ "name": "GRIN_Arbor_S2" })]).is_some(), "the only one there");
        assert!(turret_tool(&[json!({ "name": "a" }), json!({ "name": "b" })]).is_none() && turret_tool(&[]).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::shield_arcs;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn centre(a: (f32, f32, f32, f32)) -> f32 {
        (a.0 + a.1) / 2.0
    }

    #[test]
    fn shield_faces_sit_where_they_face() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        // the game's index order doesn't matter: each goes to its side, nose up
        let a = shield_arcs(&n(&["front", "back", "left", "right"]));
        assert!(close(centre(a[0]), -FRAC_PI_2), "F at the top");
        assert!(close(centre(a[1]), FRAC_PI_2), "R at the bottom");
        assert!(close(centre(a[2]), PI), "L on the left");
        assert!(close(centre(a[3]), 0.0), "Rt on the right");
        // six faces: top and bottom are the inner arcs
        let a = shield_arcs(&n(&["front", "back", "left", "right", "top", "bottom"]));
        assert!(a[4].2 < a[0].2 && a[5].2 < a[0].2);
        // two faces: front is the upper half, back the lower
        let a = shield_arcs(&n(&["front", "back"]));
        assert!(close(centre(a[0]), -FRAC_PI_2) && close(centre(a[1]), FRAC_PI_2));
        assert!(a[0].1 - a[0].0 > 2.5, "half the ring each");
    }
}

// ---------------------------------------------------------------- session summary graphs

const ACT_COL: [Color32; 7] = [
    Color32::from_rgb(0x3d, 0xdc, 0x97), // on foot
    Color32::from_rgb(0x3a, 0xa8, 0xe8), // flying
    Color32::from_rgb(0xb1, 0x8c, 0xff), // quantum
    Color32::from_rgb(0xff, 0x5d, 0x6c), // combat
    Color32::from_rgb(0xff, 0x87, 0x16), // mining
    Color32::from_rgb(0x4a, 0xd0, 0xc8), // salvage
    Color32::from_rgb(0x7d, 0x8c, 0xa0), // landed
];

/// The summary's headline numbers, wallet and fuel graphs over the session (with what you were
/// doing as a coloured band), and time and earnings per activity.
fn session_graphs(ui: &mut Ui, s: &crate::session::Session) {
    use crate::session::{dur, thousands, ACTIVITIES};
    let secs: f64 = s.activity_secs.iter().sum::<f64>().max(s.samples.last().map(|p| p.t).unwrap_or(0.0)).max(1.0);
    let earned = s.earned();
    let known = s.earnings().is_some();
    // headline
    ui.horizontal_wrapped(|ui| {
        let stat = |ui: &mut Ui, label: &str, v: String, c: Color32| {
            ui.vertical(|ui| {
                ui.label(RichText::new(label).size(10.5).color(DIM));
                ui.label(RichText::new(v).size(20.0).color(c));
            });
            ui.add_space(18.0);
        };
        stat(ui, "TIME", dur(secs), TEXT);
        if known {
            stat(ui, "EARNED", format!("{}{} aUEC", if earned > 0 { "+" } else { "" }, thousands(earned)), if earned >= 0 { OK } else { BAD });
        } else {
            stat(ui, "EARNED", "unknown".into(), DIM);
        }
        if let Some(h) = s.per_hour() {
            stat(ui, "PER HOUR", format!("{} aUEC", thousands(h as i64)), TEXT);
        }
        stat(ui, "JUMPS", s.jumps.len().to_string(), VIOLET);
        stat(ui, "DEATHS", s.deaths.to_string(), if s.deaths > 0 { BAD } else { TEXT });
    });
    if s.wallet.is_none() {
        let why = if known { "Mission payments only, from the game's log: the game didn't send your balance, so sales and spending are missing." } else { "The game didn't send your balance, and its log shows no mission payments." };
        ui.label(RichText::new(why).size(12.0).color(WARN));
    }
    ui.add_space(6.0);
    let pts = &s.samples;
    if pts.len() >= 2 {
        // wallet
        let w: Vec<(f64, f64)> = pts.iter().filter_map(|p| p.wallet.map(|w| (p.t, w as f64))).collect();
        if w.len() >= 2 {
            let lo = w.iter().map(|x| x.1).fold(f64::MAX, f64::min);
            let hi = w.iter().map(|x| x.1).fold(f64::MIN, f64::max);
            let pad = ((hi - lo) * 0.1).max(1000.0);
            let note = format!("{} to {}", thousands(w[0].1 as i64), thousands(w.last().unwrap().1 as i64));
            chart(ui, "WALLET", 120.0, secs, lo - pad, hi + pad, &[(w, BLUE_TXT)], pts, &note);
        }
        // fuel
        let h2: Vec<(f64, f64)> = pts.iter().filter_map(|p| p.h2.map(|v| (p.t, v * 100.0))).collect();
        let qt: Vec<(f64, f64)> = pts.iter().filter_map(|p| p.qt.map(|v| (p.t, v * 100.0))).collect();
        if h2.len() >= 2 || qt.len() >= 2 {
            chart(ui, "FUEL  (blue H2, violet QT, %)", 90.0, secs, 0.0, 100.0, &[(h2, BLUE), (qt, VIOLET)], pts, "");
        }
    }
    // time and earnings per activity
    ui.add_space(6.0);
    ui.label(RichText::new("WHAT YOU DID").size(10.5).color(DIM));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(3), INSET);
    let mut x = rect.left();
    for k in 0..ACTIVITIES.len() {
        let wdt = rect.width() * (s.activity_secs[k] / secs) as f32;
        if wdt >= 1.0 {
            p.rect_filled(Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(wdt, rect.height())), CornerRadius::ZERO, ACT_COL[k]);
            x += wdt;
        }
    }
    ui.label(RichText::new("Contract pay is from the game's log. Other money goes to what you were doing, or to the mining or salvage you sold.").size(11.0).color(FAINT));
    ui.add_space(4.0);
    egui::Grid::new("activities").num_columns(4).spacing(Vec2::new(18.0, 3.0)).show(ui, |ui| {
        for k in 0..ACTIVITIES.len() {
            if s.activity_secs[k] < 30.0 && s.activity_earned[k] == 0 {
                continue;
            }
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(2), ACT_COL[k]);
                ui.label(RichText::new(ACTIVITIES[k]).size(12.5).color(TEXT));
            });
            ui.label(RichText::new(dur(s.activity_secs[k])).size(12.5).color(DIM));
            ui.label(RichText::new(format!("{:.0}%", 100.0 * s.activity_secs[k] / secs)).size(12.5).color(DIM));
            let e = s.activity_earned[k];
            // the amount only: a rate per activity left out the trips that earned it (on foot showed
            // 263,729 aUEC/h beside the session's 152,131), so the session's one rate is at the top
            ui.label(RichText::new(if e != 0 { format!("{}{} aUEC", if e > 0 { "+" } else { "" }, thousands(e)) } else { String::new() }).size(12.5).color(if e >= 0 { OK } else { BAD }));
            ui.end_row();
        }
        // 5.0: main menu, loading and open menus, kept apart from the play
        if s.menu_secs >= 30.0 {
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                ui.label(RichText::new("In menus").size(12.5).color(DIM));
            });
            ui.label(RichText::new(dur(s.menu_secs)).size(12.5).color(DIM));
            ui.label("");
            ui.label(RichText::new("not counted per hour").size(12.0).color(FAINT));
            ui.end_row();
        }
    });
    if s.contracts.is_empty() {
        return;
    }
    ui.add_space(8.0);
    let (n, sum) = s.contracts.iter().fold((0, 0), |(n, sum), c| (n + c.1, sum + c.2));
    ui.horizontal(|ui| {
        ui.label(RichText::new("CONTRACTS PAID").size(10.5).color(DIM));
        ui.label(RichText::new(format!("{n}")).size(12.5).color(DIM));
        ui.label(RichText::new(format!("+{} aUEC", thousands(sum))).size(12.5).color(OK));
    });
    let mut best: Vec<_> = s.contracts.iter().collect();
    best.sort_by_key(|c| -c.2);
    const MOST: usize = 6;
    for (title, n, sum) in best.iter().take(MOST) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("+{}", thousands(*sum))).size(12.5).monospace().color(OK));
            let times = if *n > 1 { format!("{n} × ") } else { String::new() };
            ui.add(Label::new(RichText::new(format!("{times}{title}")).size(12.5).color(TEXT)).truncate());
        });
    }
    if best.len() > MOST {
        ui.label(RichText::new(format!("and {} more", best.len() - MOST)).size(12.0).color(DIM));
    }
}

/// A line chart over the session, with the activity band under it.
#[allow(clippy::too_many_arguments)]
fn chart(ui: &mut Ui, title: &str, h: f32, secs: f64, lo: f64, hi: f64, lines: &[(Vec<(f64, f64)>, Color32)], pts: &[crate::session::Sample], note: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(10.5).color(DIM));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(note).size(11.5).color(DIM)));
    });
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h + 8.0), Sense::hover());
    let p = ui.painter();
    let plot = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.bottom() - 8.0));
    p.rect_filled(plot, CornerRadius::same(4), INSET);
    for k in 1..4 {
        let y = plot.top() + plot.height() * k as f32 / 4.0;
        p.line_segment([egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)], Stroke::new(1.0_f32, LINE));
    }
    let to = |t: f64, v: f64| egui::pos2(plot.left() + plot.width() * (t / secs).clamp(0.0, 1.0) as f32, plot.bottom() - plot.height() * ((v - lo) / (hi - lo).max(1e-9)).clamp(0.0, 1.0) as f32);
    for (line, c) in lines {
        if line.len() >= 2 {
            let pts: Vec<egui::Pos2> = line.iter().map(|(t, v)| to(*t, *v)).collect();
            p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, *c)));
        }
    }
    // time marks: every hour (every 15 min for sessions under an hour)
    let step = if secs < 3600.0 { 900.0 } else { 3600.0 };
    let mut tm = step;
    while tm < secs {
        let x = plot.left() + plot.width() * (tm / secs) as f32;
        p.line_segment([egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())], Stroke::new(1.0_f32, LINE2));
        let lab = if step >= 3600.0 { format!("{:.0} h", tm / 3600.0) } else { format!("{:.0} min", tm / 60.0) };
        p.text(egui::pos2(x + 3.0, plot.top() + 2.0), Align2::LEFT_TOP, lab, egui::FontId::proportional(10.5), FAINT);
        tm += step;
    }
    // activity band
    for w in pts.windows(2) {
        let x0 = plot.left() + plot.width() * (w[0].t / secs) as f32;
        let x1 = plot.left() + plot.width() * (w[1].t / secs) as f32;
        p.rect_filled(Rect::from_min_max(egui::pos2(x0, rect.bottom() - 5.0), egui::pos2(x1 + 0.5, rect.bottom())), CornerRadius::ZERO, ACT_COL[w[0].activity]);
    }
}

/// Runs a piece of the window without a screen, so tests can read it and click it.
#[cfg(test)]
mod clicks {
    use super::*;

    fn texts(s: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match s {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect().center())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }

    pub struct Screen(egui::Context);

    impl Screen {
        pub fn new() -> Self {
            Screen(egui::Context::default())
        }

        fn frame(&self, events: Vec<egui::Event>, body: &mut dyn FnMut(&mut Ui)) -> Vec<(String, Pos2)> {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1000.0, 2400.0))), events, ..Default::default() };
            let out = self.0.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| body(ui));
            });
            let mut t = Vec::new();
            out.shapes.iter().for_each(|s| texts(&s.shape, &mut t));
            t
        }

        pub fn read(&self, body: &mut dyn FnMut(&mut Ui)) -> Vec<String> {
            self.frame(vec![], body);
            self.frame(vec![], body).into_iter().map(|t| t.0).collect()
        }

        /// Clicks this point (a picture: no text to find it by).
        pub fn click_at(&self, pos: Pos2, body: &mut dyn FnMut(&mut Ui)) {
            self.frame(vec![], body);
            self.frame(vec![], body);
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            self.frame(vec![egui::Event::PointerMoved(pos)], body);
            self.frame(vec![button(true)], body);
            self.frame(vec![button(false)], body);
        }

        pub fn key(&self, key: egui::Key, body: &mut dyn FnMut(&mut Ui)) {
            self.frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], body);
        }

        /// Clicks the last text that is this: a window's button, drawn over the page.
        pub fn click_last(&self, text: &str, body: &mut dyn FnMut(&mut Ui)) {
            self.frame(vec![], body);
            let seen = self.frame(vec![], body);
            let pos = seen.iter().rfind(|t| t.0 == text).unwrap_or_else(|| panic!("no {text:?} in {seen:?}")).1;
            self.click_at(pos, body);
        }

        /// Clicks the first text that starts like this.
        pub fn click(&self, text: &str, body: &mut dyn FnMut(&mut Ui)) {
            self.frame(vec![], body);
            let seen = self.frame(vec![], body);
            let pos = seen.iter().find(|t| t.0.starts_with(text)).unwrap_or_else(|| panic!("no {text:?} in {seen:?}")).1;
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            self.frame(vec![egui::Event::PointerMoved(pos)], body);
            self.frame(vec![button(true)], body);
            self.frame(vec![button(false)], body);
        }
    }
}

// ------------------------------------------------------------ panels, columns and Arrange mode

/// Arrange mode's blue.
const ARR: Color32 = Color32::from_rgb(90, 175, 235);

impl Cockpit {
    /// The columns of a situation's arrangement, side by side.
    fn draw_columns(&mut self, ui: &mut Ui, a: &crate::layout::Arrangement, full: Vec2, cx: &PanelCtx) {
        let gap = 8.0;
        let (widths, over) = crate::layout::widths(&a.columns, full.x, 330.0, gap);
        self.arrange.panels.clear();
        self.arrange.columns.clear();
        let draw = |me: &mut Self, ui: &mut Ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (ci, (c, w)) in a.columns.iter().zip(&widths).enumerate() {
                    let rect = column(ui, &format!("col{ci}"), *w, full.y, |ui| {
                        if me.arrange.on {
                            me.column_head(ui, ci, c.wide, a.columns.len());
                            ui.add_space(6.0);
                        }
                        // panels 10 apart; one with nothing to show takes no room at all (each is
                        // drawn in a child first, and only one that drew something is given room)
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let mut drawn = false;
                        for (pi, id) in c.panels.iter().enumerate() {
                            let left = ui.cursor().left();
                            let top = ui.cursor().top() + if drawn { 10.0 } else { 0.0 };
                            let space = Rect::from_min_size(pos2(left, top), Vec2::new(ui.available_width(), f32::INFINITY));
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(space).layout(Layout::top_down(Align::Min)));
                            child.spacing_mut().item_spacing.y = 10.0;
                            me.panel(&mut child, id, c.wide, cx);
                            let mut r = child.min_rect();
                            if r.height() < 4.0 {
                                if !me.arrange.on {
                                    continue;
                                }
                                r = placeholder(&mut child, id, cx.situation);
                            }
                            ui.allocate_rect(Rect::from_min_max(pos2(left, ui.cursor().top()), r.max), Sense::hover());
                            drawn = true;
                            if me.arrange.on {
                                me.arrange.panels.push((ci, pi, r));
                                me.panel_overlay(ui, id, r, c.wide);
                            }
                        }
                        if me.arrange.on && c.panels.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new("Drop panels here").size(12.0).color(FAINT));
                        }
                    });
                    me.arrange.columns.push(rect);
                }
            });
        };
        if over {
            // more columns than the window is wide: it scrolls sideways
            egui::ScrollArea::horizontal().id_salt("columns-wide").show(ui, |ui| draw(self, ui));
        } else {
            draw(self, ui);
        }
    }

    /// One panel, by its id. Draws nothing when the game doesn't send what it shows.
    fn panel(&mut self, ui: &mut Ui, id: &str, wide: bool, cx: &PanelCtx) {
        let d = cx.data;
        let veh = d.vehicle.unwrap_or(&Value::Null);
        match id {
            "body" => {
                if let Some(a) = d.actor {
                    // big in a wide column (on foot), compact beside the ship
                    let fig = if !wide {
                        230.0
                    } else if self.autosize.on {
                        560.0
                    } else {
                        (cx.full_y - 158.0).clamp(200.0, 600.0)
                    };
                    body_card(ui, a, fig, self.character.as_ref(), &self.insights);
                }
            }
            "location" => {
                if let Some(a) = d.actor {
                    location_card(ui, a);
                }
            }
            "contract" => {
                if let Some(a) = d.actor {
                    let bps = &self.blueprints;
                    if let Some(k) = contract_card(ui, a, d.vehicle, &|id| bps.owns(id)) {
                        self.close_pages();
                        self.blueprints.show_mission(k);
                    }
                }
            }
            "session" => {
                if let Some(a) = d.actor {
                    session_card(ui, a, &self.session);
                }
            }
            "operator" => {
                if let Some(a) = d.actor {
                    operator_lights(ui, a);
                }
            }
            "ship" => {
                if let Some(v) = d.vehicle.filter(|_| cx.situation == "ship") {
                    ship_view(ui, v, cx.ship_tex, &self.insights);
                }
            }
            "turret" => {
                if cx.situation == "turret" {
                    let seat = d.actor.map(|a| s(a, "/state/seat_name_raw")).unwrap_or("");
                    let pic = match tool_turret(d.actor) {
                        Some((Tool::Mining, _)) => &self.mining_turret_pic,
                        Some((Tool::Salvage, _)) => &self.salvage_turret_pic,
                        None => &self.turret_pic,
                    };
                    turret_view(ui, veh, d.weapons, d.turret, seat, pic.as_ref(), &self.insights);
                }
            }
            "ride" => {
                if let Some(r) = cx.ride.filter(|_| cx.situation == "ride") {
                    ride_view(ui, r, cx.ship_tex);
                }
            }
            "shields" => {
                if d.vehicle.is_some() || cx.situation == "turret" {
                    shields_hull(ui, veh, &self.insights);
                }
            }
            "power" => {
                if let Some(v) = d.vehicle {
                    power_card(ui, v);
                }
            }
            "warnings" => {
                if let Some(v) = d.vehicle {
                    warning_lights(ui, v);
                }
            }
            "fuel" => {
                if let Some(v) = d.vehicle {
                    fuel_strip(ui, v, &self.insights);
                }
            }
            "environment" => {
                if let Some(a) = d.actor {
                    card(ui, |ui| on_foot_card(ui, a));
                }
            }
            "flight" => {
                if let Some(v) = d.vehicle {
                    self.flight_card(ui, v);
                }
            }
            "quantum" => {
                if let Some(v) = d.vehicle {
                    quantum_panel(ui, Some(v), &self.session, &self.insights);
                }
            }
            "assists" => {
                if let Some(v) = d.vehicle {
                    // the turret's light amp is on the turret view in a turret
                    assists_card(ui, v, if cx.situation == "turret" { None } else { d.turret });
                }
            }
            "weapons" => {
                // in a turret its guns are on Turret weapons
                if let Some(w) = d.weapons.filter(|_| cx.situation != "turret") {
                    card(ui, |ui| weapons(ui, w));
                }
            }
            "turret_weapons" => {
                if let Some(w) = d.weapons.filter(|_| cx.situation == "turret" && tool_turret(d.actor).is_none()) {
                    card(ui, |ui| turret_weapons(ui, w));
                }
            }
            "jobs" => self.refinery.jobs_card(ui),
            "resources" => resources_or_refinery(ui, cx.live),
            "perf" => perf_card(ui, cx.live, &self.insights, &self.session),
            _ => {}
        }
    }

    /// In Arrange mode, above a column: 1 or 2 wide, and taking the column away.
    fn column_head(&mut self, ui: &mut Ui, ci: usize, wide: bool, count: usize) {
        let sit = self.arrange.situation;
        let mut a = self.layouts.get(sit);
        let mut changed = false;
        Frame::new().fill(Color32::from_rgb(12, 26, 38)).stroke(Stroke::new(1.0_f32, ARR)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("COLUMN {}", ci + 1)).size(11.5).strong().color(ARR));
                for (label, w) in [("1 wide", false), ("2 wide", true)] {
                    if ui.selectable_label(wide == w, RichText::new(label).size(12.0)).clicked() && wide != w {
                        a.columns[ci].wide = w;
                        changed = true;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if count > 1 && ui.small_button("Remove").on_hover_text("Take this column away: its panels go to the column on its left").clicked() {
                        a.remove_column(ci);
                        changed = true;
                    }
                });
            });
        });
        if changed {
            self.layouts.set(sit, a);
        }
    }

    /// In Arrange mode, over a panel: its outline, name and the grip it's dragged by.
    fn panel_overlay(&mut self, ui: &mut Ui, id: &str, r: Rect, wide: bool) {
        let p = ui.painter().clone();
        let lifted = self.arrange.dragging.as_deref() == Some(id);
        p.rect_filled(r, 6.0, Color32::from_rgba_unmultiplied(0, 0, 0, if lifted { 170 } else { 70 }));
        p.rect_stroke(r, 6.0, Stroke::new(if lifted { 2.5_f32 } else { 1.5_f32 }, ARR), egui::StrokeKind::Inside);
        let name = format!("{}{}", crate::layout::panel_name(id), if wide { "  ·  2 wide" } else { "" });
        let text = p.layout_no_wrap(name, FontId::proportional(13.0), Color32::from_rgb(200, 230, 250));
        let tag = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 30.0), text.size() + Vec2::new(14.0, 8.0));
        p.rect_filled(tag, 5.0, Color32::from_rgba_unmultiplied(10, 30, 45, 235));
        p.galley(tag.min + Vec2::new(7.0, 4.0), text, Color32::WHITE);
        // the grip, top right: six dots
        let g = Rect::from_min_size(pos2(r.right() - 40.0, r.top() + 8.0), Vec2::new(30.0, 24.0));
        let resp = ui.interact(g, egui::Id::new(("grip", id)), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move. Drop on Hidden to take it off.");
        p.rect_filled(g, 6.0, if resp.hovered() || lifted { ARR } else { Color32::from_rgb(30, 110, 170) });
        for i in 0..3 {
            for j in 0..2 {
                p.circle_filled(pos2(g.left() + 11.0 + j as f32 * 8.0, g.top() + 7.0 + i as f32 * 5.0), 1.8, Color32::WHITE);
            }
        }
        if resp.drag_started() {
            self.arrange.dragging = Some(id.to_string());
        }
    }

    /// Where a dragged panel would land: a column and a position, or Hidden.
    fn drop_spot(&self, at: Pos2) -> Option<crate::layout::Spot> {
        use crate::layout::Spot;
        if self.arrange.shelf.is_some_and(|r| r.contains(at)) {
            return Some(Spot::Hidden);
        }
        let ci = self.arrange.columns.iter().position(|r| at.x >= r.left() - 4.0 && at.x <= r.right() + 4.0)?;
        let before = self.arrange.panels.iter().filter(|(c, _, r)| *c == ci && r.center().y < at.y).count();
        Some(Spot::In(ci, before))
    }

    /// While dragging: the line where it lands and its name under the pointer; on release, the move.
    fn arrange_drop(&mut self, ctx: &egui::Context) {
        let Some(id) = self.arrange.dragging.clone() else { return };
        let at = ctx.pointer_interact_pos();
        let spot = at.and_then(|p| self.drop_spot(p));
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("arrange-drag")));
        if let Some(crate::layout::Spot::In(ci, pos)) = spot {
            let col = self.arrange.columns[ci];
            let mine: Vec<Rect> = self.arrange.panels.iter().filter(|(c, _, _)| *c == ci).map(|(_, _, r)| *r).collect();
            let y = match (pos, mine.get(pos)) {
                (0, Some(r)) => r.top() - 5.0,
                (_, Some(r)) => r.top() - 5.0,
                (_, None) => mine.last().map(|r| r.bottom() + 5.0).unwrap_or(col.top() + 40.0),
            };
            p.rect_filled(Rect::from_min_max(pos2(col.left(), y - 3.0), pos2(col.right(), y + 3.0)), 3.0, Color32::from_rgb(60, 200, 255));
        }
        if let Some(a) = at {
            let text = p.layout_no_wrap(crate::layout::panel_name(&id).to_string(), FontId::proportional(14.0), Color32::WHITE);
            let r = Rect::from_min_size(a + Vec2::new(14.0, 10.0), text.size() + Vec2::new(20.0, 12.0));
            p.rect_filled(r, 6.0, Color32::from_rgb(20, 60, 90));
            p.rect_stroke(r, 6.0, Stroke::new(1.5_f32, ARR), egui::StrokeKind::Inside);
            p.galley(r.min + Vec2::new(10.0, 6.0), text, Color32::WHITE);
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            if let Some(to) = spot {
                let sit = self.arrange.situation;
                let mut a = self.layouts.get(sit);
                a.move_panel(&id, to);
                self.layouts.set(sit, a);
            }
            self.arrange.dragging = None;
        }
        ctx.request_repaint();
    }

    /// Arrange mode's bar, in place of the top bar.
    fn arrange_bar(&mut self, ui: &mut Ui) {
        let sit = self.arrange.situation;
        ui.horizontal(|ui| {
            ui.label(RichText::new("ARRANGE").size(20.0).color(ARR));
            ui.add_space(14.0);
            let name = |s: &str| crate::layout::SITUATIONS.iter().find(|(k, _)| *k == s).map(|(_, n)| *n).unwrap_or("");
            egui::ComboBox::from_id_salt("arrange-situation").selected_text(format!("Layout for: {}", name(sit))).show_ui(ui, |ui| {
                for (k, n) in crate::layout::SITUATIONS {
                    ui.selectable_value(&mut self.arrange.situation, k, *n);
                }
            });
            ui.add_space(8.0);
            let a = self.layouts.get(sit);
            if ui.add_enabled(a.columns.len() < crate::layout::MAX_COLUMNS, egui::Button::new("Add column")).clicked() {
                let mut a = a.clone();
                a.add_column();
                self.layouts.set(sit, a);
            }
            ui.label(RichText::new(format!("{} columns", a.columns.len())).size(12.5).color(DIM));
            ui.add_space(8.0);
            let z = ui.ctx().zoom_factor();
            ui.label(RichText::new("Scale").size(12.5).color(DIM));
            if ui.small_button("−").clicked() {
                ui.ctx().set_zoom_factor(((z - 0.05) * 20.0).round() / 20.0);
            }
            ui.label(RichText::new(format!("{:.0}%", z * 100.0)).size(13.0).strong());
            if ui.small_button("+").clicked() {
                ui.ctx().set_zoom_factor((((z + 0.05) * 20.0).round() / 20.0).min(crate::layout::SCALES.1));
            }
            ui.add_space(8.0);
            if ui.button("Reset to default").on_hover_text("Today's arrangement for this situation").clicked() {
                self.layouts.set(sit, crate::layout::default_for(sit));
            }
            ui.label(RichText::new("Drag a panel by its grip. Drop it on Hidden to take it off.").size(12.0).color(FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pill(ui, "Done", BLUE_TXT, BLUE_LINE).interact(Sense::click()).clicked() {
                    self.arrange.on = false;
                    self.arrange.dragging = None;
                }
            });
        });
        ui.add_space(4.0);
    }

    /// Arrange mode's shelf of hidden panels, along the bottom: drag them back, or drop panels on it.
    fn arrange_shelf(&mut self, ui: &mut Ui) {
        let a = self.layouts.get(self.arrange.situation);
        let r = ui
            .horizontal(|ui| {
                ui.set_min_height(34.0);
                ui.label(RichText::new("HIDDEN").size(12.5).strong().color(DIM));
                if a.hidden.is_empty() {
                    ui.label(RichText::new("Drop a panel here to take it off").size(12.0).color(FAINT));
                }
                for id in &a.hidden {
                    let chip = pill(ui, crate::layout::panel_name(id), TEXT, ARR);
                    let resp = ui.interact(chip.rect, egui::Id::new(("hidden", id)), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag into a column to show it");
                    if resp.drag_started() {
                        self.arrange.dragging = Some(id.clone());
                    }
                }
            })
            .response
            .rect;
        self.arrange.shelf = Some(ui.max_rect().union(r));
    }
}

/// In Arrange mode, a panel that has nothing to show here (no contract, not a mining ship...):
/// a short box with its name, so it can still be moved.
fn placeholder(ui: &mut Ui, id: &str, situation: &str) -> Rect {
    let why = match (id, situation) {
        ("ship", s) if s != "ship" => "Shows in a ship",
        ("turret" | "turret_weapons", s) if s != "turret" => "Shows in a turret",
        ("ride", s) if s != "ride" => "Shows in a ground vehicle or suit",
        _ => "Nothing to show right now",
    };
    ui.scope(|ui| {
        card(ui, |ui| {
            ui.set_min_height(58.0); // room under the text for Arrange mode's name tag
            ui.label(RichText::new(why).size(11.5).color(FAINT));
        })
    })
    .response
    .rect
}


// ------------------------------------------------------------ Star-Panel on a phone or tablet

impl Cockpit {
    /// What the web page shows: the window's live data and what it makes of it.
    fn web_snapshot(&self, live: &Value, data: &Data) -> Value {
        use serde_json::json;
        let connected = b(live, "/connected");
        let (title, sub) = match (data.vehicle, data.actor) {
            (Some(v), _) => {
                let mfr = s(v, "/manufacturer");
                let ty = name(VTYPE, i(v, "/type"));
                (if s(v, "/name").is_empty() { "Vehicle".to_string() } else { s(v, "/name").to_string() }, if mfr.is_empty() { ty.to_string() } else { format!("{mfr} · {ty}") })
            }
            (None, Some(a)) => {
                let places: Vec<&str> = arr(a, "/state/location/hierarchy").iter().map(|p| s(p, "/display_name")).filter(|n| !n.is_empty()).collect();
                (name(LOCOMOTION, i(a, "/state/locomotion")).to_string(), places.iter().rev().take(2).copied().collect::<Vec<_>>().join(" · "))
            }
            _ => ("Star-Panel".into(), String::new()),
        };
        let threat = match self.insights.threat {
            crate::smart::Level::Calm => "calm",
            crate::smart::Level::Amber => "alert",
            crate::smart::Level::Red => "danger",
        };
        let status = if self.insights.landed {
            ["Landed", "ok"]
        } else if self.insights.space {
            ["Space", "violet"]
        } else {
            ["Airborne", "bluet"]
        };
        let mining = crate::resources::category(live).and_then(|(cat, title)| {
            let (place, here) = crate::resources::current_place(live)?;
            let rows: Vec<Value> = crate::resources::get().rows_for(&place, cat).iter().take(14).map(|r| json!([r.item, r.value])).collect();
            Some(json!({ "title": title, "place": crate::resources::place_name(&place), "here": here, "rows": rows }))
        });
        let settings = self.web.settings();
        let buttons: Vec<Value> = settings
            .buttons
            .iter()
            .filter_map(|id| crate::web::button(id))
            .map(|&(id, label, _, press)| {
                let (state, lit) = crate::web::button_state(id, live);
                let press = match press {
                    crate::web::Press::Tap => "tap",
                    crate::web::Press::Hold(_) => "hold",
                    crate::web::Press::Confirm => "confirm",
                };
                json!({ "id": id, "label": label, "state": state, "lit": lit, "press": press })
            })
            .collect();
        let faces = data.vehicle.map(|v| arr(v, "/shields/faces").len()).unwrap_or(0);
        let class = data.vehicle.map(|v| s(v, "/class_name")).unwrap_or("");
        json!({
            // cards whenever the window has them (as the window decides)
            "connected": data.actor.is_some() || data.vehicle.is_some(),
            "telemetry": connected,
            "game_running": has(&self.snap, "/pid"),
            "who": data.actor.map(|a| s(a, "/state/player_name")).unwrap_or(""),
            "title": title,
            "sub": sub,
            "threat": { "level": threat, "reason": self.insights.threat_reason },
            "status": status,
            "ship_class": class,
            "ship_pic": !class.is_empty() && self.web_ship == class,
            "vehicle": data.vehicle,
            "actor": data.actor,
            "perf": crate::smart::perf_block(live),
            "session": { "elapsed": self.session.elapsed(), "earned": self.session.earned(), "per_hour": self.session.per_hour(), "wallet": self.session.wallet },
            "mining": mining,
            "buttons": buttons,
            "actions_on": crate::actions::shared().known().on(),
            "shield_names": crate::shields::map(faces),
        })
    }

    /// Options > Phone and tablet.
    fn web_dialog(&mut self, ctx: &egui::Context) {
        if !self.web_open {
            return;
        }
        let mut open = true;
        let mut st = self.web.settings();
        let before = st.clone();
        egui::Window::new("Phone and tablet").open(&mut open).collapsible(false).resizable(false).default_width(460.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.checkbox(&mut st.on, RichText::new("Open Star-Panel on phones and tablets on my home network").size(13.5));
            ui.label(RichText::new("Off until you turn it on. Only devices you pair with the code below can see anything.").size(11.5).color(DIM));
            if let Some(e) = self.web.error() {
                ui.label(RichText::new(e).size(12.0).color(BAD));
            }
            if st.on && self.web.running() {
                ui.add_space(8.0);
                ui.separator();
                ui.label(RichText::new("On the phone or tablet, open:").size(12.0).color(DIM));
                let addr = crate::web::Web::address().unwrap_or_else(|| format!("http://<this PC's address>:{}", crate::web::PORT));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&addr).size(18.0).strong().color(BLUE_TXT));
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(addr.clone());
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("and enter the code").size(12.0).color(DIM));
                    ui.label(RichText::new(self.web.code()).size(26.0).strong().monospace().color(TEXT));
                    if ui.small_button("New code").on_hover_text("Each code pairs one device").clicked() {
                        self.web.new_code();
                    }
                });
                ui.label(RichText::new("Then on the device: Add to Home Screen, and it opens full-screen like an app. The phone and the PC must be on the same network.").size(11.0).color(FAINT));
                #[cfg(windows)]
                ui.label(RichText::new("Windows may ask whether Star-Panel may use the network: allow it on private networks.").size(11.0).color(WARN));
            }
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("Paired devices").size(12.5).color(DIM));
            if st.devices.is_empty() {
                ui.label(RichText::new("None yet").size(12.0).color(FAINT));
            }
            let mut drop = None;
            for (k, d) in st.devices.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&d.name).size(13.0));
                    let seen = if d.seen > 0 { crate::session::clock(d.seen) } else { String::new() };
                    ui.label(RichText::new(format!("added {} · last seen {seen}", crate::session::clock(d.added))).size(11.0).color(FAINT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Remove").on_hover_text("It must pair again with a new code").clicked() {
                            drop = Some(k);
                        }
                    });
                });
            }
            if let Some(k) = drop {
                st.devices.remove(k);
            }
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new("Buttons on the Controls tab (game actions on)").size(12.5).color(DIM));
            egui::Grid::new("web-buttons").num_columns(3).spacing(Vec2::new(14.0, 4.0)).show(ui, |ui| {
                for (k, (id, label, _, press)) in crate::web::BUTTONS.iter().enumerate() {
                    let mut on = st.buttons.iter().any(|b| b == id);
                    let text = if *press == crate::web::Press::Confirm { format!("{label} (hold)") } else { label.to_string() };
                    if ui.checkbox(&mut on, text).changed() {
                        if on {
                            st.buttons.push(id.to_string());
                        } else {
                            st.buttons.retain(|b| b != id);
                        }
                    }
                    if k % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        });
        if st != before {
            self.web.set_settings(st);
        }
        self.web_open = open;
    }
}
