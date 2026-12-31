//! OpenDeck / Stream Deck plugin mode.
//!
//! OpenDeck starts the program as `star-panel -port P -pluginUUID U -registerEvent E -info J`.
//! It then reads the game's local telemetry (same reader as the window) and draws each key
//! as a small picture: vitals, fuel, landing gear, warning lights and the link state.
//! Display only: pressing a key sends nothing to the game.

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::RgbaImage;
use serde_json::{json, Value};
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

use crate::autoprofile::{self, AutoProfile, Situation};
use crate::keyface::Face;
use crate::keys::{self, Bindings, KeySink, Keyboard};
use crate::strip;
use crate::mfd::{Icons, Look};
use crate::{telemetry, Monitor};

const PREFIX: &str = "com.scforge.netmon.";

// palette (matches the window)
struct Args {
    port: u16,
    uuid: String,
    register: String,
}

fn parse(args: &[String]) -> Option<Args> {
    let get = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    Some(Args { port: get("-port")?.parse().ok()?, uuid: get("-pluginUUID")?, register: get("-registerEvent")? })
}

/// True when OpenDeck launched us (it always passes -registerEvent).
pub fn launched_by_opendeck() -> bool {
    std::env::args().any(|a| a == "-registerEvent")
}

struct Key {
    action: String, // e.g. "vital"
    which: String,  // setting chosen in the key's settings page
    style: String,  // Performance keys: "graph" (default) or "gauge"; pressing the key swaps them
    look: String,   // this key's own deck style ("" = the deck's, see deckstyle.rs)
    device: String, // the deck it's on
    last: Option<u64>,
    drawn_at: Option<Instant>, // Performance keys redraw at most 4 times a second
}

/// A dial on a Stream Deck + / + XL: a key-sending Ship dial or a Readout dial (touch strip only).
struct Dial {
    readout: bool,
    which: String,
    look: String,
    page: usize,                  // Readout dial: which readout of its group
    step: i32,                    // Ship dial: ticks of the current turn (shown on the strip)
    step_at: Option<Instant>,     // when the last tick came
    last: Option<u64>,            // hash of the strip picture last sent
}

/// How long the last step stays on the strip after the dial stops.
const STEP_SHOW: Duration = Duration::from_millis(1500);

impl Dial {
    fn seg(&self, src: strip::Src, bindings: &mut Bindings, game: &crate::actions::GameActions) -> strip::Seg {
        if self.readout {
            let list = strip::readouts(&self.which);
            let i = self.page % list.len();
            return strip::readout_seg(list[i], src, (i + 1, list.len()));
        }
        let f = strip::dial_func(&self.which);
        let mut bound = |a: &str| bindings.combo(a).is_some();
        // turning is always keys (the game drops a second trigger within 200 ms); the press may be
        // the game's own action
        let bound = strip::Bound { left: bound(f.left), right: bound(f.right), press: f.press.is_some_and(|a| game.offers(a).is_some() || bound(a)) };
        let step = self.step_at.filter(|t| t.elapsed() < STEP_SHOW).map(|_| self.step);
        strip::func_seg(&self.which, src, step, bound)
    }

    /// The keys one click of the dial taps.
    fn click(&self, right: bool, bindings: &mut Bindings) -> Option<Vec<u16>> {
        let f = strip::dial_func(&self.which);
        if right {
            return bindings.combo(f.right);
        }
        bindings.combo(f.left).or_else(|| bindings.combo(f.instead?.0))
    }
}

/// What a Power key toggles: (setting, title, game action, power-state field).
const POWER_KEYS: &[(&str, &str, &str, &str)] = &[
    ("ship", "SHIP POWER", "v_power_toggle", "powerplants"),
    ("engines", "ENGINES", "v_power_toggle_thrusters", "engines"),
    ("shields", "SHIELDS", "v_power_toggle_shields", "shield_generators"),
    ("weapons", "WEAPONS", "v_power_toggle_weapons", "weapons"),
];

