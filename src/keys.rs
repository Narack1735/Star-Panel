//! Key presses for OpenDeck keys: a virtual keyboard on /dev/uinput, and the game's keyboard
//! bindings (defaults built in, your keyboard rebinds read from actionmaps.xml).
//!
//! One tap per key press, nothing more: modifiers down, key down, ~40 ms, key up, modifiers up.
//! Key presses go to whichever window has focus, like any keyboard.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

/// Default keyboard bindings for the actions the keys use (from defaultProfile.xml, 4.10.3 LIVE).
pub(crate) const DEFAULTS: &[(&str, &str)] = &[
    ("v_power_toggle", "u"),
    ("v_power_toggle_thrusters", "i"),
    ("v_power_toggle_shields", "o"),
    ("v_power_toggle_weapons", "p"),
    // ship functions (unbound by default where the game ships no keyboard key)
    ("v_toggle_landing_system", "n"),
    ("v_vtol_toggle", "k"),
    ("v_ifcs_reset_gmeter_max", "ralt+c"),
    // ground vehicles
    ("v_horn", "space"),
    ("v_brake", "x"),
    ("v_boost", "lshift"),
    ("v_mgv_switch_brake_on_idle", "c"),
    ("v_lock_rotation", "rshift"),
    ("v_view_cycle_fwd", "f4"),
    ("v_view_freelook_mode", "z"),
    ("v_view_zoom_in", ""),
    ("v_view_zoom_out", ""),
    ("v_view_look_behind", "comma"),
    // on-foot functions (game defaults; emotes are unbound unless you bind them)
    ("mobiglas", "f1"),
    ("v_starmap", "f2"),
    ("notification_accept", "lbracket"),
    ("notification_decline", "rbracket"),
    ("pc_pit_inventory", "i"),
    ("toggle_flashlight", "t"),
    ("toggleEquipHelmet", "ralt+h"),
    ("toggleAttachHelmet", "lalt+h"), // helmet from / to its attach point on the armour
    ("visor_wipe", "lalt+x"),
    ("thirdperson", "f4"),
    ("pc_personal_thought", "lalt+f"),
    ("pc_interaction_mode", "f"),
    ("pc_pit_emotes", ""),
    ("ship_recall", ""),
    ("dismiss_corpse_marker", ""),
    ("crouch", "c"),
    ("prone", "lctrl"),
    ("walk", ""),
    ("select_primary_pit", "1"),
    ("select_secondary_pit", "2"),
    ("select_sidearm_pit", "3"),
    ("select_meleeweapon_pit", "v"),
    ("select_gadget_pit", "5"),
    ("selectUnarmedCombat", "6"),
    ("reload", "r"),
    ("holster", "r"),
    ("weapon_change_firemode", "b"),
    ("toggle_lowered", "lalt+r"),
    ("weapon_auxiliary_action", "u"),
    ("customize", "j"),
    ("weapon_zeroing_increase", "pgup"),
    ("weapon_zeroing_decrease", "pgdn"),
    ("ammoRepool", "lalt+1"),
    ("nextweapon", ""),
    ("prevweapon", ""),
    ("inspect", ""),
    ("drop", ""),
    ("pc_qs_grenades", "g"),
    ("pc_qs_consumables", "4"),
    ("downedRevivalRequest", "m"),
    ("v_transform_cycle", "lalt+k"),
    ("v_lights", "l"),
    ("v_toggle_all_doors", ""),
    ("v_toggle_all_doorlocks", ""),
    ("v_ifcs_vector_decoupling_toggle", "c"),
    ("v_ifcs_speed_limiter_toggle", ""),
    ("v_ifcs_proximity_assist_toggle", ""),
    ("v_ifcs_toggle_esp", ""),
    ("v_light_amplification_toggle", "ralt+l"),
    ("v_weapon_gimbals_state_toggle", "g"),
    ("v_weapon_staggered_fire_toggle", ""),
    ("v_weapon_countermeasure_decoy_launch", "h"),
    ("v_weapon_countermeasure_noise_launch", "j"),
    ("v_weapon_countermeasure_decoy_burst_increase", "ralt+h"),
    ("v_weapon_countermeasure_decoy_burst_decrease", "lalt+h"),
    ("v_flightready", "ralt+r"),
    ("v_toggle_scan_mode", "v"),
    ("v_ifcs_throttle_swap_mode", "lalt+c"),
    ("v_master_mode_cycle_long", "b"),
    ("v_atc_request", "lalt+n"),
    ("v_autoland", "n"),
    ("v_toggle_docking_request", "ralt+n"),
    ("v_toggle_all_portlocks", "ralt+k"),
    ("v_engineering_assignment_engine_increase", "f6"),
    ("v_engineering_assignment_engine_decrease", "lalt+f6"),
    ("v_engineering_assignment_shields_increase", "f7"),
    ("v_engineering_assignment_shields_decrease", "lalt+f7"),
    ("v_engineering_assignment_weapons_increase", "f5"),
    ("v_engineering_assignment_weapons_decrease", "lalt+f5"),
    ("v_engineering_assignment_reset", "f8"),
    // "max" is the increase key held a quarter second (onHold, holdTriggerDelay 0.25)
    ("v_engineering_assignment_engine_max", "f6"),
    ("v_engineering_assignment_shields_max", "f7"),
    ("v_engineering_assignment_weapons_max", "f5"),
    ("v_power_throttle_up", "f10"),
    ("v_power_throttle_down", "f9"),
    ("v_invoke_ping", "tab"),
    ("v_target_unlock", "lalt+t"),
    ("v_target_hail", "9"),
    ("v_weapon_countermeasure_decoy_launch_panic", ""),
    ("v_target_cycle_attacker_fwd", "4"),
    ("v_target_cycle_subitem_fwd", "r"),
    ("v_weapon_increase_max_missiles", "g"),
    ("v_weapon_decrease_max_missiles", ""),
    ("v_target_cycle_hostile_fwd", "5"),
    ("v_target_cycle_hostile_reset", "5"),
    ("v_target_cycle_friendly_fwd", "6"),
    ("v_target_under_reticle", ""),
    ("v_target_toggle_lock_index_1", "1"),
    ("v_target_toggle_lock_index_2", "2"),
    ("v_target_toggle_lock_index_3", "3"),
    ("v_target_remove_all_pins", "0"),
    ("v_target_cycle_subitem_reset", "lalt+r"),
    ("v_look_ahead_enable", "lalt+l"),
    ("v_weapon_pip_toggle_lead_lag", ""),
    ("v_weapon_pip_combination_type_toggle", ""),
    ("v_weapon_pip_prec_line_toggle", ""),
    ("v_weapon_pip_fade_toggle", ""),
    ("v_weapon_ui_scale_toggle", ""),
    ("v_weapon_convergence_distance_rel_increase", ""),
    ("v_weapon_convergence_distance_rel_decrease", ""),
    ("v_weapon_preset_emp", ""),
    ("v_weapon_preset_qid_jammer", ""),
    ("v_weapon_preset_qid_pulse", ""),
    ("v_toggle_missile_mode", ""),
    ("v_toggle_guns_mode", ""),
    ("v_weapon_cycle_missile_fwd", "mwheel_down"),
    ("v_weapon_reset_max_missiles", "lalt+g"),
    ("v_weapon_bombing_toggle_desired_impact_point", "lalt+b"),
    ("v_weapon_bombing_hud_range_increase", ""),
    ("v_weapon_bombing_hud_range_decrease", ""),
    ("v_weapon_bombing_hud_range_reset", ""),
    ("v_shield_raise_level_forward", ""),
    ("v_shield_raise_level_back", ""),
    ("v_shield_raise_level_left", ""),
    ("v_shield_raise_level_right", ""),
    ("v_shield_raise_level_up", ""),
    ("v_shield_raise_level_down", ""),
    ("v_shield_reset_level", ""),
    ("v_weapon_preset_guns0", ""),
    ("v_weapon_preset_guns1", ""),
    ("v_weapon_preset_guns2", ""),
    ("v_weapon_preset_guns3", ""),
    ("v_toggle_mining_mode", ""),
    ("v_toggle_mining_laser_type", ""),
    // the wheel itself is the game's laser power axis, and its beam spacing axis below
    ("v_increase_mining_throttle", "mwheel_up"),
    ("v_decrease_mining_throttle", "mwheel_down"),
    ("v_mining_use_consumable1", "lalt+1"),
    ("v_mining_use_consumable2", "lalt+2"),
    ("v_mining_use_consumable3", "lalt+3"),
    ("v_mining_use_permanent_modifier", "lalt+4"),
    ("v_jettison_volatile_cargo", "lalt+j"),
    ("v_toggle_salvage_mode", ""),
    ("v_salvage_toggle_fire_left", "ralt+a"),
    ("v_salvage_toggle_fire_right", "ralt+d"),
    ("v_salvage_toggle_fire_fracture", "ralt+w"),
    ("v_salvage_toggle_fire_disintegrate", "ralt+s"),
    ("v_salvage_focus_all_heads", "lalt+s"),
    ("v_salvage_focus_left", "lalt+a"),
    ("v_salvage_focus_right", "lalt+d"),
    ("v_salvage_toggle_gimbal_mode", "g"),
    ("v_salvage_reset_gimbal", "lalt+g"),
    ("v_salvage_increase_beam_spacing", "mwheel_up"),
    ("v_salvage_decrease_beam_spacing", "mwheel_down"),
    ("v_salvage_cycle_modifiers_left", ""),
    ("v_salvage_cycle_modifiers_right", ""),
    ("tractor_beam_vehicle_increase_distance", "mwheel_up"),
    ("tractor_beam_vehicle_decrease_distance", "mwheel_down"),
    ("tractor_beam_detach", "b"),
    ("turret_gyromode", "e"),
    ("turret_recenter", "c"),
    ("turret_change_position", "s"),
    ("turret_remote_cycle_next", "d"),
    ("turret_remote_cycle_prev", "a"),
    ("turret_remote_exit", "y"),
    ("turret_mouse_mode_cycle", "q"),
    ("turret_esp_toggle", ""),
    ("turret_limiter_toggle", ""),
    ("turret_limiter_rel_increase", ""),
    ("turret_limiter_rel_decrease", ""),
    // dials
    ("v_ifcs_speed_limiter_increment", "lalt+mwheel_up"),
    ("v_ifcs_speed_limiter_decrement", "lalt+mwheel_down"),
    ("v_accel_range_increment", "ralt+mwheel_up"),
    ("v_accel_range_decrement", "ralt+mwheel_down"),
    ("v_weapon_preset_next", "mwheel_down"),
    ("v_weapon_preset_prev", "mwheel_up"),
    ("v_weapon_cycle_missile_back", "mwheel_up"),
    ("v_target_cycle_hostile_back", ""),
    ("v_target_cycle_friendly_back", ""),
    ("v_target_cycle_subitem_back", ""),
    ("v_mfd_interact_cycle_forwards_short", "lalt+e"),
    ("v_mfd_interact_cycle_backwards_short", "lalt+q"),
    ("v_mfd_soft_select_mfd_primary_short", ""),
    ("fixed_speed_increment", "mwheel_up"),
    ("fixed_speed_decrement", "mwheel_down"),
    ("tractor_beam_increase_distance", "mwheel_up"),
    ("tractor_beam_decrease_distance", "mwheel_down"),
    // game actions (5.0) with a keyboard key by default (defaultProfile.xml, 5.0.205 PTU); the
    // others are unbound or on a mouse button, so the game's own action does them
    ("v_atc_loading_area_request", "ralt+n"),
    ("headtrack_recenter_device", "np_5"),
    // unbound by default (or on a mouse button): the game's own action does them
    ("v_toggle_qdrive_engagement", ""),
    ("v_set_quantum_mode", ""),
    ("v_set_flight_mode", ""),
    ("v_set_refuel_mode", ""),
    ("v_operator_mode_cycle_forward", ""),
    ("v_operator_mode_cycle_back", ""),
    ("v_ifcs_gsafe_on", ""),
    ("v_ifcs_gsafe_off", ""),
    ("v_scanning_trigger_scan", ""),
    ("v_inc_scan_focus_level", ""),
    ("v_dec_scan_focus_level", ""),
    ("v_weapon_gimbals_state_set_locked", ""),
    ("v_weapon_gimbals_state_set_unlocked", ""),
    ("v_weapon_staggered_fire_on", ""),
    ("v_weapon_staggered_fire_off", ""),
    ("v_weapon_pip_set_lead", ""),
    ("v_weapon_pip_set_lag", ""),
    ("v_enter_remote_turret_1", ""),
    ("v_enter_remote_turret_2", ""),
    ("v_enter_remote_turret_3", ""),
    ("hmd_recenter", ""),
    ("emote_wave", ""),
    ("emote_salute", ""),
    ("emote_point", ""),
    ("emote_clap", ""),
    ("emote_cheer", ""),
    ("emote_dance", ""),
    ("emote_sit", ""),
    ("emote_bow", ""),
    ("emote_laugh", ""),
    ("emote_agree", ""),
    ("emote_disagree", ""),
    ("emote_greet", ""),
];

// ---------------------------------------------------------------- bindings

pub struct Bindings {
    file: Option<PathBuf>,
    loaded_at: Option<SystemTime>,
    overrides: HashMap<String, String>, // action -> keyboard input ("" = unbound)
}

impl Bindings {
    pub fn new(actionmaps: Option<PathBuf>) -> Self {
        Bindings { file: actionmaps, loaded_at: None, overrides: HashMap::new() }
    }

    /// Use the bindings beside this Game.log (the running game's: LIVE or PTU, wherever it's
    /// installed). A folder without any keeps the ones in use.
    pub fn follow(&mut self, game_log: &std::path::Path) {
        if let Some(file) = actionmaps_near(game_log).filter(|f| self.file.as_ref() != Some(f)) {
            self.file = Some(file);
            self.loaded_at = None;
        }
    }

    /// Keyboard binding for an action, e.g. "lalt+u"; None if unbound.
    pub fn keyboard(&mut self, action: &str) -> Option<String> {
        self.refresh();
        let key = match self.overrides.get(action) {
            Some(k) => k.clone(),
            None => DEFAULTS.iter().find(|(a, _)| *a == action)?.1.to_string(),
        };
        let key = key.trim().to_string();
        (!key.is_empty()).then_some(key)
    }

    /// The codes to send for an action; None if it has no key (or one that can't be sent).
    pub fn combo(&mut self, action: &str) -> Option<Vec<u16>> {
        parse_combo(&self.keyboard(action)?)
    }