/// How a ship function key shows the game's state.
#[derive(Clone, Copy)]
enum Show {
    OnOff(&'static str),                // bool at this path under vehicle state
    Assist(&'static str),               // IFCS Availability {enabled, active}
    Deploy(&'static str),               // gear / VTOL deployment state
    Doors,                              // open / closed
    Locks,                              // locked / unlocked
    Weapons(&'static str),              // weapons settings bool
    Count(i64),                         // countermeasures left of this type (1 decoy, 2 noise)
    Ready,                              // flight ready: amber with only the power plant on, lit with the engines too
    Mode(i64),                          // operator mode (5.0)
    Master,                             // master mode NAV / SCM (5.0)
    Tap,                                // a one-shot action: no state to show
    Face(&'static str),                 // a shield face: its live level (face map in shields.rs)
    OnFoot,                             // on-foot function: ready when on foot or in EVA
    Boost,                              // ground boost: amber while the BOOST light is lit
    Quantum,                            // quantum drive: amber aligning, green in travel
}

/// Ship function keys: (setting, title, game action, how the state is shown).
const SHIP_FUNCS: &[(&str, &str, &str, Show)] = &[
    ("gear", "GEAR", "v_toggle_landing_system", Show::Deploy("/flight/state/gear")),
    ("vtol", "VTOL", "v_vtol_toggle", Show::Deploy("/flight/state/vtol")),
    ("config", "CONFIG", "v_transform_cycle", Show::Deploy("/flight/state/transformation")),
    ("lights", "LIGHTS", "v_lights", Show::OnOff("/lights_enabled")),
    ("doors", "DOORS", "v_toggle_all_doors", Show::Doors),
    ("doorlocks", "DOOR LOCKS", "v_toggle_all_doorlocks", Show::Locks),
    ("coupled", "COUPLED", "v_ifcs_vector_decoupling_toggle", Show::Assist("ifcs_coupled")),
    ("limiter", "LIMITER", "v_ifcs_speed_limiter_toggle", Show::Assist("ifcs_speed_limiter")),
    ("prox", "PROX ASSIST", "v_ifcs_proximity_assist_toggle", Show::Assist("ifcs_proximity_assist")),
    ("esp", "ESP", "v_ifcs_toggle_esp", Show::Assist("ifcs_esp")),
    ("lightamp", "LIGHT AMP", "v_light_amplification_toggle", Show::OnOff("/flight/settings/flight_light_amplification")),
    ("gimbals", "GIMBALS", "v_weapon_gimbals_state_toggle", Show::Weapons("gimbals_locked")),
    ("staggered", "STAGGERED", "v_weapon_staggered_fire_toggle", Show::Weapons("staggered_fire")),
    ("decoy", "DECOY", "v_weapon_countermeasure_decoy_launch", Show::Count(1)),
    ("noise", "NOISE", "v_weapon_countermeasure_noise_launch", Show::Count(2)),
    ("decoyup", "DECOY BURST +", "v_weapon_countermeasure_decoy_burst_increase", Show::Count(1)),
    ("decoydown", "DECOY BURST −", "v_weapon_countermeasure_decoy_burst_decrease", Show::Count(1)),
    // (the game's own Flight Ready where the ship is off; without a key for it, the power, then the engines:
    // see ready_press)
    ("flightready", "FLIGHT READY", "v_power_toggle", Show::Ready),
    ("scan", "SCAN MODE", "v_toggle_scan_mode", Show::Mode(6)),
    ("cruise", "CRUISE", "v_ifcs_throttle_swap_mode", Show::Assist("ifcs_cruise_mode")),
    ("starmap", "MAP", "v_starmap", Show::Tap),
    // notifications (invites, party and mission shares): answer the one on screen
    ("accept", "ACCEPT", "notification_accept", Show::Tap),
    ("reject", "REJECT", "notification_decline", Show::Tap),
    ("greset", "G RESET", "v_ifcs_reset_gmeter_max", Show::Tap),
    ("master", "MASTER MODE", "v_master_mode_cycle_long", Show::Master),
    ("atc", "REQUEST LANDING", "v_atc_request", Show::Tap),
    ("autoland", "AUTOLAND", "v_autoland", Show::Tap),
    ("dock", "REQUEST DOCKING", "v_toggle_docking_request", Show::Tap),
    ("portlocks", "PORT LOCKS", "v_toggle_all_portlocks", Show::Tap),
    ("engup", "ENGINES +", "v_engineering_assignment_engine_increase", Show::Tap),
    ("engdown", "ENGINES −", "v_engineering_assignment_engine_decrease", Show::Tap),
    ("shdup", "SHIELDS +", "v_engineering_assignment_shields_increase", Show::Tap),
    ("shddown", "SHIELDS −", "v_engineering_assignment_shields_decrease", Show::Tap),
    ("wpnup", "WEAPONS +", "v_engineering_assignment_weapons_increase", Show::Tap),
    ("wpndown", "WEAPONS −", "v_engineering_assignment_weapons_decrease", Show::Tap),
    ("pwrreset", "RESET POWER", "v_engineering_assignment_reset", Show::Tap),
    ("throttleup", "THROTTLE +", "v_power_throttle_up", Show::Tap),
    ("throttledown", "THROTTLE −", "v_power_throttle_down", Show::Tap),
    ("ping", "RADAR PING", "v_invoke_ping", Show::Tap),
    ("unlock", "UNLOCK TARGET", "v_target_unlock", Show::Tap),
    ("hail", "HAIL", "v_target_hail", Show::Tap),
    ("panic", "DECOY PANIC", "v_weapon_countermeasure_decoy_launch_panic", Show::Count(1)),
    ("attackers", "CYCLE ATTACKERS", "v_target_cycle_attacker_fwd", Show::Tap),
    ("subtarget", "SUB-TARGET", "v_target_cycle_subitem_fwd", Show::Tap),
    ("mslup", "MISSILES +", "v_weapon_increase_max_missiles", Show::Tap),
    // targeting, weapons and missiles (added 2026-12-09)
    ("hostiles", "HOSTILES", "v_target_cycle_hostile_fwd", Show::Tap),
    ("hostilenear", "NEAREST HOSTILE", "v_target_cycle_hostile_reset", Show::Tap),
    ("friendlies", "FRIENDLIES", "v_target_cycle_friendly_fwd", Show::Tap),
    ("reticle", "RETICLE LOCK", "v_target_under_reticle", Show::Tap),
    ("pin1", "PIN 1", "v_target_toggle_lock_index_1", Show::Tap),
    ("pin2", "PIN 2", "v_target_toggle_lock_index_2", Show::Tap),
    ("pin3", "PIN 3", "v_target_toggle_lock_index_3", Show::Tap),
    ("unpinall", "CLEAR PINS", "v_target_remove_all_pins", Show::Tap),
    ("subreset", "MAIN TARGET", "v_target_cycle_subitem_reset", Show::Tap),
    ("lookahead", "LOOK AHEAD", "v_look_ahead_enable", Show::Tap),
    ("piplag", "LEAD / LAG", "v_weapon_pip_toggle_lead_lag", Show::Weapons("use_lag_pips")),
    ("pipsingle", "PIP PER GUN", "v_weapon_pip_combination_type_toggle", Show::Weapons("use_single_pips")),
    ("preclines", "PRECISION", "v_weapon_pip_prec_line_toggle", Show::Weapons("precision_lines")),
    ("pipfade", "PIP FADE", "v_weapon_pip_fade_toggle", Show::Weapons("use_fading_pips")),
    ("magnify", "MAGNIFY", "v_weapon_ui_scale_toggle", Show::Weapons("magnified_ui")),
    ("convup", "CONVERGE +", "v_weapon_convergence_distance_rel_increase", Show::Tap),
    ("convdown", "CONVERGE −", "v_weapon_convergence_distance_rel_decrease", Show::Tap),
    ("emp", "EMP", "v_weapon_preset_emp", Show::Tap),
    ("qedjam", "QED JAMMER", "v_weapon_preset_qid_jammer", Show::Tap),
    ("qedsnare", "QED SNARE", "v_weapon_preset_qid_pulse", Show::Tap),
    ("missilemode", "MISSILE MODE", "v_toggle_missile_mode", Show::Mode(5)),
    ("gunsmode", "GUNS MODE", "v_toggle_guns_mode", Show::Mode(3)),
    ("mslnext", "NEXT MISSILE", "v_weapon_cycle_missile_fwd", Show::Tap),
    ("mslreset", "RESET MISSILES", "v_weapon_reset_max_missiles", Show::Tap),
    ("bombimpact", "BOMB IMPACT", "v_weapon_bombing_toggle_desired_impact_point", Show::Tap),
    ("bombrangeup", "BOMB RANGE +", "v_weapon_bombing_hud_range_increase", Show::Tap),
    ("bombrangedown", "BOMB RANGE −", "v_weapon_bombing_hud_range_decrease", Show::Tap),
    ("bombrangereset", "BOMB RANGE RESET", "v_weapon_bombing_hud_range_reset", Show::Tap),
    ("msldown", "MISSILES −", "v_weapon_decrease_max_missiles", Show::Tap),
    ("shfront", "SHIELD FRONT", "v_shield_raise_level_forward", Show::Face("front")),
    ("shback", "SHIELD BACK", "v_shield_raise_level_back", Show::Face("back")),
    ("shleft", "SHIELD LEFT", "v_shield_raise_level_left", Show::Face("left")),
    ("shright", "SHIELD RIGHT", "v_shield_raise_level_right", Show::Face("right")),
    ("shtop", "SHIELD TOP", "v_shield_raise_level_up", Show::Face("top")),
    ("shbottom", "SHIELD BOTTOM", "v_shield_raise_level_down", Show::Face("bottom")),
    ("shreset", "SHIELD RESET", "v_shield_reset_level", Show::Tap),
    ("group1", "GUN GROUP 1", "v_weapon_preset_guns0", Show::Tap),
    ("group2", "GUN GROUP 2", "v_weapon_preset_guns1", Show::Tap),
    ("group3", "GUN GROUP 3", "v_weapon_preset_guns2", Show::Tap),
    ("group4", "GUN GROUP 4", "v_weapon_preset_guns3", Show::Tap),
    ("miningmode", "MINING MODE", "v_toggle_mining_mode", Show::Mode(7)),
    ("laserswitch", "SWITCH LASER", "v_toggle_mining_laser_type", Show::Tap),
    ("laserup", "LASER +", "v_increase_mining_throttle", Show::Tap),
    ("laserdown", "LASER −", "v_decrease_mining_throttle", Show::Tap),
    ("module1", "MODULE 1", "v_mining_use_consumable1", Show::Tap),
    ("module2", "MODULE 2", "v_mining_use_consumable2", Show::Tap),
    ("module3", "MODULE 3", "v_mining_use_consumable3", Show::Tap),
    ("beamhilo", "BEAM HI/LO", "v_mining_use_permanent_modifier", Show::Tap),
    ("jettison", "JETTISON", "v_jettison_volatile_cargo", Show::Tap),
    ("salvagemode", "SALVAGE MODE", "v_toggle_salvage_mode", Show::Mode(11)),
    ("firel", "FIRE LEFT", "v_salvage_toggle_fire_left", Show::Tap),
    ("firer", "FIRE RIGHT", "v_salvage_toggle_fire_right", Show::Tap),
    ("fracture", "FRACTURE", "v_salvage_toggle_fire_fracture", Show::Tap),
    ("disint", "DISINTEGRATE", "v_salvage_toggle_fire_disintegrate", Show::Tap),
    ("focusall", "FOCUS ALL", "v_salvage_focus_all_heads", Show::Tap),
    ("focusl", "FOCUS LEFT", "v_salvage_focus_left", Show::Tap),
    ("focusr", "FOCUS RIGHT", "v_salvage_focus_right", Show::Tap),
    ("sgimbal", "SALV GIMBAL", "v_salvage_toggle_gimbal_mode", Show::Tap),
    ("sgimreset", "GIMBAL RESET", "v_salvage_reset_gimbal", Show::Tap),
    ("spacingup", "SPACING +", "v_salvage_increase_beam_spacing", Show::Tap),
    ("spacingdown", "SPACING −", "v_salvage_decrease_beam_spacing", Show::Tap),
    ("modl", "MODIFIER L", "v_salvage_cycle_modifiers_left", Show::Tap),
    ("modr", "MODIFIER R", "v_salvage_cycle_modifiers_right", Show::Tap),
    ("tracup", "TRACTOR +", "tractor_beam_vehicle_increase_distance", Show::Tap),
    ("tracdown", "TRACTOR −", "tractor_beam_vehicle_decrease_distance", Show::Tap),
    ("tracdetach", "DETACH", "tractor_beam_detach", Show::Tap),
    ("gyro", "GYRO", "turret_gyromode", Show::Tap),
    ("recenter", "RECENTER", "turret_recenter", Show::Tap),
    ("tposition", "POSITION", "turret_change_position", Show::Tap),
    ("tnext", "NEXT TURRET", "turret_remote_cycle_next", Show::Tap),
    ("tprev", "PREV TURRET", "turret_remote_cycle_prev", Show::Tap),
    ("texit", "EXIT TURRET", "turret_remote_exit", Show::Tap),
    ("tmouse", "MOUSE MODE", "turret_mouse_mode_cycle", Show::Tap),
    ("tesp", "TURRET ESP", "turret_esp_toggle", Show::Tap),
    ("tlimiter", "TURRET LIMITER", "turret_limiter_toggle", Show::Tap),
    ("tlimup", "LIMITER +", "turret_limiter_rel_increase", Show::Tap),
    ("tlimdown", "LIMITER −", "turret_limiter_rel_decrease", Show::Tap),
    // ground vehicles
    ("horn", "HORN", "v_horn", Show::Tap),
    ("brake", "BRAKE", "v_brake", Show::Tap),
    ("gboost", "BOOST", "v_boost", Show::Boost),
    ("autobrake", "AUTO BRAKE", "v_mgv_switch_brake_on_idle", Show::Tap),
    ("lockrot", "LOCK PITCH / YAW", "v_lock_rotation", Show::Tap),
    ("camera", "CAMERA", "v_view_cycle_fwd", Show::Tap),
    ("freelook", "FREELOOK", "v_view_freelook_mode", Show::Tap),
    ("zoomin", "ZOOM +", "v_view_zoom_in", Show::Tap),
    ("zoomout", "ZOOM −", "v_view_zoom_out", Show::Tap),
    ("lookbehind", "LOOK BEHIND", "v_view_look_behind", Show::Tap),
    // the game's own actions (5.0): most have no keyboard key by default (Options > Game actions)
    ("quantum", "QUANTUM", "v_toggle_qdrive_engagement", Show::Quantum),
    ("qtmode", "QT MODE", "v_set_quantum_mode", Show::Mode(8)),
    ("flightmode", "FLIGHT MODE", "v_set_flight_mode", Show::Mode(2)),
    ("refuelmode", "REFUEL MODE", "v_set_refuel_mode", Show::Mode(9)),
    ("modenext", "MODE +", "v_operator_mode_cycle_forward", Show::Tap),
    ("modeprev", "MODE −", "v_operator_mode_cycle_back", Show::Tap),
    ("gsafe", "G-SAFE", "v_ifcs_toggle_gforce_safety", Show::Assist("ifcs_g_safe")),
    ("scannow", "SCAN", "v_scanning_trigger_scan", Show::Tap),
    ("scanfocusup", "SCAN FOCUS +", "v_inc_scan_focus_level", Show::Tap),
    ("scanfocusdown", "SCAN FOCUS −", "v_dec_scan_focus_level", Show::Tap),
    ("loadarea", "LOADING AREA", "v_atc_loading_area_request", Show::Tap),
    ("turret1", "TURRET 1", "v_enter_remote_turret_1", Show::Tap),
    ("turret2", "TURRET 2", "v_enter_remote_turret_2", Show::Tap),
    ("turret3", "TURRET 3", "v_enter_remote_turret_3", Show::Tap),
    ("beamaxis", "BEAM AXIS", "v_salvage_toggle_beam_spacing_axis", Show::Tap),
    ("headrecenter", "HEAD RECENTER", "headtrack_recenter_device", Show::Tap),
];

/// A grouped action and its setting -> the single key it stands for (action, which).
fn resolve(action: &str, which: &str) -> (String, String) {
    let w = which.to_string();
    match action {
        "ship" if which.starts_with("pwr_") => ("power".into(), which.trim_start_matches("pwr_").into()),
        "status" => match which {
            "hydrogen" | "quantum" => ("fuel".into(), w),
            "" => ("fuel".into(), "hydrogen".into()),
            _ => ("warning".into(), w),
        },
        "character" => match which {
            "outside" | "radiation" | "air" | "gravity" | "pressure" => ("environment".into(), w),
            "" => ("vital".into(), "health".into()),
            _ => ("vital".into(), w),
        },
        // (a Game info key still set to Resources, now removed, shows Location)
        "info" => (match which { "" => "threat".into(), "resources" => "location".into(), _ => w }, String::new()),
        "connection" => match which {
            "" | "link" => ("link".into(), String::new()),
            _ => ("perf".into(), w),
        },
        _ => (action.to_string(), w),
    }
}

fn ship_func(which: &str) -> &'static (&'static str, &'static str, &'static str, Show) {
    SHIP_FUNCS.iter().find(|f| f.0 == which).unwrap_or(&SHIP_FUNCS[0])
}

/// On-foot function keys (setting, title, game action, state). The game reports no on-foot
/// toggle states (flashlight, helmet, stance), so these show ready when you're on foot or in EVA.
/// Groups follow pi/foot.html. Respawn and force-respawn are left out on purpose.
const FOOT_FUNCS: &[(&str, &str, &str, Show)] = &[
    // general
    ("mobiglas", "MOBIGLAS", "mobiglas", Show::OnFoot),
    ("map", "MAP", "v_starmap", Show::OnFoot),
    ("inventory", "INVENTORY", "pc_pit_inventory", Show::OnFoot),
    ("flashlight", "FLASHLIGHT", "toggle_flashlight", Show::OnFoot),
    ("helmet", "HELMET", "toggleAttachHelmet", Show::OnFoot), // from the armour's attach point: no carrying it first
    ("visorwipe", "VISOR WIPE", "visor_wipe", Show::OnFoot),
    ("thirdperson", "3RD PERSON", "thirdperson", Show::OnFoot),
    ("pit", "PIT MENU", "pc_personal_thought", Show::OnFoot),
    ("interact", "INTERACT", "pc_interaction_mode", Show::OnFoot),
    ("emotes", "EMOTES", "pc_pit_emotes", Show::OnFoot),
    ("recall", "RECALL VEHICLE", "ship_recall", Show::OnFoot),
    ("corpse", "CLEAR MARKER", "dismiss_corpse_marker", Show::OnFoot),
    // stance
    ("crouch", "CROUCH", "crouch", Show::OnFoot),
    ("prone", "PRONE", "prone", Show::OnFoot),
    ("walk", "WALK", "walk", Show::OnFoot),
    // weapons
    ("primary", "PRIMARY", "select_primary_pit", Show::OnFoot),
    ("secondary", "SECONDARY", "select_secondary_pit", Show::OnFoot),
    ("sidearm", "SIDEARM", "select_sidearm_pit", Show::OnFoot),
    ("melee", "MELEE", "select_meleeweapon_pit", Show::OnFoot),
    ("gadget", "GADGET", "select_gadget_pit", Show::OnFoot),
    ("unarmed", "UNARMED", "selectUnarmedCombat", Show::OnFoot),
    ("reload", "RELOAD", "reload", Show::OnFoot),
    ("holster", "HOLSTER", "holster", Show::OnFoot),
    ("firemode", "FIRE MODE", "weapon_change_firemode", Show::OnFoot),
    ("lower", "LOWER WEAPON", "toggle_lowered", Show::OnFoot),
    ("underbarrel", "UNDERBARREL", "weapon_auxiliary_action", Show::OnFoot),
    ("customize", "CUSTOMIZE", "customize", Show::OnFoot),
    ("zeroup", "ZEROING +", "weapon_zeroing_increase", Show::OnFoot),
    ("zerodown", "ZEROING −", "weapon_zeroing_decrease", Show::OnFoot),
    ("repool", "REPOOL AMMO", "ammoRepool", Show::OnFoot),
    ("nextweapon", "NEXT WEAPON", "nextweapon", Show::OnFoot),
    ("prevweapon", "PREV WEAPON", "prevweapon", Show::OnFoot),
    ("inspect", "INSPECT", "inspect", Show::OnFoot),
    ("drop", "DROP ITEM", "drop", Show::OnFoot),
    // quick select (hold the key for the radial menu)
    ("grenades", "THROWABLES", "pc_qs_grenades", Show::OnFoot),
    ("consumables", "CONSUMABLES", "pc_qs_consumables", Show::OnFoot),
    // medical
    ("rescue", "REQUEST RESCUE", "downedRevivalRequest", Show::OnFoot),
    // notifications (invites, party and mission shares)
    ("accept", "ACCEPT", "notification_accept", Show::OnFoot),
    ("reject", "REJECT", "notification_decline", Show::OnFoot),
];

/// Every game action Star-Panel can press: (action, its name), for choosing one.
pub(crate) fn actions() -> Vec<(&'static str, String)> {
    let plain = |s: &str| {
        let s = s.to_lowercase();
        s[..1].to_uppercase() + &s[1..]
    };
    let mut all: Vec<(&'static str, String)> = POWER_KEYS.iter().map(|p| (p.2, if p.0 == "ship" { "Ship power".into() } else { format!("Power: {}", p.0) })).collect();
    all.extend(SHIP_FUNCS.iter().map(|f| (f.2, plain(f.1))));
    all.extend(FOOT_FUNCS.iter().map(|f| (f.2, format!("On foot: {}", f.1.to_lowercase()))));
    // the ones without a key of their own, by the game's name
    all.extend(keys::DEFAULTS.iter().map(|(a, _)| (*a, plain(&a.trim_start_matches("v_").replace('_', " ")))));
    let mut seen = std::collections::HashSet::new();
    all.retain(|(a, _)| seen.insert(*a));
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}

/// Is this a real Ship function / On-foot function setting? (the lookups fall back otherwise)
#[cfg(test)]
pub(crate) fn func_known(action: &str, which: &str) -> bool {
    if action == "foot" { FOOT_FUNCS.iter().any(|f| f.0 == which) } else { which.starts_with("pwr_") || SHIP_FUNCS.iter().any(|f| f.0 == which) }
}

/// Every keycap file the Ship and On-foot functions can show.
#[cfg(test)]
pub(crate) fn all_icons() -> Vec<String> {
    let states = ["gear_up", "gear_down", "gear_deploying", "gear_retracting", "landing", "vtol_on", "vtol_off", "vtol_deploying", "vtol_retracting", "doors_open", "doors_closed", "locks_locked", "locks_unlocked", "gimbals_locked", "power", "engines", "shields", "weapons"];
    SHIP_FUNCS.iter().map(|f| ship_icon(f.0).to_string()).chain(FOOT_FUNCS.iter().map(|f| foot_icon(f.0))).chain(states.map(String::from)).collect()
}

/// The keycap file of an on-foot function: f_<setting>, except accept / reject, which share
/// the ship keys' keycaps.
fn foot_icon(which: &str) -> String {
    if matches!(which, "accept" | "reject") { which.to_string() } else { format!("f_{which}") }
}

fn foot_func(which: &str) -> &'static (&'static str, &'static str, &'static str, Show) {
    FOOT_FUNCS.iter().find(|f| f.0 == which).unwrap_or(&FOOT_FUNCS[0])
}

/// A Ship or On-foot function entry, by the key's action.
fn func(action: &str, which: &str) -> &'static (&'static str, &'static str, &'static str, Show) {
    if action == "foot" { foot_func(which) } else { ship_func(which) }
}

fn power_key(which: &str) -> &'static (&'static str, &'static str, &'static str, &'static str) {
    POWER_KEYS.iter().find(|p| p.0 == which).unwrap_or(&POWER_KEYS[0])
}

/// Key presses: the virtual keyboard (opened on first use) and the game's bindings, and the game's
/// own actions where it offers them (5.0, with Game Telemetry Actions on).
struct Input {
    keyboard: Option<Box<dyn KeySink>>,
    bindings: Bindings,
    /// game keys currently held down, per deck key: (codes, when pressed)
    held: HashMap<String, (Vec<u16>, Instant)>,
    /// dial clicks waiting to be tapped: (dial, direction, codes), sent one after another
    taps: std::collections::VecDeque<(String, i32, Vec<u16>)>,
    /// the tap being pressed now, and when the next may start
    tap_down: Option<(Vec<u16>, Instant)>,
    tap_next: Option<Instant>,
    /// to the voice control window
    /// how far the ship is started. None while the game doesn't say
    startup: Option<Startup>,
    /// the last toggle Flight ready pressed: the game reports the change a moment later
    ready_pressed: Option<(&'static str, Instant)>,
    /// Flight ready turned the power on (deck key, when): the engines are still to start
    engines_next: Option<(String, Instant)>,
    voice: crate::voice::Link,
    voice_state: Value,
    /// to the window, for reading the refinery terminal
    reader: crate::read_link::Link,
    reader_state: Value,
    /// keys held for a set time (a screen tap that means "hold"): released at the instant given
    hold_until: HashMap<String, Instant>,
    /// the game's own actions (5.0), used in place of a key where the game offers one
    actions: crate::actions::GameActions,
    /// holdable game actions waiting for their deck key to come up: ctx -> (action, pressed at)
    charging: HashMap<String, (String, Instant)>,
}

/// How far a ship is started, as the game reports it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Startup {
    Off,
    /// off, as a called ship stands on its pad (telemetry.rs, settle_power)
    Standby,
    /// the power plant runs, the engines don't: a ship left running is like this when you sit down
    Plant,
    Ready,
}

/// From the vehicle's state; None when it has no power data.
fn startup_of(v: &Value) -> Option<Startup> {
    if !b(v, "/power/powerplants") {
        return has(v, "/power").then_some(if b(v, "/power/standby") { Startup::Standby } else { Startup::Off });
    }
    // the engines' warning light leaves "off" (2) when they start, two seconds before the power data
    // says so (MOLE, 2026-12-28). What isn't a ship (type 1) may never report engines
    let ship = !matches!(i(v, "/type"), 2..);
    let engines = b(v, "/power/engines") || !matches!(i(v, "/annunciators/thr"), 0 | 2);
    Some(if engines || !ship { Startup::Ready } else { Startup::Plant })
}

pub(crate) fn startup(live: &Value) -> Option<Startup> {
    let v = live.pointer("/sections/vehicle").filter(|s| s["stale"].as_bool() == Some(false))?;
    startup_of(v.pointer("/data/state")?)
}

/// What a Flight ready press does.
#[derive(Debug, PartialEq)]
enum Ready {
    /// one of the game's own "set on" actions, which can't turn anything off
    Set(&'static str),
    /// one key for on and off: only pressed when the game says it's off
    Toggle(&'static str),
    AlreadyOn,
    Unsure,
}

/// `own` = the game's own Flight Ready can be pressed.
fn ready_press(now: Option<Startup>, own: bool, offered: impl Fn(&str) -> bool) -> Ready {
    let step = |set, toggle| if offered(set) { Ready::Set(set) } else { Ready::Toggle(toggle) };
    match now {
        Some(Startup::Off | Startup::Standby) if own => Ready::Toggle(FLIGHT_READY),
        Some(Startup::Off) => step("v_power_set_on", "v_power_toggle"),
        // the plant already counts as on there, so "set on" may do nothing; one toggle starts it
        Some(Startup::Standby) => Ready::Toggle("v_power_toggle"),
        Some(Startup::Plant) => step("v_power_set_thrusters_on", "v_power_toggle_thrusters"),
        Some(Startup::Ready) => Ready::AlreadyOn,
        None if offered("v_power_set_on") => Ready::Set("v_power_set_on"),
        None => Ready::Unsure,
    }
}

/// The game takes a few seconds to report a change: the same toggle again before that would undo it.
const READY_AGAIN: Duration = Duration::from_secs(5);
/// The game's own Flight Ready: one tap for the power and the engines. It did nothing in 4.10; it works in
/// 5.0. Whether a tap on a running ship would switch it off isn't known, so it's only for one that's off.
pub(crate) const FLIGHT_READY: &str = "v_flightready";

/// Was this pressed so lately that `next` could undo it? The game's own Flight Ready starts the engines
/// a while after the power, so their switch is left alone longer.
pub(crate) fn too_soon(last: &str, at: Instant, next: &str) -> bool {
    last == next && at.elapsed() < READY_AGAIN || last == FLIGHT_READY && at.elapsed() < ENGINES_FOLLOW
}

/// Without a key for it, Flight ready turns the power on, and starts the engines too if the ship reports its power on within this long.
pub(crate) const ENGINES_FOLLOW: Duration = Duration::from_secs(10);

/// A Voice control key: "talk" (held while you speak) or "listen" (the microphone on / off). `v` =
/// what the voice window answers, null while it isn't open.
fn voice_face(which: &str, v: &Value) -> Face {
    let tile = |word: &str, lit, quiet| Face::Tile { name: if which == "listen" { "VOICE" } else { "TALK" }.into(), word: word.into(), lit, quiet };
    if v.is_null() {
        return tile("CLOSED", None, None);
    }
    if !b(v, "/ready") {
        return tile("LOADING", None, NOTE);
    }
    if let Some(what) = v.pointer("/last/what").and_then(Value::as_str) {
        let (sub, c) = match v.pointer("/last/how").and_then(Value::as_str) {
            Some("ask") => ("confirm?", NOTE),
            Some("no") => ("no key", ALERT),
            _ if b(v, "/press") => ("done", GOOD),
            _ => ("trial: no key", GOOD),
        };
        return readout("VOICE", what.into(), "", sub.into(), c, c);
    }
    match (b(v, "/awake"), which, b(v, "/listen")) {
        (true, ..) => tile("SPEAK", GOOD, None),
        (_, "listen", true) => tile("ON", None, GOOD),
        (_, "listen", false) => tile("OFF", None, ALERT),
        _ => tile("HOLD", None, GOOD),
    }
}

/// The Read terminal key. `v` = what the window answers, null while it isn't open.
fn read_face(v: &Value) -> Face {
    let tile = |word: &str, lit, quiet| Face::Tile { name: "TERMINAL".into(), word: word.into(), lit, quiet };
    let what = v["what"].as_str().unwrap_or("").to_uppercase();
    match v["state"].as_str() {
        None => tile("CLOSED", None, None),
        Some("busy") => tile("READING", NOTE, None),
        Some("choose") => readout("TERMINAL", "CHOOSE".into(), "", "the window".into(), NOTE, NOTE),
        Some("done") => readout("TERMINAL", what, "", "read".into(), GOOD, GOOD),
        Some("check") => readout("TERMINAL", what, "", "check it".into(), NOTE, NOTE),
        Some("no") => readout("TERMINAL", "NONE".into(), "", "not read".into(), ALERT, ALERT),
        _ => tile("READ", None, GOOD),
    }
}

/// Voice line confirming a deck key press, by game action.
fn press_line(game_action: &str) -> Option<&'static str> {
    match game_action {
        "v_atc_request" => Some("clearance_requested"),
        "v_transform_cycle" => Some("changing_configuration"),
        _ => None,
    }
}

/// A dial click is a tap held MIN_PRESS, then this gap before the next.
const TAP_GAP: Duration = Duration::from_millis(30);
/// At most this many clicks wait: a fast spin can't run on after you stop.
const TAP_CAP: usize = 12;

/// The game reads a press shorter than this as nothing, so a quick tap is held at least this long.
const MIN_PRESS: Duration = Duration::from_millis(40);
/// Safety net: a game key is never held longer than this, even if OpenDeck never sends key-up.
const MAX_HOLD: Duration = Duration::from_secs(10);

impl Input {
    /// No way to do this game action: no key bound, and not one the game offers.
    fn unbound(&mut self, action: &str) -> bool {
        self.actions.offers(action).is_none() && self.bindings.keyboard(action).is_none()
    }

    /// Deck key pressed for a game action: the game's own action where it offers it, else its key,
    /// held down until the deck key comes back up.
    fn press(&mut self, ctx: &str, action: &str) -> bool {
        self.up(ctx); // never stack two presses for one deck key
        match self.actions.offers(action) {
            // a holdable one goes when the deck key comes up, held as long as the deck key was
            Some(true) => {
                self.charging.insert(ctx.to_string(), (action.to_string(), Instant::now()));
                true
            }
            Some(false) if self.actions.trigger(ctx, action, None) => true,
            _ => match self.bindings.combo(action) {
                Some(codes) => self.down(ctx, codes),
                None => false,
            },
        }
    }

    /// The Flight ready key goes down: the power on, and the engines once the ship reports it
    /// (engines_follow). Some(true) = pressed, Some(false) = nothing to do, None = can't tell, or no
    /// key for it.
    fn flight_ready(&mut self, ctx: &str) -> Option<bool> {
        let off = matches!(self.startup, Some(Startup::Off | Startup::Standby));
        let done = self.ready_step(ctx);
        if off && done == Some(true) && self.ready_pressed.is_none_or(|(a, _)| a != FLIGHT_READY) {
            self.engines_next = Some((ctx.to_string(), Instant::now()));
        }
        done
    }

    /// After a Flight ready press turned the power on: start the engines, once, when the ship reports
    /// its power. Dropped when they already run, you leave the ship, or it takes too long.
    fn engines_follow(&mut self) {
        let Some((ctx, at)) = self.engines_next.clone() else { return };
        match self.startup {
            _ if at.elapsed() > ENGINES_FOLLOW => {}
            Some(Startup::Off | Startup::Standby) => return,
            // the power key is still down
            Some(Startup::Plant) if self.held.contains_key(&ctx) || self.charging.contains_key(&ctx) => return,
            Some(Startup::Plant) => {
                let key = format!("{ctx}#engines");
                if self.ready_step(&key) == Some(true) {
                    // a tap: let go by expire(), or at once where the game takes its own action
                    if self.held.contains_key(&key) {
                        self.hold_until.insert(key, Instant::now() + MIN_PRESS);
                    } else {
                        self.up(&key);
                    }
                }
            }
            Some(Startup::Ready) | None => {}
        }
        self.engines_next = None;
    }

    /// The ship's next step on, pressed.
    fn ready_step(&mut self, ctx: &str) -> Option<bool> {
        let own = !self.unbound(FLIGHT_READY);
        match ready_press(self.startup, own, |a| self.actions.offers(a).is_some()) {
            Ready::Set(a) => self.press(ctx, a).then_some(true),
            Ready::Toggle(a) => {
                if self.ready_pressed.is_some_and(|(last, at)| too_soon(last, at, a)) {
                    return Some(false);
                }
                self.press(ctx, a).then(|| self.ready_pressed = Some((a, Instant::now()))).map(|_| true)
            }
            Ready::AlreadyOn => Some(false),
            Ready::Unsure => None,
        }
    }

    /// One tap of a game action's key (the game didn't take its action). False if it has no key.
    fn tap(&mut self, ctx: &str, action: &str) -> bool {
        let Some(codes) = self.bindings.combo(action) else { return false };
        self.queue_taps(&format!("{ctx}#key"), 0, &codes, 1);
        true
    }

    /// The game's answers to its actions: a key for one it didn't take; an alert for a refusal.
    /// Returns the deck keys to show an alert on.
    fn answers(&mut self) -> Vec<String> {
        use crate::actions::Answer;
        let mut alert = Vec::new();
        for o in self.actions.outcomes() {
            match o.answer {
                Answer::NotTaken if self.tap(&o.ctx, &o.action) => {}
                Answer::NotTaken => alert.push(o.ctx),
                Answer::Refused(why) => {
                    eprintln!("star-panel: game action {}: {why}", o.action);
                    alert.push(o.ctx);
                }
                Answer::Done | Answer::Busy => {}
            }
        }
        alert
    }

    /// Deck key pressed: hold the game key down until the deck key comes back up.
    fn down(&mut self, ctx: &str, codes: Vec<u16>) -> bool {
        self.up(ctx); // never stack two presses for one deck key
        if self.keyboard.is_none() {
            self.keyboard = Keyboard::open().ok().map(|k| Box::new(k) as Box<dyn KeySink>);
        }
        let Some(kb) = self.keyboard.as_mut() else { return false };
        kb.press(&codes);
        self.held.insert(ctx.to_string(), (codes, Instant::now()));
        true
    }

    /// Deck key released (or gone): let the game key go, or send a holdable action held as long.
    fn up(&mut self, ctx: &str) {
        if let Some((action, at)) = self.charging.remove(ctx) {
            let held = at.elapsed();
            if !self.actions.trigger(ctx, &action, (held >= crate::actions::HOLD_FROM).then_some(held)) {
                self.tap(ctx, &action); // the game stopped offering it meanwhile
            }
        }
        if let Some((codes, at)) = self.held.remove(ctx) {
            let pressed_for = at.elapsed();
            if pressed_for < MIN_PRESS {
                std::thread::sleep(MIN_PRESS - pressed_for);
            }
            if let Some(kb) = self.keyboard.as_mut() {
                kb.release(&codes);
            }
        }
    }

    /// Hold a game action for `dur`: the game's own hold where it offers one, else the key pressed
    /// and let go after `dur` (released by expire()).
    fn hold_for(&mut self, ctx: &str, action: &str, dur: Duration) -> bool {
        if self.actions.offers(action) == Some(true) && self.actions.trigger(ctx, action, Some(dur)) {
            return true;
        }
        let Some(codes) = self.bindings.combo(action) else { return false };
        let key = format!("{ctx}#hold");
        let ok = self.down(&key, codes);
        if ok {
            self.hold_until.insert(key, Instant::now() + dur);
        }
        ok
    }

    /// Release anything held past MAX_HOLD, and timed holds that are due.
    fn expire(&mut self) {
        let due: Vec<String> = self.hold_until.iter().filter(|(_, t)| Instant::now() >= **t).map(|(k, _)| k.clone()).collect();
        for k in due {
            self.hold_until.remove(&k);
            self.up(&k);
        }
        let stale: Vec<String> = self.held.iter().filter(|(_, (_, at))| at.elapsed() > MAX_HOLD).map(|(k, _)| k.clone())
            .chain(self.charging.iter().filter(|(_, (_, at))| at.elapsed() >= crate::actions::MAX_HOLD).map(|(k, _)| k.clone()))
            .collect();
        for ctx in stale {
            self.up(&ctx);
        }
    }

    fn release_all(&mut self) {
        self.engines_next = None;
        self.charging.clear(); // OpenDeck went away: nothing more goes to the game
        let all: Vec<String> = self.held.keys().cloned().collect();
        for ctx in all {
            self.up(&ctx);
        }
        self.taps.clear();
        if let (Some((codes, _)), Some(kb)) = (self.tap_down.take(), self.keyboard.as_mut()) {
            kb.release(&codes);
        }
    }

    /// Queue `n` taps of a dial's game key. Turning the other way drops that dial's waiting
    /// clicks first, so the game follows the dial's direction at once.
    fn queue_taps(&mut self, ctx: &str, dir: i32, codes: &[u16], n: usize) {
        self.taps.retain(|(c, d, _)| c != ctx || *d == dir);
        for _ in 0..n {
            if self.taps.len() >= TAP_CAP {
                break;
            }
            self.taps.push_back((ctx.to_string(), dir, codes.to_vec()));
        }
    }

    /// Drop a dial's waiting clicks (dial removed).
    fn drop_taps(&mut self, ctx: &str) {
        self.taps.retain(|(c, _, _)| c != ctx);
    }

    /// Move the tap queue on: release the tap in progress after MIN_PRESS, start the next after
    /// TAP_GAP. Called every loop; never sleeps.
    fn pump(&mut self) {
        let now = Instant::now();
        if let Some((codes, at)) = &self.tap_down {
            if now.duration_since(*at) < MIN_PRESS {
                return;
            }
            if let Some(kb) = self.keyboard.as_mut() {
                kb.release(codes);
            }
            self.tap_down = None;
            self.tap_next = Some(now + TAP_GAP);
        }
        if self.tap_next.map(|t| now < t).unwrap_or(false) {
            return;
        }
        if let Some((_, _, codes)) = self.taps.pop_front() {
            if self.keyboard.is_none() {
                self.keyboard = Keyboard::open().ok().map(|k| Box::new(k) as Box<dyn KeySink>);
            }
            if let Some(kb) = self.keyboard.as_mut() {
                kb.press(&codes);
                self.tap_down = Some((codes, now));
            }
        }
    }

    fn tapping(&self) -> bool {
        self.tap_down.is_some() || !self.taps.is_empty()
    }
}

pub fn run(m: Monitor, interval: u64) {
    let argv: Vec<String> = std::env::args().collect();
    let Some(a) = parse(&argv) else {
        eprintln!("star-panel: missing OpenDeck arguments (-port, -pluginUUID, -registerEvent)");
        std::process::exit(2);
    };

    // telemetry + monitor, as in the window
    let snap = Arc::new(Mutex::new(Value::Null));
    let live = Arc::new(Mutex::new(telemetry::Live::default()));
    let port_up = Arc::new(AtomicBool::new(false));
    telemetry::spawn(Arc::clone(&live), Arc::clone(&port_up));
    {
        let snap = Arc::clone(&snap);
        crate::spawn_monitor(m, interval, port_up, move |j| {
            if let (Ok(v), Ok(mut s)) = (serde_json::from_str::<Value>(&j), snap.lock()) {
                *s = v;
            }
        });
    }

    let stream = match TcpStream::connect(("127.0.0.1", a.port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("star-panel: can't reach OpenDeck on port {}: {e}", a.port);
            std::process::exit(1);
        }
    };
    let url = format!("ws://127.0.0.1:{}", a.port);
    let (mut ws, _) = match tungstenite::client(url.as_str(), MaybeTlsStream::Plain(stream)) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("star-panel: OpenDeck handshake failed: {e}");
            std::process::exit(1);
        }
    };
    send(&mut ws, json!({ "event": a.register, "uuid": a.uuid }));
    send(&mut ws, json!({ "event": "getGlobalSettings", "context": a.uuid })); // auto-profile rules
    if let MaybeTlsStream::Plain(s) = ws.get_ref() {
        let _ = s.set_read_timeout(Some(Duration::from_millis(100)));
    }

    let mut keys: HashMap<String, Key> = HashMap::new();
    let actionmaps = keys::actionmaps_near(&crate::default_log(crate::find_game().as_ref()));
    let mut input = Input { keyboard: None, bindings: Bindings::new(actionmaps), held: HashMap::new(), taps: Default::default(), tap_down: None, tap_next: None, hold_until: HashMap::new(), startup: None, ready_pressed: None, engines_next: None, voice: Default::default(), voice_state: Value::Null, reader: Default::default(), reader_state: Value::Null, actions: crate::actions::GameActions::start(), charging: HashMap::new() };
    let mut dials: HashMap<String, Dial> = HashMap::new();
    let mut drawn_at = Instant::now() - Duration::from_secs(1);
    let mut auto = AutoProfile::new(a.port);
    let mut last_sit = Situation::default();
    let mut insights = crate::smart::Insights::default();
    let mut session = crate::session::Session::new(false); // for the Wallet key's session earnings
    let mut icons = Icons::new();
    let start = Instant::now();
    loop {
        // one event at a time (or none, after the read timeout), with the key taps moved on in
        // between: a dial spun without a pause sends events back to back, and waiting for a quiet
        // moment here held its taps and every picture back until the spin ended.
        // While dial clicks are being tapped the wait is 10 ms so the taps keep their pace.
        if let MaybeTlsStream::Plain(s) = ws.get_ref() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(if input.tapping() { 10 } else { 100 })));
        }
        match ws.read() {
            Ok(Message::Text(t)) => handle(&mut ws, &mut keys, &mut dials, &mut input, &mut auto, &last_sit, &a.uuid, &t),
            Ok(Message::Close(_)) => {
                input.release_all();
                return;
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => {
                input.release_all(); // OpenDeck went away: never leave a game key held
                return;
            }
        }
        input.expire();
        for ctx in input.answers() {
            send(&mut ws, json!({ "event": "showAlert", "context": ctx }));
        }
        input.pump();
        if drawn_at.elapsed() < Duration::from_millis(90) {
            continue; // pictures redraw at most ~10 times a second
        }
        drawn_at = Instant::now();

        // redraw keys whose picture changed
        let live_v = live.lock().map(|l| l.to_value()).unwrap_or(Value::Null);
        let snap_v = snap.lock().map(|s| s.clone()).unwrap_or(Value::Null);
        input.startup = startup(&live_v);
        input.engines_follow();
        // the bindings belong to the game that's running: LIVE or PTU, on any drive
        if let Some(log) = snap_v["log"].as_str() {
            input.bindings.follow(std::path::Path::new(log));
        }
        let flash_on = (start.elapsed().as_millis() / 500) % 2 == 0;
        insights.update(&live_v);
        session.update(&live_v, &insights);
        session.awards(&snap_v);
        session.summary = None; // the window shows summaries; the plugin only needs the numbers
        session.notices.clear(); // the window speaks them
        let state = State { live: &live_v, snap: &snap_v, flash_on, ins: &insights, sess: &session };
        let sit = autoprofile::situation_with(&live_v, &insights);
        auto.tick(&sit);
        last_sit = autoprofile::situation_with(&live_v, &insights);
        input.voice_state = if keys.values().any(|k| k.action == "voice") { input.voice.poll() } else { Value::Null };
        input.reader_state = if keys.values().any(|k| k.action == "read") { input.reader.poll() } else { Value::Null };
        for (ctx, key) in keys.iter_mut() {
            icons.style = crate::deckstyle::for_key(&key.look);
            if key.action == "perf" && key.drawn_at.map(|t| t.elapsed() < Duration::from_millis(250)).unwrap_or(false) {
                continue; // fast-moving numbers: 4 updates a second is plenty
            }
            key.drawn_at = Some(Instant::now());
            let img = match key.action.as_str() {
                "power" => {
                    let unbound = input.unbound(power_key(&key.which).2);
                    power(&mut icons, &key.which, unbound, &state)
                }
                "ship" | "foot" => {
                    let unbound = input.unbound(func(&key.action, &key.which).2) && (key.which != "flightready" || input.unbound(FLIGHT_READY));
                    func_key(&mut icons, &key.action, &key.which, unbound, &state)
                }
                "gear" => gear_key(&mut icons, &state),
                "voice" => icons.face(&voice_face(&key.which, &input.voice_state)),
                "read" => icons.face(&read_face(&input.reader_state)),
                _ => icons.face(&key_face(key, &auto, &sit, &state)),
            };
            let hash = fnv(img.as_raw());
            if key.last != Some(hash) {
                key.last = Some(hash);
                send(&mut ws, json!({ "event": "setImage", "context": ctx, "payload": { "image": png_data_url(&img), "target": 0 } }));
            }
        }
        // the dials' touch strip segments
        for (ctx, dial) in dials.iter_mut() {
            let src = strip::Src { live: &live_v, ins: Some(&insights), sess: Some(&session) };
            let alert = strip::alert_for(&dial.which, dial.readout, &live_v);
            let img = strip::render(&dial.seg(src, &mut input.bindings, &input.actions), &crate::deckstyle::for_key(&dial.look), flash_on, alert);
            let hash = fnv(img.as_raw());
            if dial.last != Some(hash) {
                dial.last = Some(hash);
                send(&mut ws, json!({ "event": "setFeedback", "context": ctx, "payload": { "canvas": png_data_url(&img) } }));
            }
        }
    }
}