    /// As if the action had no key.
    #[cfg(test)]
    pub fn unbind(&mut self, action: &str) {
        self.overrides.insert(action.into(), String::new());
    }

    /// Re-read actionmaps.xml when it changes (the game rewrites it when you rebind).
    fn refresh(&mut self) {
        let Some(file) = &self.file else { return };
        let Ok(modified) = std::fs::metadata(file).and_then(|m| m.modified()) else { return };
        if self.loaded_at == Some(modified) {
            return;
        }
        // unreadable or empty (the game is writing it this moment): keep what we have, try again
        let Ok(text) = std::fs::read(file).map(|b| String::from_utf8_lossy(&b).into_owned()) else { return };
        if text.trim().is_empty() {
            return;
        }
        self.loaded_at = Some(modified);
        self.overrides.clear();
        // <action name="v_power_toggle"> <rebind input="kb1_lalt+u"/> ... </action>
        let mut current: Option<String> = None;
        for line in text.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("<action name=\"") {
                current = rest.split('"').next().map(str::to_string);
            } else if l.starts_with("</action") {
                current = None;
            } else if let (Some(action), Some(rest)) = (&current, l.split("input=\"").nth(1)) {
                let input = rest.split('"').next().unwrap_or("");
                // only keyboard rebinds replace the keyboard binding; joystick ones don't
                // (or, where there is none, a rebind to the mouse wheel)
                if let Some(kb) = input.strip_prefix("kb1_") {
                    self.overrides.insert(action.clone(), kb.to_string());
                } else if let Some(wheel) = input.strip_prefix("mo1_").filter(|m| m.contains("mwheel")) {
                    self.overrides.entry(action.clone()).or_insert(wheel.to_string());
                }
            }
        }
    }
}