fn send(ws: &mut WebSocket<MaybeTlsStream<TcpStream>>, v: Value) {
    let _ = ws.send(Message::Text(v.to_string().into()));
}

fn handle(
    ws: &mut WebSocket<MaybeTlsStream<TcpStream>>,
    keys: &mut HashMap<String, Key>,
    dials: &mut HashMap<String, Dial>,
    input: &mut Input,
    auto: &mut AutoProfile,
    sit: &Situation,
    plugin_uuid: &str,
    text: &str,
) {
    let Ok(ev) = serde_json::from_str::<Value>(text) else { return };
    let event = ev["event"].as_str().unwrap_or("");
    let ctx = ev["context"].as_str().unwrap_or("").to_string();
    let action = ev["action"].as_str().unwrap_or("").trim_start_matches(PREFIX).to_string();
    let which = ev.pointer("/payload/settings/which").and_then(Value::as_str).unwrap_or("").to_string();
    let style = ev.pointer("/payload/settings/style").and_then(Value::as_str).unwrap_or("").to_string();
    let look = ev.pointer("/payload/settings/look").and_then(Value::as_str).unwrap_or("").to_string();
    // the grouped actions (Ship status, Character, Game info, Connection, and Power inside Ship
    // function) stand for the single keys they replaced; old placed keys keep their own action
    let (action, which) = resolve(&action, &which);
    // dials (Stream Deck + / + XL): their own events, and their own appear / disappear
    if action == "dial" || action == "readout" {
        handle_dial(ws, dials, input, event, &ctx, &action, &ev);
        return;
    }
    match event {
        "willAppear" => {
            if let Some(d) = ev["device"].as_str() {
                if !auto.devices.contains(d) {
                    auto.connected(d);
                }
            }
            keys.insert(ctx.clone(), Key { action, which, style, look, device: ev["device"].as_str().unwrap_or("").to_string(), last: None, drawn_at: None });
            send(ws, json!({ "event": "setTitle", "context": ctx, "payload": { "title": "", "target": 0 } }));
        }
        "willDisappear" => {
            input.up(&ctx); // a key that vanishes mid-press must not stay held
            input.voice.talk(&ctx, false);
            keys.remove(&ctx);
        }
        "didReceiveSettings" => {
            if let Some(k) = keys.get_mut(&ctx) {
                k.action = action.clone(); // a grouped key can change kind (fuel -> warning light)
                k.which = which;
                k.style = style;
                k.look = look;
                k.last = None;
                k.drawn_at = None;
            }
        }
        "keyDown" if action == "perf" => {
            // a press swaps the picture between graph and gauge (remembered with the key);
            // nothing is sent to the game
            if let Some(k) = keys.get_mut(&ctx) {
                k.style = if k.style == "gauge" { "graph".into() } else { "gauge".into() };
                k.last = None;
                k.drawn_at = None;
                send(ws, json!({ "event": "setSettings", "context": ctx, "payload": { "which": k.which, "style": k.style, "look": k.look } }));
            }
        }
        // every key's settings page: the deck-wide style (shared file, also set from the window)
        "sendToPlugin" if ev.pointer("/payload/deck_style").is_some() || ev.pointer("/payload/request").and_then(Value::as_str) == Some("deck_style") => {
            if let Some(s) = ev.pointer("/payload/deck_style").and_then(Value::as_str) {
                crate::deckstyle::set(s);
            }
            let styles: Vec<Value> = crate::deckstyle::STYLES.iter().map(|(id, n)| json!({ "id": id, "name": n })).collect();
            send(ws, json!({ "event": "sendToPropertyInspector", "action": ev["action"], "context": ctx,
                "payload": { "deck_style": crate::deckstyle::current(), "styles": styles } }));
        }
        "keyDown" if action == "power" || action == "ship" || action == "foot" => {
            // the game key goes down with the deck key and comes up with it, so the game sees a
            // tap or a hold exactly as you press (decoy bursts, delayed presses, held functions)
            let which = keys.get(&ctx).map(|k| k.which.clone()).unwrap_or_default();
            if action == "ship" && which == "flightready" {
                let done = match input.flight_ready(&ctx) {
                    Some(true) => return,
                    Some(false) => "showOk",
                    None => "showAlert",
                };
                return send(ws, json!({ "event": done, "context": ctx }));
            }
            let game_action = if action == "power" { power_key(&which).2 } else { func(&action, &which).2 };
            if game_action.starts_with("v_power_") {
                input.engines_next = None; // you are switching things yourself
            }
            if !input.press(&ctx, game_action) {
                send(ws, json!({ "event": "showAlert", "context": ctx })); // unbound, or no keyboard access (/dev/uinput on Linux)
            } else if let Some(line) = press_line(game_action) {
                // the press went to the game: confirm it out loud (Navigation callouts)
                crate::alerts::reload_voice_settings();
                crate::alerts::say(line);
            }
        }
        "keyDown" if action == "read" => {
            if input.reader_state.is_null() {
                send(ws, json!({ "event": "showAlert", "context": ctx })); // Star-Panel's window isn't open
            } else {
                input.reader.read();
            }
        }
        "keyDown" if action == "voice" => {
            // nothing goes to the game from here: the voice window listens, and presses the key
            if input.voice_state.is_null() {
                send(ws, json!({ "event": "showAlert", "context": ctx }));
            } else if keys.get(&ctx).is_some_and(|k| k.which == "listen") {
                input.voice.listen();
            } else {
                input.voice.talk(&ctx, true);
            }
        }
        "keyUp" if action == "voice" => input.voice.talk(&ctx, false),
        "keyUp" => input.up(&ctx),
        "deviceDidConnect" => {
            if let Some(d) = ev["device"].as_str() {
                auto.connected(d);
            }
        }
        "didReceiveGlobalSettings" => {
            let settings = ev.pointer("/payload/settings").cloned().unwrap_or(Value::Null);
            // only edited rules re-apply the current state; other saves leave a manual choice alone
            auto.set_rules(autoprofile::parse_rules(&settings), sit);
            auto.paused = settings["paused"].as_bool().unwrap_or(false);
            auto.idle_profile = settings["idle_profile"].as_str().unwrap_or(autoprofile::DEFAULT_IDLE_PROFILE).to_string();
        }
        "keyDown" if action == "auto" => {
            // pause / resume automatic switching (remembered with the rules)
            auto.paused = !auto.paused;
            if !auto.paused {
                auto.reset();
            }
            let rules: Vec<Value> = auto.rules.iter().map(|r| json!({ "state": r.state, "ship": r.ship, "career": r.career, "role": r.role, "profile": r.profile })).collect();
            send(ws, json!({ "event": "setGlobalSettings", "context": plugin_uuid, "payload": { "rules": rules, "paused": auto.paused, "idle_profile": auto.idle_profile } }));
        }
        "sendToPlugin" if action == "auto" => {
            // the settings page asks for the profile list and the states a rule can use
            let profiles: Vec<Value> = autoprofile::profiles().into_iter().map(|(d, names)| json!({ "device": d, "profiles": names })).collect();
            let states: Vec<Value> = autoprofile::STATES.iter().map(|(k, l)| json!({ "value": k, "label": l })).collect();
            let (careers, roles) = crate::names::get().careers_and_roles();
            if ev.pointer("/payload/request").and_then(Value::as_str) == Some("dismiss_suggestion") {
                if let Some(sug) = auto.suggestion() {
                    auto.picks.dismiss(&sug);
                }
            }
            let suggestion = auto.suggestion().map(|g| json!({ "state": g.state, "career": g.career, "role": g.role, "profile": g.profile, "count": g.count, "label": g.label() }));
            send(ws, json!({ "event": "sendToPropertyInspector", "action": format!("{PREFIX}auto"), "context": ctx, "payload": { "profiles": profiles, "states": states, "careers": careers, "roles": roles, "suggestion": suggestion } }));
        }
        "sendToPlugin" if action == "profile" => {
            let profiles: Vec<Value> = autoprofile::profiles().into_iter().map(|(d, names)| json!({ "device": d, "profiles": names })).collect();
            send(ws, json!({ "event": "sendToPropertyInspector", "action": format!("{PREFIX}profile"), "context": ctx, "payload": { "profiles": profiles } }));
        }
        "keyDown" if action == "profile" => {
            // a profile picked by hand: the Auto profile keeps it until the character state changes
            let which = keys.get(&ctx).map(|k| k.which.clone()).unwrap_or_default();
            let device = ev["device"].as_str();
            if which.is_empty() || !auto.manual(&which, device, sit) {
                send(ws, json!({ "event": "showAlert", "context": ctx }));
            }
        }
        _ => {} // other keys are display only
    }
}