/// actionmaps.xml for the channel the game runs from (LIVE/…/Profiles/default/actionmaps.xml).
pub fn actionmaps_near(game_log: &std::path::Path) -> Option<PathBuf> {
    let p = game_log.parent()?.join("user/client/0/Profiles/default/actionmaps.xml");
    p.exists().then_some(p)
}

// ---------------------------------------------------------------- key names -> Linux key codes

/// Not keys: one notch of the mouse wheel, sent when "pressed". Beyond every real key code.
pub const WHEEL_UP: u16 = 0xF001;
pub const WHEEL_DOWN: u16 = 0xF002;

/// +1 / -1 for a wheel code, None for a key.
pub fn wheel(code: u16) -> Option<i32> {
    match code {
        WHEEL_UP => Some(1),
        WHEEL_DOWN => Some(-1),
        _ => None,
    }
}

fn code(name: &str) -> Option<u16> {
    let n = name.trim().to_lowercase();
    let letters = "qwertyuiopasdfghjklzxcvbnm";
    let letter_codes = [16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34, 35, 36, 37, 38, 44, 45, 46, 47, 48, 49, 50];
    if n.len() == 1 {
        let c = n.chars().next()?;
        if let Some(i) = letters.find(c) {
            return Some(letter_codes[i]);
        }
        if c.is_ascii_digit() {
            return Some(if c == '0' { 11 } else { 2 + (c as u16 - '1' as u16) });
        }
    }
    if let Some(f) = n.strip_prefix('f').and_then(|x| x.parse::<u16>().ok()) {
        return match f {
            1..=10 => Some(58 + f),
            11 => Some(87),
            12 => Some(88),
            _ => None,
        };
    }
    Some(match n.as_str() {
        "lalt" => 56,
        "ralt" => 100,
        "lctrl" => 29,
        "rctrl" => 97,
        "lshift" => 42,
        "rshift" => 54,
        "space" => 57,
        "tab" => 15,
        "enter" => 28,
        "escape" => 1,
        "backspace" => 14,
        "insert" => 110,
        "delete" => 111,
        "home" => 102,
        "end" => 107,
        "pgup" => 104,
        "pgdn" => 109,
        "up" => 103,
        "down" => 108,
        "left" => 105,
        "right" => 106,
        "minus" => 12,
        "equals" => 13,
        "lbracket" => 26,
        "rbracket" => 27,
        "semicolon" => 39,
        "apostrophe" => 40,
        "grave" => 41,
        "backslash" => 43,
        "comma" => 51,
        "period" => 52,
        "slash" => 53,
        "capslock" => 58,
        "np_0" => 82,
        "np_1" => 79,
        "np_2" => 80,
        "np_3" => 81,
        "np_4" => 75,
        "np_5" => 76,
        "np_6" => 77,
        "np_7" => 71,
        "np_8" => 72,
        "np_9" => 73,
        "np_period" => 83,
        "np_add" => 78,
        "np_subtract" => 74,
        "np_multiply" => 55,
        "np_divide" => 98,
        "np_enter" => 96,
        "mwheel_up" | "maxis_z" => WHEEL_UP,
        "mwheel_down" => WHEEL_DOWN,
        _ => return None,
    })
}