/// Events of the Ship dial and Readout dial.
fn handle_dial(ws: &mut WebSocket<MaybeTlsStream<TcpStream>>, dials: &mut HashMap<String, Dial>, input: &mut Input, event: &str, ctx: &str, action: &str, ev: &Value) {
    let setting = |k: &str| ev.pointer(&format!("/payload/settings/{k}")).and_then(Value::as_str).unwrap_or("").to_string();
    match event {
        "willAppear" => {
            let readout = action == "readout";
            let which = match setting("which") {
                w if !w.is_empty() => w,
                _ if readout => "fuel".into(),
                _ => "pips_engines".into(),
            };
            let page = ev.pointer("/payload/settings/page").and_then(Value::as_u64).unwrap_or(0) as usize;
            dials.insert(ctx.to_string(), Dial { readout, which, look: setting("look"), page, step: 0, step_at: None, last: None });
        }
        "willDisappear" => {
            input.up(ctx);
            input.drop_taps(ctx);
            dials.remove(ctx);
        }
        "didReceiveSettings" => {
            if let Some(d) = dials.get_mut(ctx) {
                let w = setting("which");
                if !w.is_empty() && w != d.which {
                    d.which = w;
                    d.page = 0;
                }
                d.look = setting("look");
                d.last = None;
            }
        }
        "dialRotate" => {
            let ticks = ev.pointer("/payload/ticks").and_then(Value::as_i64).unwrap_or(0) as i32;
            let Some(d) = dials.get_mut(ctx) else { return };
            if ticks == 0 {
                return;
            }
            if d.readout {
                let n = strip::readouts(&d.which).len() as i32;
                d.page = (d.page as i32 + ticks).rem_euclid(n) as usize;
                d.last = None;
                save_dial(ws, ctx, d);
                return;
            }
            // one tap of the bound game key per click; the strip shows the turn's total
            match d.click(ticks > 0, &mut input.bindings) {
                Some(codes) => {
                    let dir = ticks.signum();
                    let fresh = d.step_at.map(|t| t.elapsed() >= STEP_SHOW).unwrap_or(true) || d.step.signum() != dir;
                    d.step = if fresh { ticks } else { d.step + ticks };
                    d.step_at = Some(Instant::now());
                    input.queue_taps(ctx, dir, &codes, ticks.unsigned_abs() as usize);
                }
                None => send(ws, json!({ "event": "showAlert", "context": ctx })),
            }
        }
        "dialDown" => {
            let Some(d) = dials.get_mut(ctx) else { return };
            if d.readout {
                d.page += 1;
                d.last = None;
                save_dial(ws, ctx, d);
                return;
            }
            // the press key goes down with the dial and up with it, like a deck key
            let press = strip::dial_func(&d.which).press;
            let ok = press.map(|a| input.press(ctx, a)).unwrap_or(true);
            if !ok {
                send(ws, json!({ "event": "showAlert", "context": ctx }));
            }
        }
        "dialUp" => input.up(ctx),
        "touchTap" => {
            let Some(d) = dials.get_mut(ctx) else { return };
            if d.readout {
                d.page += 1;
                d.last = None;
                save_dial(ws, ctx, d);
            } else if let Some((game, dur, _)) = strip::dial_tap(&d.which) {
                // e.g. all power to shields: the game key held long enough to count as a hold
                let ok = input.hold_for(ctx, game, dur);
                if !ok {
                    send(ws, json!({ "event": "showAlert", "context": ctx }));
                }
            }
        }
        "sendToPlugin" if ev.pointer("/payload/deck_style").is_some() || ev.pointer("/payload/request").and_then(Value::as_str) == Some("deck_style") => {
            if let Some(s) = ev.pointer("/payload/deck_style").and_then(Value::as_str) {
                crate::deckstyle::set(s);
            }
            let styles: Vec<Value> = crate::deckstyle::STYLES.iter().map(|(id, n)| json!({ "id": id, "name": n })).collect();
            send(ws, json!({ "event": "sendToPropertyInspector", "action": ev["action"], "context": ctx,
                "payload": { "deck_style": crate::deckstyle::current(), "styles": styles } }));
        }
        _ => {}
    }
}

/// Remember a Readout dial's page with the dial (it comes back on the same readout).
fn save_dial(ws: &mut WebSocket<MaybeTlsStream<TcpStream>>, ctx: &str, d: &Dial) {
    send(ws, json!({ "event": "setSettings", "context": ctx, "payload": { "which": d.which, "look": d.look, "page": d.page } }));
}

// ---------------------------------------------------------------- data access

struct State<'a> {
    live: &'a Value,
    snap: &'a Value,
    flash_on: bool,
    ins: &'a crate::smart::Insights,
    sess: &'a crate::session::Session,
}

impl State<'_> {
    fn section(&self, k: &str) -> Option<&Value> {
        let x = self.live.pointer(&format!("/sections/{k}"))?;
        (!x["stale"].as_bool().unwrap_or(true)).then(|| &x["data"])
    }
}