/// "lalt+u" -> [56, 22]; modifiers first, key last.
/// Modifiers always go first, whatever order the binding lists them in ("f6+lalt" is
/// LAlt then F6), so the game never sees the plain key before its modifier.
pub fn parse_combo(combo: &str) -> Option<Vec<u16>> {
    const MODS: [u16; 6] = [56, 100, 29, 97, 42, 54];
    let mut codes: Vec<u16> = combo.split('+').map(code).collect::<Option<_>>()?;
    codes.sort_by_key(|c| !MODS.contains(c)); // stable: modifiers first, then the rest in order
    Some(codes)
}

/// Something that can hold keys down and let them go (the virtual keyboard, or a test recorder).
pub trait KeySink {
    fn press(&mut self, codes: &[u16]);
    fn release(&mut self, codes: &[u16]);
}

// ---------------------------------------------------------------- the virtual keyboard
// Linux: a uinput device. Windows: SendInput with scan codes (src/win.rs). Both take the
// Linux evdev key codes used throughout this file.

#[cfg(windows)]
pub use crate::win::Keyboard;

#[cfg(windows)]
impl KeySink for Keyboard {
    fn press(&mut self, codes: &[u16]) {
        Keyboard::press(self, codes)
    }
    fn release(&mut self, codes: &[u16]) {
        Keyboard::release(self, codes)
    }
}