fn f(v: &Value, p: &str) -> f64 {
    v.pointer(p).and_then(Value::as_f64).unwrap_or(0.0)
}
fn i(v: &Value, p: &str) -> i64 {
    v.pointer(p).and_then(Value::as_i64).unwrap_or(0)
}
fn b(v: &Value, p: &str) -> bool {
    v.pointer(p).and_then(Value::as_bool).unwrap_or(false)
}
fn has(v: &Value, p: &str) -> bool {
    v.pointer(p).map(|x| !x.is_null()).unwrap_or(false)
}
/// Warning light state, forced to OFF (2) when the ship's power plant is off: the game keeps
/// sending PWR/PROX/HIT/MISL as lit on a powered-down ship even though the real panel is dark.
pub(crate) fn annunciator(v: &Value, key: &str) -> i64 {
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
// ---------------------------------------------------------------- key pictures

/// Short money: 1,234,567 -> "1.23M", 45,300 -> "45.3k".
pub(crate) fn short_money(n: i64) -> String {
    let a = n.unsigned_abs() as f64;
    let sign = if n < 0 { "-" } else { "" };
    if a >= 1.0e9 {
        format!("{sign}{:.2}B", a / 1.0e9)
    } else if a >= 1.0e6 {
        format!("{sign}{:.2}M", a / 1.0e6)
    } else if a >= 1.0e4 {
        format!("{sign}{:.1}k", a / 1.0e3)
    } else {
        format!("{n}")
    }
}

/// How long the Location key blinks after entering / leaving armistice or a crime stat change.
const LAW_FLASH: Duration = Duration::from_secs(8);


/// At or below this a food, water, hydrogen or quantum key blinks (same as the window's bars).
const FLASH_AT: f64 = 0.15;

/// What a Ship or On-foot function's key says about its state (and how many countermeasures are
/// left). Colour only where the game reports a state: green on / safe, yellow moving / attention,
/// red off / critical. Keys that only press are Plain; what the game says nothing about is Dim,
/// not "off".
fn func_look(which: &str, show: Show, st: &State) -> (Look, Option<i64>) {
    if let Show::OnFoot = show {
        return (if on_foot(st) { Look::Plain } else { Look::Dim }, None);
    }
    let Some(v) = st.section("vehicle").map(|v| &v["state"]) else { return (Look::Dim, None) };
    let on_off = |on: bool| if on { Look::Lit } else { Look::Unlit };
    let look = match show {
        Show::OnFoot | Show::Tap => Look::Plain, // ready whenever you're in a vehicle
        Show::OnOff(p) if !has(v, p) => Look::Dim,
        Show::OnOff(p) => on_off(b(v, p)),
        Show::Assist(k) if !b(v, &format!("/flight/settings/{k}/enabled")) => Look::Dim,
        // G-safe switched off by boost while it lasts: amber
        Show::Assist("ifcs_g_safe") if b(v, "/flight/settings/ifcs_g_safe_disabled_by_boost") => Look::Amber,
        Show::Assist(k) => match b(v, &format!("/flight/settings/{k}/active")) {
            false if k == "ifcs_coupled" => Look::Amber, // decoupled is the state to notice
            on => on_off(on),
        },
        // 1 up / flat, 3 down / vertical, 2 and 4 moving. Gear down is red, VTOL off (flat) too
        Show::Deploy(p) => match i(v, p) {
            1 if p.ends_with("/gear") => Look::Green,
            3 if p.ends_with("/gear") => Look::Red,
            1 => Look::Red,
            3 => Look::Green,
            2 | 4 => Look::Amber,
            _ => Look::Dim,
        },
        // secure = green, open / unlocked = yellow; most ships don't report them yet
        Show::Doors | Show::Locks => match i(v, if let Show::Doors = show { "/doors/open_state" } else { "/doors/lock_state" }) {
            2 => Look::Green,
            1 => Look::Amber,
            _ => Look::Dim,
        },
        Show::Weapons(k) => match st.section("weapons").map(|w| b(w, &format!("/settings/{k}"))) {
            None => Look::Dim,
            // gimbals free is the working state; locked is the one to notice
            Some(locked) if which == "gimbals" => if locked { Look::Red } else { Look::Green },
            Some(on) => on_off(on),
        },
        Show::Count(kind) => {
            let Some(w) = st.section("weapons") else { return (Look::Dim, None) };
            let left = w.pointer("/countermeasures").and_then(Value::as_array).and_then(|a| a.iter().find(|c| i(c, "/type") == kind)).map(|c| i(c, "/amount")).unwrap_or(0);
            // burst size + and - only press; they show the number too
            let look = if matches!(which, "decoyup" | "decoydown") { Look::Plain } else if left == 0 { Look::Red } else { Look::Lit };
            return (look, Some(left));
        }
        Show::Ready => match startup_of(v) {
            Some(Startup::Ready) => Look::Lit,
            Some(Startup::Plant) => Look::Amber,
            Some(Startup::Off | Startup::Standby) => Look::Unlit,
            None => Look::Dim,
        },
        // (LIVE 4.10 doesn't send the operator mode or the master mode)
        Show::Mode(m) => match st.section("actor").and_then(|a| a.pointer("/state/operator_mode")).and_then(Value::as_i64) {
            Some(now) => on_off(now == m),
            None => Look::Dim,
        },
        Show::Master if !has(v, "/master_mode") => Look::Dim,
        Show::Master if !b(v, "/master_mode/spooled") => Look::Amber,
        Show::Master => if matches!(i(v, "/master_mode/mode"), 1 | 2) { Look::Green } else { Look::Dim },
        Show::Boost => if matches!(annunciator(v, "boost"), 4 | 6) { Look::Amber } else { Look::Plain },
        Show::Quantum => match v.pointer("/quantum_travel/state").and_then(Value::as_i64) {
            Some(3) => Look::Amber,
            Some(4) => Look::Green,
            _ => Look::Plain,
        },
        Show::Face(name) => match crate::shields::level(v, name) {
            Some(x) if x >= 0.5 => Look::Lit,
            Some(x) if x >= 0.2 => Look::Amber,
            Some(_) => Look::Red,
            None => Look::Plain, // no shield data: still a working key
        },
    };
    (look, None)
}

fn ship_icon(which: &str) -> &'static str {
    match which {
        "gear" => "landing",
        "vtol" => "vtol",
        "config" => "config",
        "cruise" => "cruise",
        "greset" => "greset",
        "starmap" => "f_map",
        "accept" => "accept",
        "hostiles" => "hostiles",
        "hostilenear" => "hostilenear",
        "friendlies" => "friendlies",
        "reticle" => "reticle",
        "pin1" => "pin1",
        "pin2" => "pin2",
        "pin3" => "pin3",
        "unpinall" => "unpinall",
        "subreset" => "subreset",
        "lookahead" => "lookahead",
        "piplag" => "piplag",
        "pipsingle" => "pipsingle",
        "preclines" => "preclines",
        "pipfade" => "pipfade",
        "magnify" => "magnify",
        "convup" => "convup",
        "convdown" => "convdown",
        "emp" => "emp",
        "qedjam" => "qedjam",
        "qedsnare" => "qedsnare",
        "missilemode" => "missilemode",
        "gunsmode" => "gunsmode",
        "mslnext" => "mslnext",
        "mslreset" => "mslreset",
        "bombimpact" => "bombimpact",
        "bombrangeup" => "bombrangeup",
        "bombrangedown" => "bombrangedown",
        "bombrangereset" => "bombrangereset",
        "reject" => "reject",
        "master" => "master",
        "atc" => "atc",
        "autoland" => "autoland",
        "dock" => "dock",
        "portlocks" => "portlocks",
        "engup" => "engup",
        "engdown" => "engdown",
        "shdup" => "shdup",
        "shddown" => "shddown",
        "wpnup" => "wpnup",
        "wpndown" => "wpndown",
        "pwrreset" => "pwrreset",
        "throttleup" => "throttleup",
        "throttledown" => "throttledown",
        "ping" => "ping",
        "unlock" => "unlock",
        "hail" => "hail",
        "panic" => "panic",
        "attackers" => "attackers",
        "subtarget" => "subtarget",
        "mslup" => "mslup",
        "msldown" => "msldown",
        "shfront" => "shfront",
        "shback" => "shback",
        "shleft" => "shleft",
        "shright" => "shright",
        "shtop" => "shtop",
        "shbottom" => "shbottom",
        "shreset" => "shreset",
        "group1" => "group1",
        "group2" => "group2",
        "group3" => "group3",
        "group4" => "group4",
        "miningmode" => "miningmode",
        "laserswitch" => "laserswitch",
        "laserup" => "laserup",
        "laserdown" => "laserdown",
        "module1" => "module1",
        "module2" => "module2",
        "module3" => "module3",
        "beamhilo" => "beamhilo",
        "jettison" => "jettison",
        "salvagemode" => "salvagemode",
        "firel" => "firel",
        "firer" => "firer",
        "fracture" => "fracture",
        "disint" => "disint",
        "focusall" => "focusall",
        "focusl" => "focusl",
        "focusr" => "focusr",
        "sgimbal" => "sgimbal",
        "sgimreset" => "sgimreset",
        "spacingup" => "spacingup",
        "spacingdown" => "spacingdown",
        "modl" => "modl",
        "modr" => "modr",
        "tracup" => "tracup",
        "tracdown" => "tracdown",
        "tracdetach" => "tracdetach",
        "gyro" => "gyro",
        "recenter" => "recenter",
        "tposition" => "tposition",
        "tnext" => "tnext",
        "tprev" => "tprev",
        "texit" => "texit",
        "tmouse" => "tmouse",
        "tesp" => "tesp",
        "tlimiter" => "tlimiter",
        "tlimup" => "tlimup",
        "tlimdown" => "tlimdown",
        "horn" => "g_horn",
        "brake" => "g_brake",
        "gboost" => "g_gboost",
        "autobrake" => "g_autobrake",
        "lockrot" => "g_lockrot",
        "camera" => "g_camera",
        "freelook" => "g_freelook",
        "zoomin" => "g_zoomin",
        "zoomout" => "g_zoomout",
        "lookbehind" => "g_lookbehind",
        "quantum" => "qdrive",
        "qtmode" => "quantummode",
        "flightmode" => "flightmode",
        "refuelmode" => "refuelmode",
        "modenext" => "modenext",
        "modeprev" => "modeprev",
        "gsafe" => "gsafe",
        "scannow" => "scannow",
        "scanfocusup" => "scanfocusup",
        "scanfocusdown" => "scanfocusdown",
        "loadarea" => "loadarea",
        "turret1" => "turret1",
        "turret2" => "turret2",
        "turret3" => "turret3",
        "beamaxis" => "beamaxis",
        "headrecenter" => "headrecenter",
        "lights" => "lights",
        "doors" => "doors",
        "doorlocks" => "locks",
        "coupled" => "coupled",
        "limiter" => "limiter",
        "prox" => "prox",
        "esp" => "esp",
        "lightamp" => "lightamp",
        "gimbals" => "gimbals",
        "staggered" => "stagger",
        "decoy" => "decoy",
        "noise" => "noise",
        "decoyup" => "decoyup",
        "decoydown" => "decoydown",
        "flightready" => "ready",
        "scan" => "scan",
        _ => "systems",
    }
}

/// Landing gear keycap for the gear's position: wheel down (red), moving (amber, with the
/// direction), folded up (green). The plain "landing" keycap when the ship has no gear state.
fn gear_icon(st: &State) -> &'static str {
    let v = st.section("vehicle").map(|v| &v["state"]);
    match v.filter(|v| has(v, "/flight/state/gear")).map(|v| i(v, "/flight/state/gear")) {
        Some(1) => "gear_up",
        Some(2) => "gear_deploying",
        Some(3) => "gear_down",
        Some(4) => "gear_retracting",
        _ => "landing",
    }
}

/// VTOL keycap for the engines' position: flat (VTOL off), tilting (amber, with the
/// direction), vertical (VTOL on, blue). The plain "vtol" keycap when the ship has no VTOL.
fn vtol_icon(st: &State) -> &'static str {
    let v = st.section("vehicle").map(|v| &v["state"]);
    match v.filter(|v| has(v, "/flight/state/vtol")).map(|v| i(v, "/flight/state/vtol")) {
        Some(1) => "vtol_off",
        Some(2) => "vtol_deploying",
        Some(3) => "vtol_on",
        Some(4) => "vtol_retracting",
        _ => "vtol",
    }
}

/// Doors / door locks keycap for their state (open or shut, locked or unlocked); the plain
/// keycap when the ship doesn't report it.
fn door_icon(which: &str, st: &State) -> &'static str {
    let v = st.section("vehicle").map(|v| &v["state"]);
    let (p, a, b, plain) = if which == "doors" {
        ("/doors/open_state", "doors_open", "doors_closed", "doors")
    } else {
        ("/doors/lock_state", "locks_unlocked", "locks_locked", "locks")
    };
    match v.filter(|v| has(v, p)).map(|v| i(v, p)) {
        Some(1) => a,
        Some(2) => b,
        _ => plain,
    }
}

/// The Landing gear display key: the same position pictures (no key press, so no binding tag).
fn gear_key(icons: &mut Icons, st: &State) -> RgbaImage {
    let (look, _) = func_look("gear", Show::Deploy("/flight/state/gear"), st);
    picture_key(icons, gear_icon(st), "GEAR", look, None, false)
}

/// True when the character is on foot or in EVA (the game's locomotion state).
fn on_foot(st: &State) -> bool {
    st.section("actor").map(|a| matches!(i(a, "/state/locomotion"), 1 | 2)).unwrap_or(false)
}

/// A picture key, or its name alone when the style has no such picture.
fn picture_key(icons: &mut Icons, icon: &str, title: &str, look: Look, count: Option<i64>, unbound: bool) -> RgbaImage {
    icons.picture(icon, look, count, unbound).unwrap_or_else(|| icons.face(&Face::Tile { name: String::new(), word: title.into(), lit: None, quiet: None }))
}

/// A Power key: on or off from the ship's power state; dimmed when the game doesn't send it.
fn power(icons: &mut Icons, which: &str, unbound: bool, st: &State) -> RgbaImage {
    let (_, title, _, field) = *power_key(which);
    let icon = if matches!(which, "engines" | "shields" | "weapons") { which } else { "power" };
    let look = match st.section("vehicle") {
        Some(v) if b(&v["state"], &format!("/power/{field}")) => Look::Lit,
        Some(v) if has(&v["state"], "/power") => Look::Unlit,
        _ => Look::Dim,
    };
    picture_key(icons, icon, title, look, None, unbound)
}

/// A Ship or On-foot function key: its picture in the live state.
fn func_key(icons: &mut Icons, action: &str, which: &str, unbound: bool, st: &State) -> RgbaImage {
    let (_, title, _, show) = *func(action, which);
    let (look, count) = func_look(which, show, st);
    let icon = match which {
        _ if action == "foot" => foot_icon(which),
        "gear" => gear_icon(st).to_string(),
        "vtol" => vtol_icon(st).to_string(),
        "doors" | "doorlocks" => door_icon(which, st).to_string(),
        "gimbals" if look == Look::Red => "gimbals_locked".into(), // the gun without the arc it swings through
        _ => ship_icon(which).to_string(),
    };
    picture_key(icons, &icon, title, look, count, unbound)
}

// ---------------------------------------------------------------- information keys

const GOOD: Option<[u8; 3]> = Some(crate::keyface::GREEN);
const NOTE: Option<[u8; 3]> = Some(crate::keyface::YELLOW);
const ALERT: Option<[u8; 3]> = Some(crate::keyface::RED);

/// The worse of two states.
fn worse(a: Option<[u8; 3]>, e: Option<&crate::smart::Eta>) -> Option<[u8; 3]> {
    match e.map(|e| e.level) {
        Some(crate::smart::Level::Red) => ALERT,
        Some(crate::smart::Level::Amber) if a != ALERT => NOTE,
        _ => a,
    }
}

/// What an information key shows: levels are round gauges, warnings lit tiles, the
/// rest readouts.
fn key_face(key: &Key, auto: &AutoProfile, sit: &Situation, st: &State) -> Face {
    let which = key.which.as_str();
    match key.action.as_str() {
        "auto" => {
            let label = autoprofile::STATES.iter().find(|(k, _)| sit.tags.contains(k)).map(|(_, l)| *l).unwrap_or("");
            let (big, sub, state) = if auto.paused {
                ("PAUSED".to_string(), "press to resume".to_string(), NOTE)
            } else if auto.idle() {
                (if auto.idle_profile.is_empty() { "IDLE".into() } else { auto.idle_profile.clone() }, "no telemetry".into(), None)
            } else if let Some(p) = auto.candidate_for(&key.device, sit) {
                (p.to_string(), label.to_string(), GOOD)
            } else {
                (if auto.rules.is_empty() { "no rules" } else { "no match" }.into(), label.to_string(), None)
            };
            let sub = if !auto.paused && auto.suggestion().is_some() { "rule idea: settings".into() } else { sub };
            readout("AUTO", big, "", sub, state, state)
        }
        "profile" => readout("PROFILE", if which.is_empty() { "choose".into() } else { which.into() }, "", String::new(), None, None),
        a => info_face(a, which, key.style == "gauge", st),
    }
}

fn readout(name: &str, big: String, unit: &str, sub: String, sub_col: Option<[u8; 3]>, state: Option<[u8; 3]>) -> Face {
    Face::Readout { name: name.into(), big, unit: unit.into(), sub, sub_col, graph: Vec::new(), bar: None, state }
}