#[cfg(unix)]
pub use uinput::Keyboard;

#[cfg(unix)]
mod uinput {
use super::KeySink;
use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::time::Duration;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const REL_WHEEL: u16 = 8;
const REL_WHEEL_HI_RES: u16 = 11;
const BTN_LEFT: u16 = 0x110;
const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
const UI_SET_RELBIT: libc::c_ulong = 0x4004_5566;
const UI_DEV_SETUP: libc::c_ulong = 0x405c_5503;
const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

pub struct Keyboard {
    dev: File,
    /// a second device for the wheel, made at its first use: desktops only take wheel steps from
    /// something that looks like a mouse. It never moves the pointer or clicks.
    wheel: Option<File>,
}

impl KeySink for Keyboard {
    fn press(&mut self, codes: &[u16]) {
        Keyboard::press(self, codes)
    }
    fn release(&mut self, codes: &[u16]) {
        Keyboard::release(self, codes)
    }
}

impl Keyboard {
    pub fn open() -> std::io::Result<Self> {
        let keys: Vec<u16> = (1..=248).collect();
        Ok(Keyboard { dev: device(b"Star-Panel OpenDeck keys", 1, &keys, &[])?, wheel: None })
    }

    /// One notch of the wheel, up (1) or down (-1).
    pub(super) fn notch(&mut self, dir: i32) {
        if self.wheel.is_none() {
            self.wheel = device(b"Star-Panel OpenDeck wheel", 2, &[BTN_LEFT, BTN_LEFT + 1, BTN_LEFT + 2], &[REL_X, REL_Y, REL_WHEEL, REL_WHEEL_HI_RES]).ok();
        }
        if let Some(w) = self.wheel.as_mut() {
            emit(w, EV_REL, REL_WHEEL, dir);
            emit(w, EV_REL, REL_WHEEL_HI_RES, dir * 120);
            emit(w, EV_SYN, 0, 0);
        }
    }

    fn key(&mut self, code: u16, down: bool) {
        match super::wheel(code) {
            Some(dir) if down => self.notch(dir),
            Some(_) => {} // a notch has no release
            None => {
                emit(&mut self.dev, EV_KEY, code, down as i32);
                emit(&mut self.dev, EV_SYN, 0, 0);
            }
        }
    }