/// The information keys (everything that follows the game rather than the deck).
fn info_face(action: &str, which: &str, gauge: bool, st: &State) -> Face {
    use crate::keyface::{BLUE, RED, VIOLET, YELLOW as AMBER};
    use crate::session::{dist, dur};
    let none = |n: &str| readout(n, "—".into(), "", String::new(), None, None);
    let by = |bad: bool, warn: bool| if bad { ALERT } else if warn { NOTE } else { GOOD };
    // at a very low level the key blinks: its colour goes out on the off beat
    let blink = |c: Option<[u8; 3]>, low: bool| if low && !st.flash_on { c.map(|c| c.map(|v| v / 3)) } else { c };
    match action {
        "vital" => {
            let (name, path) = match which {
                "oxygen" => ("OXYGEN", "/vitals/oxygen"),
                "food" => ("FOOD", "/vitals/hunger"),
                "water" => ("WATER", "/vitals/thirst"),
                "bodytemp" => ("BODY TEMP", "/vitals/body_temperature"),
                _ => ("HEALTH", "/vitals/health"),
            };
            let Some(a) = st.section("actor") else { return none(name) };
            if which == "bodytemp" {
                let t = f(a, &format!("{path}/current"));
                let e = st.ins.body_temp.as_ref();
                let state = worse(GOOD, e);
                // 33 to 41 degrees round the dial: normal sits in the middle
                return Face::Gauge { name: name.into(), value: format!("{t:.1}"), sub: e.map(|e| e.text.clone()).unwrap_or("°C".into()), frac: (t - 33.0) / 8.0, ring: state.filter(|s| Some(*s) != GOOD).unwrap_or(BLUE), state };
            }
            let x = frac(a, path);
            let e = st.ins.oxygen.as_ref().filter(|_| which == "oxygen");
            let state = worse(by(x < 0.25, x < 0.4), e);
            let state = blink(state, matches!(which, "food" | "water") && x <= FLASH_AT);
            let value = if matches!(which, "" | "health") { format!("{:.0}", f(a, &format!("{path}/current"))) } else { format!("{:.0}", x * 100.0) };
            Face::Gauge { name: name.into(), value, sub: e.map(|e| e.text.clone()).unwrap_or("%".into()), frac: x, ring: state.filter(|s| Some(*s) != GOOD).unwrap_or(BLUE), state }
        }
        "fuel" => {
            let qt = which == "quantum";
            let name = if qt { "QT FUEL" } else { "HYDROGEN" };
            let Some(v) = st.section("vehicle") else { return none(name) };
            let Some(x) = v.pointer(&format!("/state/flight/instruments/{}", if qt { "quantum_fuel" } else { "hydrogen_fuel" })).and_then(Value::as_f64).map(|x| x.clamp(0.0, 1.0)) else { return none(name) };
            let e = st.ins.hydrogen.as_ref().filter(|_| !qt);
            let state = worse(by(x < 0.2, x < 0.35), e);
            let ring = if state == ALERT { RED } else if qt { VIOLET } else if state == NOTE { AMBER } else { BLUE };
            let low = x <= FLASH_AT;
            let ring = blink(Some(ring), low).unwrap_or(ring);
            Face::Gauge { name: name.into(), value: format!("{:.0}", x * 100.0), sub: e.map(|e| e.text.clone()).unwrap_or("%".into()), frac: x, ring, state: blink(state, low) }
        }
        "warning" => {
            let key = if which.is_empty() { "radr" } else { which };
            let name = match key {
                "pwr" => "POWER",
                "wpn" => "WEAPONS",
                "thr" => "THRUSTERS",
                "shld" => "SHIELDS",
                "cool" => "COOLERS",
                "qdrv" => "QT DRIVE",
                "radr" => "RADAR",
                "prox" => "PROXIMITY",
                "hit" => "HIT",
                "misl" => "MISSILE",
                "boost" => "BOOST",
                "shaker" => "STICK SHAKER",
                k => k,
            };
            // the stick shaker (5.0 force feedback: G limit, stall) lights like a major warning
            let state = if key == "shaker" {
                match st.section("force_feedback").map(|ff| f(ff, "/stick_shaker")) {
                    Some(x) if x > 0.0 => 5,
                    Some(_) => 1,
                    None => 0,
                }
            } else {
                st.section("vehicle").map(|v| annunciator(&v["state"], key)).unwrap_or(0)
            };
            let on = !matches!(state, 3 | 5) || st.flash_on;
            let (lit, quiet) = match state {
                1 => (None, GOOD),
                3 | 4 if on => (NOTE, None),
                5 | 6 if on => (ALERT, None),
                _ => (None, None),
            };
            Face::Tile { name: name.to_uppercase(), word: key.to_uppercase(), lit, quiet }
        }
        "threat" => {
            if st.section("vehicle").is_none() && st.section("actor").is_none() {
                return Face::Tile { name: "THREAT".into(), word: "—".into(), lit: None, quiet: None };
            }
            let why = if st.ins.threat_reason.is_empty() { "THREAT".to_string() } else { st.ins.threat_reason.to_uppercase() };
            let (word, lit, quiet, name) = match st.ins.threat {
                crate::smart::Level::Calm => ("CALM", None, GOOD, "THREAT".into()),
                crate::smart::Level::Amber => ("ALERT", NOTE, None, why),
                crate::smart::Level::Red => ("DANGER", ALERT.filter(|_| st.flash_on), ALERT, why),
            };
            Face::Tile { name, word: word.into(), lit, quiet }
        }
        "environment" => {
            let name = match which {
                "radiation" => "RADIATION",
                "air" => "AIR",
                "gravity" => "GRAVITY",
                "pressure" => "PRESSURE",
                _ => "OUTSIDE",
            };
            let Some(a) = st.section("actor") else { return none(name) };
            match which {
                "radiation" => {
                    let r = f(a, "/environment/ambient_radiation_rate");
                    let s = by(false, r > 0.0);
                    readout(name, format!("{r:.2}"), "", if r > 0.0 { "exposed" } else { "clear" }.into(), s, s)
                }
                "air" => {
                    let ok = b(a, "/environment/breathable_atmosphere");
                    Face::Tile { name: if ok { "BREATHABLE" } else { "NOT BREATHABLE" }.into(), word: if ok { "AIR OK" } else { "NO AIR" }.into(), lit: ALERT.filter(|_| !ok), quiet: GOOD.filter(|_| ok) }
                }
                "gravity" => readout(name, format!("{:.2}", f(a, "/vitals/gravity")), "g", String::new(), None, None),
                "pressure" => readout(name, format!("{:.2}", f(a, "/vitals/pressure")), "", String::new(), None, None),
                _ => {
                    let t = f(a, "/environment/external_temperature");
                    let s = if t > 45.0 { ALERT } else if (10.0..=30.0).contains(&t) { GOOD } else { None };
                    readout(name, format!("{t:.0}").replace('-', "−"), "°C", String::new(), None, s)
                }
            }
        }
        "quantum" => {
            let name = "QUANTUM";
            let Some(v) = st.section("vehicle").map(|v| &v["state"]) else { return none(name) };
            let q = "/quantum_travel";
            if !has(v, q) {
                let last = st.sess.jumps.last().map(|j| format!("last {}", dur(j.secs))).unwrap_or_default();
                return if st.ins.quantum { readout(name, "JUMPING".into(), "", last, None, GOOD) } else { readout(name, "—".into(), "", last, None, None) };
            }
            let dest = v.pointer(&format!("{q}/destination/display_name")).and_then(Value::as_str).unwrap_or("").to_string();
            match i(v, &format!("{q}/state")) {
                4 => {
                    let d = v.pointer(&format!("{q}/remaining_distance_m")).and_then(Value::as_f64).map(dist);
                    let sub = [Some(dest).filter(|d| !d.is_empty()), d].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                    readout(name, dur(f(v, &format!("{q}/eta_seconds"))), "", sub, Some(VIOLET), GOOD)
                }
                3 => {
                    let spool = f(v, &format!("{q}/spool_ratio")).clamp(0.0, 1.0);
                    Face::Gauge { name: name.into(), value: format!("{:.0}", spool * 100.0), sub: "spooling".into(), frac: spool, ring: VIOLET, state: NOTE }
                }
                2 => readout(name, "READY".into(), "", dest, None, GOOD),
                5 => readout(name, "COOLDOWN".into(), "", dest, None, NOTE),
                _ => readout(name, "OFF".into(), "", dest, None, None),
            }
        }
        "contract" => {
            let c = "/state/tracked_contract/details";
            let name = "CONTRACT";
            let Some(a) = st.section("actor").filter(|a| has(a, c)) else { return readout(name, "No contract".into(), "", String::new(), None, None) };
            let (done, total) = (i(a, &format!("{c}/objectives_completed")), i(a, &format!("{c}/objectives_total")));
            let of = |p: &str| a.pointer(&format!("{c}/{p}")).and_then(Value::as_str).unwrap_or("").to_string();
            let what = Some(of("current_objective/text")).filter(|t| !t.is_empty()).unwrap_or_else(|| of("title"));
            match a.pointer(&format!("{c}/ends_at_unix_ms")).and_then(Value::as_i64) {
                Some(end) => {
                    let left = end / 1000 - crate::now_secs() as i64;
                    let s = by(left < 120, left < 600);
                    readout(name, if left <= 0 { "TIME UP".into() } else { dur(left as f64) }, "", if total > 0 { format!("{done}/{total} done") } else { what }, s, s)
                }
                None => readout(name, if total > 0 { format!("{done}/{total}") } else { "—".into() }, "", what, Some(BLUE), None),
            }
        }
        "location" => {
            let name = "LOCATION";
            let Some(a) = st.section("actor") else { return none(name) };
            let places: Vec<&str> = a
                .pointer("/state/location/hierarchy")
                .and_then(Value::as_array)
                .map(|h| h.iter().filter_map(|p| p.pointer("/display_name").and_then(Value::as_str)).filter(|n| !n.is_empty()).collect())
                .unwrap_or_default();
            let here = places.last().copied().unwrap_or("unknown").to_string();
            let crime = i(a, "/state/crime_stat");
            let (mut sub, mut s) = if crime > 0 {
                (format!("CRIME STAT {crime}"), ALERT)
            } else if b(a, "/state/location/armistice_zone") {
                ("ARMISTICE".into(), GOOD)
            } else {
                (places.len().checked_sub(2).map(|k| places[k].to_string()).unwrap_or_default(), None)
            };
            // a law change in the last seconds: says what, and blinks
            if let Some((kind, _)) = st.sess.law.filter(|(_, at)| at.elapsed() < LAW_FLASH) {
                let (t, c) = match kind {
                    "armistice_in" => ("ARMISTICE", GOOD),
                    "armistice_out" => ("LEFT ARMISTICE", NOTE),
                    "crime_up" => ("CRIME STAT UP", ALERT),
                    "crime_clear" => ("CRIME CLEARED", GOOD),
                    _ => ("CRIME STAT DOWN", NOTE),
                };
                (sub, s) = (t.into(), blink(c, true));
            }
            readout(name, here, "", sub, s, s)
        }
        "wallet" => {
            let bal = st.section("actor").and_then(|a| a.pointer("/state/uec_balance")).and_then(Value::as_i64).or(st.sess.wallet);
            let e = st.sess.earned();
            let (sub, c) = match e {
                0 => ("aUEC".to_string(), None),
                e if e > 0 => (format!("+{} session", short_money(e)), GOOD),
                e => (format!("{} session", short_money(e)), ALERT),
            };
            readout("WALLET", bal.map(short_money).unwrap_or("—".into()), "", sub, c, None)
        }
        "perf" => perf_face(which, gauge, st),
        _ => {
            let (word, s, sub) = if b(st.live, "/connected") {
                ("LIVE", GOOD, format!("{:.0} per second", f(st.live, "/rate")))
            } else if !has(st.snap, "/pid") {
                ("NO GAME", None, String::new())
            } else if st.snap.pointer("/game_telemetry/state").and_then(Value::as_str) == Some("up") {
                ("…", NOTE, "connecting".into())
            } else {
                ("OFF", NOTE, "telemetry off".into())
            };
            readout("LINK", word.into(), "", sub, None, s)
        }
    }
}

/// Ping, loss, frame rates, GPU, shard: a readout with the last minute's graph, or a round gauge.
fn perf_face(which: &str, gauge: bool, st: &State) -> Face {
    use crate::keyface::BLUE;
    let name = match which {
        "ping" => "PING",
        "loss" => "PACKET LOSS",
        "serverfps" => "SERVER FPS",
        "clientfps" => "FPS",
        "gpu" => "GPU / VRAM",
        "shard" => "SHARD",
        _ => "NETWORK",
    };
    let Some(d) = crate::smart::perf_block(st.live) else { return readout(name, "—".into(), "", "needs 5.0".into(), None, None) };
    let g = |p: &str| d.pointer(p).and_then(Value::as_f64).unwrap_or(0.0);
    let h = &st.ins.perf;
    let by = |bad: bool, warn: bool| if bad { ALERT } else if warn { NOTE } else { GOOD };
    let (ping, loss, sfps) = (g("/network/ping_ms"), g("/network/packet_loss_percent"), g("/server/fps"));
    // value, unit, line under it, how full the dial is, state, graph and its top
    let (value, unit, sub, full, state, graph, top): (String, &str, String, f64, _, &std::collections::VecDeque<f32>, f32) = match which {
        "ping" => (format!("{ping:.0}"), "ms", String::new(), ping / 250.0, by(ping >= 150.0, ping >= 80.0), &h.ping, 250.0),
        "loss" => (format!("{loss:.1}"), "%", String::new(), loss / 10.0, by(loss > 0.0, false), &h.loss, 10.0),
        "serverfps" => (format!("{sfps:.0}"), "", format!("{:.0} hitches", g("/server/hitch_count")), sfps / 60.0, by(sfps < 10.0, sfps < 20.0), &h.server_fps, 60.0),
        "clientfps" => {
            let x = g("/fps");
            (format!("{x:.0}"), "", format!("{:.1} ms", g("/frame_time_ms")), x / 120.0, by(x < 25.0, x < 45.0), &h.client_fps, 120.0)
        }
        "gpu" => {
            let (used, budget) = (g("/vram/used_mb"), g("/vram/budget_mb"));
            let x = if budget > 0.0 { used / budget } else { 0.0 };
            return if gauge {
                Face::Gauge { name: name.into(), value: format!("{:.1}", used / 1024.0), sub: format!("GB · {:.1} ms", g("/gpu_ms")), frac: x, ring: if x > 0.9 { crate::keyface::YELLOW } else { BLUE }, state: by(false, x > 0.9) }
            } else {
                Face::Readout { name: name.into(), big: format!("{:.1}", g("/gpu_ms")), unit: "ms".into(), sub: format!("{:.1} / {:.0} GB", used / 1024.0, budget / 1024.0), sub_col: None, graph: Vec::new(), bar: Some((x, if x > 0.9 { crate::keyface::YELLOW } else { BLUE })), state: by(false, x > 0.9) }
            };
        }
        "shard" => {
            let s = d.pointer("/shard_name").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("unknown");
            return readout(name, s.into(), "", st.sess.server_fps().map(|f| format!("avg {f:.0} fps")).unwrap_or_default(), None, None);
        }
        _ => {
            let low = sfps > 0.0;
            (format!("{ping:.0}"), "ms", format!("{loss:.1}% · {sfps:.0} fps"), ping / 250.0, by(loss > 2.0 || ping >= 150.0 || (low && sfps < 10.0), loss > 0.0 || ping >= 80.0 || (low && sfps < 20.0)), &h.ping, 250.0)
        }
    };
    if gauge {
        return Face::Gauge { name: name.into(), value, sub: if sub.is_empty() { unit.into() } else { sub }, frac: full, ring: state.unwrap_or(BLUE), state };
    }
    Face::Readout { name: name.into(), big: value, unit: unit.into(), sub, sub_col: None, graph: graph.iter().map(|v| v / top).collect(), bar: None, state }
}

// ---------------------------------------------------------------- drawing helpers

fn png_data_url(img: &RgbaImage) -> String {
    let mut png = Vec::new();
    let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    format!("data:image/png;base64,{}", base64(&png))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3))
}