    /// Hold a combo down (modifiers first, key last) until `release`.
    pub fn press(&mut self, codes: &[u16]) {
        for &c in codes {
            self.key(c, true);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Let go of a combo pressed with `press` (key first, modifiers last).
    pub fn release(&mut self, codes: &[u16]) {
        for &c in codes.iter().rev() {
            self.key(c, false);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Make an input device with these keys and axes.
fn device(name: &[u8], product: u16, keys: &[u16], axes: &[u16]) -> std::io::Result<File> {
    let dev = std::fs::OpenOptions::new().write(true).open("/dev/uinput")?;
    let fd = dev.as_raw_fd();
    let ok = |r: libc::c_int| if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) };
    unsafe {
        ok(libc::ioctl(fd, UI_SET_EVBIT, EV_KEY as libc::c_int))?;
        for &k in keys {
            ok(libc::ioctl(fd, UI_SET_KEYBIT, k as libc::c_int))?;
        }
        if !axes.is_empty() {
            ok(libc::ioctl(fd, UI_SET_EVBIT, EV_REL as libc::c_int))?;
        }
        for &a in axes {
            ok(libc::ioctl(fd, UI_SET_RELBIT, a as libc::c_int))?;
        }
        let mut setup = UinputSetup {
            id: InputId { bustype: 0x06 /* BUS_VIRTUAL */, vendor: 0x5c5c, product, version: 1 },
            name: [0; 80],
            ff_effects_max: 0,
        };
        setup.name[..name.len()].copy_from_slice(name);
        ok(libc::ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup))?;
        ok(libc::ioctl(fd, UI_DEV_CREATE))?;
    }
    // give the desktop a moment to notice the new device before the first event
    std::thread::sleep(Duration::from_millis(150));
    Ok(dev)
}

fn emit(dev: &mut File, kind: u16, code: u16, value: i32) {
    let mut ev = [0u8; 24]; // struct input_event on 64-bit: timeval (16) + type + code + value
    ev[16..18].copy_from_slice(&kind.to_ne_bytes());
    ev[18..20].copy_from_slice(&code.to_ne_bytes());
    ev[20..24].copy_from_slice(&value.to_ne_bytes());
    let _ = dev.write_all(&ev);
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        for dev in [Some(&self.dev), self.wheel.as_ref()].into_iter().flatten() {
            unsafe {
                libc::ioctl(dev.as_raw_fd(), UI_DEV_DESTROY);
            }
        }
    }
}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        assert_eq!(parse_combo("f6+lalt"), Some(vec![56, 64]));
        assert_eq!(parse_combo("lalt+f6"), Some(vec![56, 64]));
        assert_eq!(parse_combo("u"), Some(vec![22]));
        assert_eq!(parse_combo("lalt+o"), Some(vec![56, 24]));
        assert_eq!(parse_combo("rctrl+semicolon"), Some(vec![97, 39]));
        assert_eq!(parse_combo("lctrl+np_6"), Some(vec![29, 77]));
        assert_eq!(parse_combo("f12"), Some(vec![88]));
        assert_eq!(parse_combo("1"), Some(vec![2]));
        assert_eq!(parse_combo("0"), Some(vec![11]));
        assert_eq!(parse_combo("nonsense"), None);
        assert_eq!(parse_combo("mwheel_up+lalt"), Some(vec![56, WHEEL_UP]));
        assert_eq!(parse_combo("mwheel_down"), Some(vec![WHEEL_DOWN]));
        assert_eq!((wheel(WHEEL_UP), wheel(WHEEL_DOWN), wheel(22)), (Some(1), Some(-1), None));
        assert_eq!(parse_combo("ralt+l"), Some(vec![100, 38]));
        assert_eq!(parse_combo("ralt+r"), Some(vec![100, 19]));
    }