/// Render sample keys to PNG files, in every style (`star-panel --opendeck-preview <dir>`):
/// <style>_ship_*, <style>_foot_*, <style>_info_*, and <style>_none_* (the game sending nothing).
pub fn preview(dir: &str) {
    let live = json!({
        "connected": true, "rate": 16.0,
        "sections": {
            "actor": { "stale": false, "data": { "vitals": {
                "health": { "current": 96.0, "max": 100.0 }, "oxygen": { "current": 1.0, "max": 1.0 },
                "hunger": { "current": 67.0, "max": 100.0 }, "thirst": { "current": 22.0, "max": 100.0 },
                "body_temperature": { "current": 36.5, "max": 100.0 }, "gravity": 0.98, "pressure": 1.0 },
                "environment": { "external_temperature": -32.0, "ambient_radiation_rate": 0.4, "breathable_atmosphere": false },
                "state": { "uec_balance": 1234567, "crime_stat": 0,
                    "location": { "hierarchy": [ { "display_name": "Stanton" }, { "display_name": "Hurston" }, { "display_name": "Lorville" } ], "armistice_zone": true },
                    "tracked_contract": { "details": { "title": "Bounty: Vanduul Scout", "objectives_completed": 2, "objectives_total": 5,
                        "current_objective": { "text": "Eliminate the target" }, "ends_at_unix_ms": 4_102_444_800_000_i64 } } } } },
            "vehicle": { "stale": false, "data": { "state": {
                "flight": { "state": { "is_landed": false, "gear": 1 }, "instruments": { "hydrogen_fuel": 0.95, "quantum_fuel": 0.15 } },
                "annunciators": { "radr": 6, "hit": 4, "pwr": 1 },
                "power": { "powerplants": true, "engines": true, "shield_generators": false },
                "lights_enabled": true, "doors": { "open_state": 1, "lock_state": 1 },
                "flight": { "state": { "is_landed": false, "gear": 1, "vtol": 3 }, "instruments": { "hydrogen_fuel": 0.95, "quantum_fuel": 0.15 },
                            "settings": { "ifcs_coupled": { "enabled": true, "active": false } } } } } },
            "weapons": { "stale": false, "data": { "settings": { "gimbals_locked": true }, "countermeasures": [ { "type": 1, "amount": 48 }, { "type": 2, "amount": 0 } ] } }
        }
    });
    let snap = json!({ "pid": 1, "game_telemetry": { "state": "up" } });
    let ins = crate::smart::Insights::default();
    let sess = crate::session::Session::new(false);
    let st = State { live: &live, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
    let _ = std::fs::create_dir_all(dir);
    let live50 = crate::telemetry::sample_50(false);
    let mut ins50 = crate::smart::Insights::default();
    ins50.update(&live50);
    let st50 = State { live: &live50, snap: &snap, flash_on: true, ins: &ins50, sess: &sess };
    let mut feet = live.clone();
    feet["sections"]["actor"]["data"]["state"]["locomotion"] = json!(1);
    let stf = State { live: &feet, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
    let nothing = json!({ "sections": {} });
    let st0 = State { live: &nothing, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
    let mut icons = Icons::new();
    for (style, _) in crate::deckstyle::STYLES {
        icons.style = style.to_string();
        let save = |img: RgbaImage, name: String| {
            let _ = img.save(format!("{dir}/{style}_{name}.png"));
        };
        for f in SHIP_FUNCS {
            save(func_key(&mut icons, "ship", f.0, false, &st), format!("ship_{}", f.0));
        }
        for f in FOOT_FUNCS {
            save(func_key(&mut icons, "foot", f.0, false, &stf), format!("foot_{}", f.0));
        }
        for p in POWER_KEYS {
            save(power(&mut icons, p.0, false, &st), format!("power_{}", p.0));
        }
        for (name, p) in [("off", json!({ "powerplants": false })), ("plant", json!({ "powerplants": true, "engines": false })), ("ready", json!({ "powerplants": true, "engines": true })), ("unknown", Value::Null)] {
            let lv = json!({ "sections": { "vehicle": { "stale": false, "data": { "state": { "type": 1, "power": p, "annunciators": { "thr": 0 } } } } } });
            let s = State { live: &lv, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
            save(func_key(&mut icons, "ship", "flightready", false, &s), format!("start_{name}_flightready"));
            save(power(&mut icons, "ship", false, &s), format!("start_{name}_power"));
        }
        // the moving parts in each position (1 up / flat / open, 2 and 4 moving, 3 down / vertical)
        for k in 1..=4 {
            let mut lv = live.clone();
            lv["sections"]["vehicle"]["data"]["state"]["flight"]["state"] = json!({ "gear": k, "vtol": k });
            lv["sections"]["vehicle"]["data"]["state"]["doors"] = json!({ "open_state": k, "lock_state": k });
            let s = State { live: &lv, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
            for w in ["gear", "vtol", "doors", "doorlocks"] {
                save(func_key(&mut icons, "ship", w, false, &s), format!("pos{k}_{w}"));
            }
        }
        for (a, w, v5) in [("vital", "health", false), ("vital", "oxygen", false), ("vital", "food", false), ("vital", "water", false), ("vital", "bodytemp", false), ("fuel", "hydrogen", false), ("fuel", "quantum", false),
                       ("warning", "radr", false), ("warning", "hit", false), ("warning", "pwr", false), ("warning", "misl", false), ("threat", "", true), ("environment", "outside", false), ("environment", "radiation", false),
                       ("environment", "air", false), ("environment", "gravity", false), ("quantum", "", true), ("contract", "", false), ("contract", "", true), ("location", "", false), ("location", "", true), ("wallet", "", false), ("link", "", false),
                       ("perf", "ping", true), ("perf", "net", true), ("perf", "clientfps", true), ("perf", "gpu", true), ("perf", "shard", true)] {
            let s = if v5 { &st50 } else { &st };
            save(icons.face(&info_face(a, w, false, s)), format!("info_{a}_{w}_{}", if v5 { 50 } else { 0 }));
            if a == "perf" {
                save(icons.face(&info_face(a, w, true, s)), format!("info_{a}_{w}_gauge"));
            }
            save(icons.face(&info_face(a, w, false, &st0)), format!("none_{a}_{w}"));
        }
        for w in ["lights", "gimbals", "doors", "gear"] {
            save(func_key(&mut icons, "ship", w, false, &st0), format!("none_{w}"));
        }
        save(func_key(&mut icons, "ship", "lights", true, &st), "unbound_lights".into());
    }
}

#[cfg(test)]
mod keys50_tests {

    use super::*;

    /// The Read terminal key in each state (SC_NETMON_FACES=<file.png>: and a picture of them).
    #[test]
    fn the_read_key_says_how_it_goes() {
        let states = [Value::Null, json!({ "state": "idle" }), json!({ "state": "choose" }), json!({ "state": "busy" }), json!({ "state": "done", "what": "5 ores" }), json!({ "state": "check", "what": "12 ores" }), json!({ "state": "no", "what": "not read" })];
        let mut icons = Icons::new();
        let faces: Vec<RgbaImage> = states.iter().map(|s| icons.face(&read_face(s))).collect();
        for (k, a) in faces.iter().enumerate() {
            assert!(faces[..k].iter().all(|b| b.as_raw() != a.as_raw()), "{} looks like another", states[k]);
        }
        if let Some(f) = std::env::var_os("SC_NETMON_FACES") {
            let (w, h) = faces[0].dimensions();
            let mut all = RgbaImage::new(w * faces.len() as u32, h);
            for (k, a) in faces.iter().enumerate() {
                image::imageops::replace(&mut all, a, (w * k as u32) as i64, 0);
            }
            all.save(f).unwrap();
        }
    }

    #[test]
    fn grouped_actions_resolve() {
        let r = |a: &str, w: &str| { let (x, y) = resolve(a, w); (x, y) };
        assert_eq!(r("ship", "pwr_engines"), ("power".into(), "engines".into()));
        assert_eq!(r("ship", "gear"), ("ship".into(), "gear".into()));
        assert_eq!(r("status", "quantum"), ("fuel".into(), "quantum".into()));
        assert_eq!(r("status", "radr"), ("warning".into(), "radr".into()));
        assert_eq!(r("character", "radiation"), ("environment".into(), "radiation".into()));
        assert_eq!(r("character", "water"), ("vital".into(), "water".into()));
        assert_eq!(r("info", "wallet"), ("wallet".into(), String::new()));
        assert_eq!(r("connection", "link"), ("link".into(), String::new()));
        assert_eq!(r("connection", "serverfps"), ("perf".into(), "serverfps".into()));
        assert_eq!(r("fuel", "hydrogen"), ("fuel".into(), "hydrogen".into())); // old keys unchanged
    }

    /// Every on-foot function has its keycap, a settings-page entry and a default key; it works on foot and dims in a seat.
    #[test]
    fn foot_functions_complete() {
        let pi = include_str!("../opendeck/com.scforge.netmon.sdPlugin/pi/foot.html");
        let mfd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/mfd");
        for (id, _, act, _) in FOOT_FUNCS {
            assert!(mfd.join(format!("{}.webp", foot_icon(id))).exists(), "no keycap for {id}");
            assert!(pi.contains(&format!("value=\"{id}\"")), "{id} missing from foot.html");
            assert!(crate::keys::DEFAULTS.iter().any(|(a, _)| a == act), "{act} has no default entry");
        }
        let actor = |loco: i64| json!({ "sections": { "actor": { "stale": false, "data": { "state": { "locomotion": loco } } } } });
        let snap = json!({});
        let ins = crate::smart::Insights::default();
        let sess = crate::session::Session::new(false);
        let (walking, seated) = (actor(1), actor(3));
        let st = State { live: &walking, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
        assert_eq!(func_look("crouch", Show::OnFoot, &st).0, Look::Plain);
        let st = State { live: &seated, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
        assert_eq!(func_look("crouch", Show::OnFoot, &st).0, Look::Dim);
    }

    /// Colour means state: what the game reports, and nothing it doesn't.
    #[test]
    fn keys_show_what_the_game_reports() {
        let snap = json!({});
        let ins = crate::smart::Insights::default();
        let sess = crate::session::Session::new(false);
        let look = |state: Value, weapons: Value, which: &str| {
            let live = json!({ "sections": { "vehicle": { "stale": false, "data": { "state": state } }, "weapons": { "stale": weapons.is_null(), "data": weapons } } });
            let st = State { live: &live, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
            func_look(which, ship_func(which).3, &st)
        };
        let gear = |k: i64| look(json!({ "flight": { "state": { "gear": k, "vtol": k } } }), Value::Null, "gear").0;
        assert_eq!([gear(1), gear(2), gear(3), gear(4), gear(0)], [Look::Green, Look::Amber, Look::Red, Look::Amber, Look::Dim]);
        let vtol = |k: i64| look(json!({ "flight": { "state": { "vtol": k } } }), Value::Null, "vtol").0;
        assert_eq!([vtol(1), vtol(2), vtol(3)], [Look::Red, Look::Amber, Look::Green]);
        let doors = |k: i64| look(json!({ "doors": { "open_state": k, "lock_state": k } }), Value::Null, "doors").0;
        assert_eq!([doors(0), doors(1), doors(2)], [Look::Dim, Look::Amber, Look::Green]);
        assert_eq!(look(json!({ "lights_enabled": false }), Value::Null, "lights").0, Look::Unlit);
        assert_eq!(look(json!({}), Value::Null, "lights").0, Look::Dim, "not reported isn't off");
        assert_eq!(look(json!({}), json!({ "settings": { "gimbals_locked": true } }), "gimbals").0, Look::Red);
        assert_eq!(look(json!({}), json!({ "settings": { "gimbals_locked": false } }), "gimbals").0, Look::Green);
        assert_eq!(look(json!({}), json!({ "countermeasures": [{ "type": 1, "amount": 0 }] }), "decoy"), (Look::Red, Some(0)));
        assert_eq!(look(json!({}), Value::Null, "decoy"), (Look::Dim, None));
        assert_eq!(look(json!({}), Value::Null, "atc").0, Look::Plain, "a key that only presses has no state");
        // no ship at all
        let none = json!({ "sections": {} });
        let st = State { live: &none, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
        assert_eq!(func_look("atc", Show::Tap, &st).0, Look::Dim);
        // low levels: yellow, red, and blinking when nearly empty
        let face = |x: f64, on: bool| {
            let live = json!({ "sections": { "vehicle": { "stale": false, "data": { "state": { "flight": { "instruments": { "hydrogen_fuel": x } } } } } } });
            match info_face("fuel", "hydrogen", false, &State { live: &live, snap: &snap, flash_on: on, ins: &ins, sess: &sess }) {
                Face::Gauge { state, value, .. } => (state, value),
                f => panic!("{f:?}"),
            }
        };
        assert_eq!([face(0.9, true).0, face(0.3, true).0, face(0.18, true).0], [GOOD, NOTE, ALERT]);
        assert_eq!(face(0.1, true), (ALERT, "10".into()));
        assert_ne!(face(0.1, false).0, ALERT);
        assert_eq!(face(0.9, false).0, GOOD);
    }

    /// The info keys draw something other than their "no data" picture from a 5.0 frame.
    #[test]
    fn info_keys_use_50_data() {
        let live = crate::telemetry::sample_50(true);
        let snap = json!({});
        let mut ins = crate::smart::Insights::default();
        ins.update(&live);
        let mut sess = crate::session::Session::new(false);
        sess.update(&live, &ins);
        let st = State { live: &live, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
        let empty = json!({ "sections": {} });
        let ins0 = crate::smart::Insights::default();
        let sess0 = crate::session::Session::new(false);
        let st0 = State { live: &empty, snap: &snap, flash_on: true, ins: &ins0, sess: &sess0 };
        for action in ["quantum", "contract", "location", "wallet", "threat", "perf"] {
            let show = |s: &State| format!("{:?}", info_face(action, "", false, s));
            assert_ne!(show(&st), show(&st0), "{action} key ignores the 5.0 data");
        }
    }
}

#[cfg(test)]
mod telemetry_5_0_keys {
    use super::*;

    fn state_of(live: &Value, f: impl FnOnce(&State) -> bool) -> bool {
        let snap = Value::Null;
        let ins = crate::smart::Insights::default();
        let sess = crate::session::Session::new(false);
        let st = State { live, snap: &snap, flash_on: true, ins: &ins, sess: &sess };
        f(&st)
    }

    #[test]
    fn stick_shaker_and_g_safe_off_by_boost() {
        let live = |shake: f64, boost_off: bool| json!({ "sections": {
            "vehicle": { "stale": false, "data": { "state": { "flight": { "settings": {
                "ifcs_g_safe": { "enabled": true, "active": true }, "ifcs_g_safe_disabled_by_boost": boost_off } } } } },
            "force_feedback": { "stale": false, "data": { "stick_shaker": shake, "gunfire": 0.0 } } } });
        let lit = |l: &Value| state_of(l, |st| matches!(info_face("warning", "shaker", false, st), Face::Tile { lit: Some(_), .. }));
        assert!(!lit(&live(0.0, false)), "quiet stick");
        assert!(lit(&live(0.6, false)), "shaking");
        let gsafe = |l: &Value| state_of(l, |st| matches!(func_look("gsafe", Show::Assist("ifcs_g_safe"), st).0, Look::Amber));
        assert!(!gsafe(&live(0.0, false)));
        assert!(gsafe(&live(0.0, true)), "boost switched G-safe off");
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Vec<(String, Vec<u16>, Instant)>>>);
    impl KeySink for Recorder {
        fn press(&mut self, codes: &[u16]) {
            self.0.lock().unwrap().push(("down".into(), codes.to_vec(), Instant::now()));
        }
        fn release(&mut self, codes: &[u16]) {
            self.0.lock().unwrap().push(("up".into(), codes.to_vec(), Instant::now()));
        }
    }

    fn input(rec: &Recorder) -> Input {
        Input { keyboard: Some(Box::new(rec.clone())), bindings: Bindings::new(None), held: HashMap::new(), taps: Default::default(), tap_down: None, tap_next: None, hold_until: HashMap::new(), startup: None, ready_pressed: None, engines_next: None, voice: Default::default(), voice_state: Value::Null, reader: Default::default(), reader_state: Value::Null, actions: crate::actions::GameActions::idle(), charging: HashMap::new() }
    }

    /// Run the tap queue until it is empty (or a time limit), as the plugin loop does.
    fn pump_out(inp: &mut Input) {
        let until = Instant::now() + Duration::from_secs(3);
        while inp.tapping() && Instant::now() < until {
            inp.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The game's own actions where it offers them; keys for the rest and for what it won't take.
    #[test]
    fn game_actions_first_then_keys() {
        use crate::actions::{fake, for_test};
        let game = Arc::new(fake::Game {
            actions: vec![("v_lights", false), ("v_invoke_ping", true), ("v_toggle_landing_system", false)],
            answers: vec![("v_toggle_landing_system", crate::telemetry::pb::TriggerGameActionStatus::UnknownAction)],
            ..Default::default()
        });
        let rec = Recorder::default();
        let mut inp = input(&rec);
        inp.actions = for_test(fake::serve(Arc::clone(&game)), true, Some(true), None);
        let calls = || game.calls.lock().unwrap().clone();
        // offered, a tap: the game does it as the deck key goes down; no key
        assert!(inp.press("k1", "v_lights"));
        inp.up("k1");
        // offered and holdable: sent when the deck key comes up, held as long
        assert!(inp.press("k2", "v_invoke_ping"));
        std::thread::sleep(Duration::from_millis(450));
        inp.up("k2");
        inp.actions.wait_outcomes(0);
        std::thread::sleep(Duration::from_millis(300));
        let c = calls();
        assert_eq!(c[0], ("v_lights".to_string(), None));
        assert_eq!(c[1].0, "v_invoke_ping");
        assert!(c[1].1.is_some_and(|ms| (450..1000).contains(&ms)), "{:?}", c[1]);
        assert!(rec.0.lock().unwrap().is_empty(), "no key went");
        // not offered: its key, held with the deck key
        assert!(inp.press("k3", "v_power_toggle"));
        inp.up("k3");
        assert_eq!(rec.0.lock().unwrap().len(), 2, "down and up of U");
        // offered, but the game says it doesn't know it: one tap of its key instead
        assert!(inp.press("k4", "v_toggle_landing_system"));
        let until = Instant::now() + Duration::from_secs(4);
        let mut alerts = Vec::new();
        while rec.0.lock().unwrap().len() < 4 && Instant::now() < until {
            alerts.extend(inp.answers());
            inp.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(alerts.is_empty(), "{alerts:?}");
        let ev = rec.0.lock().unwrap().clone();
        assert_eq!(ev.len(), 4);
        assert_eq!(ev[2].1, keys::parse_combo("n").unwrap());
        assert_eq!(inp.actions.offers("v_toggle_landing_system"), None, "its key from now on");
    }

    #[test]
    fn screen_tap_holds_the_max_key_long_enough() {
        // tapping a power dial's screen: "max shields" is F7 held past the game's 0.25 s
        let (game, dur, _) = strip::dial_tap("pips_shields").unwrap();
        let rec = Recorder::default();
        let mut inp = input(&rec);
        let codes = keys::parse_combo(&inp.bindings.keyboard(game).unwrap()).unwrap();
        assert!(inp.hold_for("d1", game, dur));
        inp.expire();
        assert_eq!(rec.0.lock().unwrap().len(), 1, "still held right after the tap");
        let until = Instant::now() + Duration::from_secs(2);
        while rec.0.lock().unwrap().len() < 2 && Instant::now() < until {
            inp.expire();
            std::thread::sleep(Duration::from_millis(10));
        }
        let ev = rec.0.lock().unwrap().clone();
        assert_eq!(ev.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["down", "up"]);
        assert_eq!(ev[0].1, codes);
        let held = ev[1].2.duration_since(ev[0].2);
        assert!(held >= Duration::from_millis(300) && held < Duration::from_millis(700), "{held:?}");
        assert!(strip::dial_tap("zoom").is_none());
    }

    #[test]
    fn dial_clicks_tap_once_each_with_a_gap() {
        let rec = Recorder::default();
        let mut inp = input(&rec);
        inp.queue_taps("d1", 1, &[64], 3); // F6, three clicks right
        pump_out(&mut inp);
        let ev = rec.0.lock().unwrap().clone();
        let kinds: Vec<&str> = ev.iter().map(|(k, _, _)| k.as_str()).collect();
        assert_eq!(kinds, ["down", "up", "down", "up", "down", "up"], "one tap per click, never overlapping");
        for w in ev.chunks(2) {
            assert!(w[1].2.duration_since(w[0].2) >= MIN_PRESS, "each tap held long enough for the game");
        }
        for k in 1..3 {
            assert!(ev[2 * k].2.duration_since(ev[2 * k - 1].2) >= TAP_GAP, "a gap between taps");
        }
    }

    #[test]
    fn a_fast_spin_is_capped_and_reversing_drops_waiting_clicks() {
        let rec = Recorder::default();
        let mut inp = input(&rec);
        inp.queue_taps("d1", 1, &[64], 40);
        assert_eq!(inp.taps.len(), TAP_CAP);
        // turning back: the waiting right-clicks go, the left-clicks follow at once
        inp.queue_taps("d1", -1, &[65], 2);
        assert!(inp.taps.iter().all(|(_, d, _)| *d == -1));
        assert_eq!(inp.taps.len(), 2);
        // another dial's clicks are left alone; a removed dial's are dropped
        inp.queue_taps("d2", 1, &[66], 1);
        inp.drop_taps("d1");
        assert_eq!(inp.taps.len(), 1);
        pump_out(&mut inp);
        // nothing left held
        let ev = rec.0.lock().unwrap().clone();
        assert_eq!(ev.iter().filter(|(k, _, _)| k == "down").count(), ev.iter().filter(|(k, _, _)| k == "up").count());
    }

    #[test]
    fn every_dial_key_is_a_known_game_action() {
        let known = |a: &str| keys::DEFAULTS.iter().any(|(x, _)| *x == a);
        for f in strip::DIAL_FUNCS {
            assert!(known(f.left) && known(f.right), "{}: {} / {}", f.which, f.left, f.right);
            assert!(f.instead.is_none_or(|(a, _)| known(a)), "{}", f.which);
            if let Some(p) = f.press {
                assert!(known(p), "{}: press {p}", f.which);
            }
        }
    }

    /// Wheel controls go out as wheel notches; "previous target" falls back until it has a key.
    #[test]
    fn dials_send_the_wheel_and_the_stand_in() {
        let mut b = Bindings::new(None);
        let dial = |w: &str| Dial { readout: false, which: w.into(), look: String::new(), page: 0, step: 0, step_at: None, last: None };
        assert_eq!(dial("speedlimit").click(true, &mut b), Some(vec![56, keys::WHEEL_UP]));
        assert_eq!(dial("weapongroup").click(true, &mut b), Some(vec![keys::WHEEL_DOWN]));
        assert_eq!(dial("target").click(true, &mut b), keys::parse_combo("5"));
        assert_eq!(dial("target").click(false, &mut b), keys::parse_combo("4"), "attackers, until previous has a key");
        assert_eq!(dial("missiles").click(false, &mut b), None);
        assert_eq!(dial("weapon").click(true, &mut b), None);
    }

    /// The deck's hands with no key for the game's own Flight Ready.
    fn no_flight_ready(rec: &Recorder) -> Input {
        let mut inp = input(rec);
        inp.bindings.unbind(FLIGHT_READY);
        inp
    }

    /// The ship's state as the MOLE sent it on 2026-12-28, and what the key shows and presses.
    #[test]
    fn flight_ready_starts_the_ship_and_never_turns_it_off() {
        let ship = |power: Value, thr: i64| json!({ "sections": { "vehicle": { "stale": false, "data": { "state": { "type": 1, "power": power, "annunciators": { "thr": thr } } } } } });
        let on = |plant: bool, engines: bool| json!({ "powerplants": plant, "engines": engines });
        let (snap, ins, sess) = (json!({}), crate::smart::Insights::default(), crate::session::Session::default());
        let look = |live: &Value| func_look("flightready", Show::Ready, &State { live, snap: &snap, flash_on: true, ins: &ins, sess: &sess }).0;
        let keys = |_: &str| false;
        let game = |_: &str| true;

        let cold = ship(on(false, false), 2);
        assert_eq!((look(&cold), ready_press(startup(&cold), false, keys)), (Look::Unlit, Ready::Toggle("v_power_toggle")));
        assert_eq!(ready_press(startup(&cold), false, game), Ready::Set("v_power_set_on"));
        let called = ship(json!({ "powerplants": false, "standby": true, "engines": false }), 2);
        assert_eq!((look(&called), ready_press(startup(&called), false, keys), ready_press(startup(&called), false, game)), (Look::Unlit, Ready::Toggle("v_power_toggle"), Ready::Toggle("v_power_toggle")));
        // the game's own, one tap for both: only on a ship that's off
        for live in [&cold, &called] {
            assert_eq!((ready_press(startup(live), true, keys), ready_press(startup(live), true, game)), (Ready::Toggle(FLIGHT_READY), Ready::Toggle(FLIGHT_READY)));
        }
        let left_running = ship(on(true, false), 2);
        for (live, does) in [(&left_running, Ready::Toggle("v_power_toggle_thrusters")), (&ship(on(true, true), 1), Ready::AlreadyOn), (&Value::Null, Ready::Unsure)] {
            assert_eq!(ready_press(startup(live), true, keys), does);
        }
        assert_eq!((look(&left_running), ready_press(startup(&left_running), false, keys)), (Look::Amber, Ready::Toggle("v_power_toggle_thrusters")));
        assert_eq!(ready_press(startup(&left_running), false, game), Ready::Set("v_power_set_thrusters_on"));
        // the engine light goes first, the power data two seconds later
        for live in [ship(on(true, false), 6), ship(on(true, false), 1), ship(on(true, true), 1)] {
            assert_eq!((look(&live), ready_press(startup(&live), false, keys), ready_press(startup(&live), false, game)), (Look::Lit, Ready::AlreadyOn, Ready::AlreadyOn));
        }
        // a ground vehicle that never reports engines
        let mut rover = left_running.clone();
        rover["sections"]["vehicle"]["data"]["state"]["type"] = json!(2);
        assert_eq!((look(&rover), ready_press(startup(&rover), false, keys)), (Look::Lit, Ready::AlreadyOn));
        // nothing said about power, or an old frame: no key is pressed on a guess
        let mut old = cold.clone();
        old["sections"]["vehicle"]["stale"] = json!(true);
        for live in [ship(Value::Null, 2), old, Value::Null] {
            assert_eq!((look(&live), ready_press(startup(&live), false, keys)), (Look::Dim, Ready::Unsure));
            assert_eq!(ready_press(startup(&live), false, game), Ready::Set("v_power_set_on"));
        }
    }

    /// Pressing again before the game has reported the engines must not switch them off.
    #[test]
    fn flight_ready_twice_is_one_toggle() {
        let rec = Recorder::default();
        let mut inp = no_flight_ready(&rec);
        let downs = |rec: &Recorder| rec.0.lock().unwrap().iter().filter(|e| e.0 == "down").map(|e| e.1.clone()).collect::<Vec<_>>();
        let (power, engines) = (keys::parse_combo("u").unwrap(), keys::parse_combo("i").unwrap());
        inp.startup = Some(Startup::Off);
        assert_eq!((inp.flight_ready("k"), inp.flight_ready("k")), (Some(true), Some(false)));
        inp.startup = Some(Startup::Plant); // just switched on: the next press starts the engines
        assert_eq!((inp.flight_ready("k"), inp.flight_ready("k")), (Some(true), Some(false)));
        inp.ready_pressed = None; // later, sat down in a ship left running
        assert_eq!(inp.flight_ready("k"), Some(true));
        inp.up("k");
        let engines_twice = [engines.clone(), engines];
        inp.startup = Some(Startup::Ready);
        assert_eq!(inp.flight_ready("k"), Some(false));
        inp.startup = None;
        assert_eq!(inp.flight_ready("k"), None);
        assert_eq!(downs(&rec), [vec![power], engines_twice.to_vec()].concat());
    }

    /// One press: the power, then the engines by themselves when the ship reports it; once only.
    #[test]
    fn flight_ready_goes_on_to_the_engines() {
        let (power, engines) = (keys::parse_combo("u").unwrap(), keys::parse_combo("i").unwrap());
        let downs = |rec: &Recorder| rec.0.lock().unwrap().iter().filter(|e| e.0 == "down").map(|e| e.1.clone()).collect::<Vec<_>>();
        for from in [Startup::Off, Startup::Standby] {
            let rec = Recorder::default();
            let mut inp = no_flight_ready(&rec);
            let see = |inp: &mut Input, s| { inp.startup = s; inp.engines_follow(); };
            see(&mut inp, Some(from));
            assert_eq!(inp.flight_ready("k"), Some(true));
            see(&mut inp, Some(from)); // not reported yet
            see(&mut inp, Some(Startup::Plant)); // the deck key is still down
            assert_eq!(downs(&rec), [power.clone()]);
            inp.up("k");
            for _ in 0..3 {
                see(&mut inp, Some(Startup::Plant));
            }
            assert_eq!(inp.flight_ready("k"), Some(false), "a press while they start undoes nothing");
            see(&mut inp, Some(Startup::Ready));
            std::thread::sleep(MIN_PRESS);
            inp.expire();
            assert_eq!(downs(&rec), [power.clone(), engines.clone()]);
            assert!(inp.held.is_empty(), "nothing stays down");
        }
        // left the ship, engines already on, too late, or power that Flight ready didn't turn on
        for (seen, late, pressed) in [(None, false, true), (Some(Startup::Ready), false, true), (Some(Startup::Plant), true, true), (Some(Startup::Plant), false, false)] {
            let rec = Recorder::default();
            let mut inp = no_flight_ready(&rec);
            inp.startup = Some(Startup::Off);
            if pressed {
                assert_eq!(inp.flight_ready("k"), Some(true));
                inp.up("k");
            }
            if late {
                inp.engines_next.as_mut().unwrap().1 = Instant::now().checked_sub(ENGINES_FOLLOW + Duration::from_secs(1)).unwrap();
            }
            for s in [seen, Some(Startup::Plant)] {
                inp.startup = s;
                inp.engines_follow();
            }
            assert_eq!(downs(&rec).len(), pressed as usize, "{seen:?} late {late}");
        }
    }

    /// The game's own Flight Ready: one tap, and nothing after it that could undo it.
    #[test]
    fn flight_ready_is_the_games_own_where_it_has_a_key() {
        let rec = Recorder::default();
        let mut inp = input(&rec);
        inp.startup = Some(Startup::Standby);
        assert_eq!(inp.flight_ready("k"), Some(true));
        inp.up("k");
        for s in [Startup::Standby, Startup::Plant, Startup::Plant, Startup::Ready] {
            inp.startup = Some(s);
            inp.engines_follow();
            assert_eq!(inp.flight_ready("k"), Some(false), "{s:?}");
        }
        let downs = || rec.0.lock().unwrap().iter().filter(|e| e.0 == "down").map(|e| e.1.clone()).collect::<Vec<_>>();
        assert_eq!(downs(), [keys::parse_combo("ralt+r").unwrap()]);
        // only the power came on: a later press starts the engines
        inp.startup = Some(Startup::Plant);
        inp.ready_pressed.as_mut().unwrap().1 = Instant::now().checked_sub(ENGINES_FOLLOW).unwrap();
        assert_eq!(inp.flight_ready("k"), Some(true));
        assert_eq!(downs()[1], keys::parse_combo("i").unwrap());
    }

    /// A recording (SC_REPLAY=<file>, of record_the_ship or of whole frames): each change of the Flight ready key.
    #[test]
    #[ignore = "needs a recording"]
    fn flight_ready_through_a_recording() {
        let (mut last, mut t0) = (None, None);
        for l in std::fs::read_to_string(std::env::var("SC_REPLAY").unwrap()).unwrap().lines() {
            let r: Value = serde_json::from_str(l).unwrap();
            let veh = r.pointer("/v/sections/vehicle").cloned().unwrap_or_else(|| match r.get("s") {
                Some(x) => json!({ "stale": false, "data": { "state": { "type": 1, "class_name": x["class"], "power": x["power"], "annunciators": x["lights"] } } }),
                None => Value::Null,
            });
            let mut live = json!({ "sections": { "vehicle": veh } });
            if let Some(st) = live.pointer_mut("/sections/vehicle/data/state").and_then(Value::as_object_mut) {
                crate::telemetry::settle_power(st);
            }
            let now = startup(&live);
            let t = r["t"].as_f64().unwrap();
            let t0 = *t0.get_or_insert(t);
            if last != Some(now) {
                println!("{:7.1} s  {:<16} {now:?}", t - t0, live.pointer("/sections/vehicle/data/state/class_name").and_then(Value::as_str).unwrap_or("-"));
                last = Some(now);
            }
        }
    }

    #[test]
    fn hold_mirrors_the_deck_key() {
        let rec = Recorder::default();
        let mut inp = input(&rec);
        // held for 300 ms: the game key is held for 300 ms (decoy burst needs > 250 ms)
        assert!(inp.down("decoy", vec![35])); // H
        std::thread::sleep(Duration::from_millis(300));
        inp.up("decoy");
        let log = rec.0.lock().unwrap().clone();
        assert_eq!(log.len(), 2);
        assert_eq!((log[0].0.as_str(), log[1].0.as_str()), ("down", "up"));
        assert!(log[1].2.duration_since(log[0].2) >= Duration::from_millis(290));
    }

    #[test]
    fn quick_tap_is_held_long_enough() {
        let rec = Recorder::default();
        let mut inp = input(&rec);
        inp.down("lights", vec![38]);
        inp.up("lights"); // released straight away
        let log = rec.0.lock().unwrap().clone();
        assert!(log[1].2.duration_since(log[0].2) >= MIN_PRESS);
    }

    #[test]
    fn nothing_stays_held() {
        let rec = Recorder::default();
        let mut inp = input(&rec);
        inp.down("a", vec![100, 38]); // RAlt+L
        inp.down("a", vec![100, 38]); // second down without an up: first is released first
        inp.down("b", vec![35]);
        inp.release_all(); // OpenDeck went away
        let log = rec.0.lock().unwrap().clone();
        let downs = log.iter().filter(|e| e.0 == "down").count();
        let ups = log.iter().filter(|e| e.0 == "up").count();
        assert_eq!(downs, ups);
        assert!(inp.held.is_empty());
        // key-up for a key that isn't held does nothing
        inp.up("nope");
        assert_eq!(rec.0.lock().unwrap().len(), log.len());
    }
}