    /// Creates and removes the virtual keyboard and wheel without sending a key or a notch.
    /// Run with: cargo test --release -- --ignored keyboard_device
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn keyboard_device() {
        // count them: an installed plugin that's running has one of its own
        let count = || std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default().matches("Star-Panel OpenDeck keys").count();
        let before = count();
        let mut kb = Keyboard::open().expect("open /dev/uinput");
        let during = count();
        kb.notch(0);
        let all = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        let wheel = all.split("\n\n").filter(|d| d.contains("Star-Panel OpenDeck wheel")).last().expect("wheel device listed");
        assert!(wheel.contains("mouse"), "the wheel isn't taken for a mouse: {wheel}");
        drop(kb);
        assert_eq!(during, before + 1, "virtual keyboard not listed in /proc/bus/input/devices");
        assert_eq!(count(), before, "virtual keyboard still listed after drop");
    }

    /// The plugin starts before the game: the bindings must follow the channel that's then run.
    #[test]
    fn bindings_follow_the_running_game() {
        let root = std::env::temp_dir().join(format!("sp-follow-{}", std::process::id()));
        let channel = |name: &str, key: &str| {
            let dir = root.join(name).join("user/client/0/Profiles/default");
            std::fs::create_dir_all(&dir).unwrap();
            let f = dir.join("actionmaps.xml");
            std::fs::write(&f, format!("<action name=\"v_power_toggle\">\n<rebind input=\"kb1_{key}\"/>\n</action>\n")).unwrap();
            (root.join(name).join("Game.log"), f)
        };
        let (live, live_file) = channel("LIVE", "f9");
        let (ptu, _) = channel("PTU", "f10");
        let mut b = Bindings::new(None); // nothing found at the start
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("u"));
        b.follow(&live);
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("f9"));
        b.follow(&ptu);
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("f10"));
        b.follow(&root.join("nowhere/Game.log"));
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("f10"), "no file there: keep the last one");
        // caught half-written: the bindings in use stay
        b.follow(&live);
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("f9"));
        std::fs::write(&live_file, "").unwrap();
        b.loaded_at = None;
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("f9"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rebinds_and_defaults() {
        let dir = std::env::temp_dir().join(format!("scnm-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("actionmaps.xml");
        std::fs::write(
            &f,
            "<actionmap name=\"spaceship_power\">\n <action name=\"v_power_toggle\">\n  <rebind input=\"js3_button1\"/>\n </action>\n \
             <action name=\"v_power_toggle_shields\">\n  <rebind input=\"kb1_lalt+o\"/>\n </action>\n \
             <action name=\"v_power_toggle_weapons\">\n  <rebind input=\"kb1_ \"/>\n </action>\n \
             <action name=\"v_weapon_preset_next\">\n  <rebind input=\"mo1_mwheel_up\"/>\n </action>\n \
             <action name=\"v_weapon_preset_prev\">\n  <rebind input=\"mo1_mwheel_down\"/>\n  <rebind input=\"kb1_x\"/>\n </action>\n</actionmap>\n",
        )
        .unwrap();
        let mut b = Bindings::new(Some(f));
        assert_eq!(b.keyboard("v_power_toggle").as_deref(), Some("u")); // joystick rebind keeps keyboard default
        assert_eq!(b.keyboard("v_power_toggle_shields").as_deref(), Some("lalt+o")); // keyboard rebind wins
        assert_eq!(b.keyboard("v_power_toggle_weapons"), None); // blanked = unbound
        assert_eq!(b.keyboard("v_power_toggle_thrusters").as_deref(), Some("i"));
        assert_eq!(b.keyboard("v_weapon_preset_next").as_deref(), Some("mwheel_up")); // moved to the other wheel direction
        assert_eq!(b.keyboard("v_weapon_preset_prev").as_deref(), Some("x")); // a key wins over the wheel
        assert_eq!(b.keyboard("v_accel_range_increment").as_deref(), Some("ralt+mwheel_up")); // the game's default
        let _ = std::fs::remove_dir_all(dir);
    }
}
