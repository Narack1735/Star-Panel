//! Your control bindings: the game's defaults (data/keybinds.json, tools/gen_keybinds.py) with
//! your actionmaps.xml laid over them, and two checks: one input doing two things because of a
//! change you made, and the actions Star-Panel presses that have no keyboard key.
//!
//! An input is written as the game writes it: kb1_lalt+f6, mo1_mouse1, js2_button22, gp1_a.
//! A rebind replaces that device type's defaults for the action (a stick rebind leaves the
//! keyboard key alone); an empty one ("js1_ ") unbinds it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
pub struct Action {
    pub map: String,
    pub name: String,
    pub group: usize,
    pub label: String,
    #[serde(default)]
    pub text: String,
    /// "tap", "hold" or "double"
    pub how: String,
    #[serde(default)]
    pub inputs: Vec<String>,
}

#[derive(Deserialize, Default)]
pub struct Data {
    pub groups: Vec<String>,
    pub actions: Vec<Action>,
}

pub fn data() -> &'static Data {
    static D: std::sync::OnceLock<Data> = std::sync::OnceLock::new();
    D.get_or_init(|| serde_json::from_str(crate::datapack::text("keybinds.json", crate::built_in!("keybinds.json"))).unwrap_or_default())
}

/// What kind of device an input is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Dev {
    Keyboard,
    Mouse,
    /// the game's joystick number (js1 = 1)
    Stick(u8),
    Gamepad,
}

const MODS: [&str; 6] = ["lshift", "rshift", "lctrl", "rctrl", "lalt", "ralt"];

/// An input in one spelling: modifiers first ("kb1_lalt+f6", never "kb1_f6+lalt"), lower case, a
/// mouse button rebound under the keyboard as mo1_. None for an empty one ("js1_ ": unbound).
pub fn canon(input: &str) -> Option<String> {
    let (dev, rest) = input.trim().split_once('_')?;
    let parts: Vec<String> = rest.split('+').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mods: Vec<&str> = MODS.iter().copied().filter(|m| parts.len() > 1 && parts.iter().any(|p| p == m)).collect();
    let keys: Vec<&str> = parts.iter().map(String::as_str).filter(|p| !mods.contains(p)).collect();
    let mut dev = dev.to_lowercase();
    if dev.starts_with("kb") && keys.last().is_some_and(|k| k.starts_with("mouse") || k.starts_with("mwheel") || k.starts_with("maxis")) {
        dev = "mo1".into();
    }
    Some(format!("{dev}_{}", mods.iter().copied().chain(keys).collect::<Vec<_>>().join("+")))
}

pub fn dev(input: &str) -> Option<Dev> {
    let d = input.split('_').next()?;
    match d.get(..2)? {
        "kb" => Some(Dev::Keyboard),
        "mo" => Some(Dev::Mouse),
        "gp" => Some(Dev::Gamepad),
        "js" => d[2..].parse().ok().map(Dev::Stick),
        _ => None,
    }
}

/// A keyboard input's key and modifiers: "kb1_lalt+f6" -> ("f6", ["lalt"]).
pub fn key_of(input: &str) -> Option<(&str, Vec<&str>)> {
    let rest = input.strip_prefix("kb1_")?;
    let parts: Vec<&str> = rest.split('+').collect();
    let (key, mods) = parts.split_last()?;
    Some((key, mods.to_vec()))
}

/// Which modifier layer a keyboard input is on: "" (none), "shift", "ctrl" or "alt" (the first
/// held modifier; a key that is itself a modifier is on the base layer).
pub fn layer(input: &str) -> &'static str {
    match key_of(input).map(|(_, m)| m).unwrap_or_default().first() {
        Some(m) if m.ends_with("shift") => "shift",
        Some(m) if m.ends_with("ctrl") => "ctrl",
        Some(m) if m.ends_with("alt") => "alt",
        _ => "",
    }
}

/// How an input reads: "Alt + F6", "Mouse 1", "R stick · button 15".
pub fn show(input: &str, stick: &dyn Fn(u8) -> String) -> String {
    let Some((d, rest)) = input.split_once('_') else { return input.to_string() };
    let name = |k: &str| -> String {
        let named = match k {
            "lshift" => "Shift", "rshift" => "R Shift", "lctrl" => "Ctrl", "rctrl" => "R Ctrl", "lalt" => "Alt", "ralt" => "R Alt",
            "space" => "Space", "enter" => "Enter", "escape" => "Esc", "backspace" => "Backspace", "tab" => "Tab", "capslock" => "Caps Lock",
            "comma" => ",", "period" => ".", "slash" => "/", "backslash" => "\\", "semicolon" => ";", "apostrophe" => "'",
            "lbracket" => "[", "rbracket" => "]", "minus" => "-", "equals" => "=", "grave" => "`",
            "pgup" => "Page Up", "pgdn" => "Page Down", "home" => "Home", "end" => "End", "insert" => "Insert", "delete" => "Delete",
            "up" => "Up arrow", "down" => "Down arrow", "left" => "Left arrow", "right" => "Right arrow",
            "mwheel_up" => "Wheel up", "mwheel_down" => "Wheel down",
            _ => "",
        };
        if !named.is_empty() {
            return named.into();
        }
        if let Some(n) = k.strip_prefix("np_") {
            return format!("Numpad {}", match n { "add" => "+", "subtract" => "-", "multiply" => "*", "divide" => "/", "period" => ".", "enter" => "Enter", n => n });
        }
        if let Some(n) = k.strip_prefix("mouse") {
            return format!("Mouse {n}");
        }
        if let Some(n) = k.strip_prefix("maxis_") {
            return format!("Mouse {} axis", n.to_uppercase());
        }
        if let Some(n) = k.strip_prefix("button") {
            return format!("button {n}");
        }
        if let Some(h) = k.strip_prefix("hat") {
            return format!("hat {}", h.replace('_', " "));
        }
        match k {
            "x" | "y" | "z" if !d.starts_with("kb") => format!("{} axis", k.to_uppercase()),
            "rotx" | "roty" | "rotz" => format!("{} twist", &k[3..].to_uppercase()),
            k if k.starts_with("slider") => format!("slider {}", &k[6..]),
            k if k.len() <= 3 => k.to_uppercase(),
            k => {
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        }
    };
    let joined = rest.split('+').map(name).collect::<Vec<_>>().join(" + ");
    match dev(input) {
        Some(Dev::Stick(n)) => format!("{} · {joined}", stick(n)),
        Some(Dev::Gamepad) => format!("Gamepad · {joined}"),
        _ => joined,
    }
}

/// One action with your bindings.
#[derive(Clone, Debug)]
pub struct Bound {
    /// index into data().actions
    pub action: usize,
    pub inputs: Vec<String>,
    /// device types you rebound for it
    pub mine: Vec<DevKind>,
}

/// A device type, as a rebind replaces them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum DevKind {
    Keyboard,
    Mouse,
    Stick,
    Gamepad,
}

pub fn kind(d: Dev) -> DevKind {
    match d {
        Dev::Keyboard => DevKind::Keyboard,
        Dev::Mouse => DevKind::Mouse,
        Dev::Stick(_) => DevKind::Stick,
        Dev::Gamepad => DevKind::Gamepad,
    }
}

impl Bound {
    pub fn act(&self) -> &'static Action {
        &data().actions[self.action]
    }
    /// Is this input yours (its device type rebound)?
    pub fn is_mine(&self, input: &str) -> bool {
        dev(input).is_some_and(|d| self.mine.contains(&kind(d)))
    }
}

/// What your actionmaps.xml says.
#[derive(Default, Debug, Clone)]
pub struct Profile {
    /// (action map, action) -> the rebinds, as written (canonical; None = an empty one)
    pub rebinds: HashMap<(String, String), Vec<Option<String>>>,
    /// joystick number -> the device's name, as the game lists it
    pub sticks: BTreeMap<u8, String>,
    /// joystick number -> its USB (vendor, product), from the device id beside the name
    pub ids: BTreeMap<u8, (u16, u16)>,
}

fn attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let at = line.find(&format!(" {name}=\""))? + name.len() + 3;
    line[at..].split('"').next()
}

/// Read actionmaps.xml (the first profile: the game's "default" one).
pub fn parse(text: &str) -> Profile {
    let mut p = Profile::default();
    let (mut map, mut action) = (String::new(), String::new());
    // the game writes one element per line, but don't count on it
    for raw in text.split('<') {
        let l = raw.trim();
        if l.starts_with("/ActionProfiles") {
            break;
        } else if l.starts_with("options ") && attr(l, "type") == Some("joystick") {
            if let (Some(n), Some(prod)) = (attr(l, "instance").and_then(|n| n.parse().ok()), attr(l, "Product")) {
                let name = prod.split(" {").next().unwrap_or(prod).trim().to_string();
                if let Some(id) = prod.split_once(" {").and_then(|(_, g)| crate::sticks::game_ids(g)) {
                    p.ids.insert(n, id);
                }
                if !name.is_empty() {
                    p.sticks.insert(n, name);
                }
            }
        } else if l.starts_with("actionmap ") {
            map = attr(l, "name").unwrap_or("").to_string();
        } else if l.starts_with("action ") {
            action = attr(l, "name").unwrap_or("").to_string();
        } else if l.starts_with("rebind ") {
            if let Some(i) = attr(l, "input") {
                p.rebinds.entry((map.clone(), action.clone())).or_default().push(canon(i).or_else(|| i.split('_').next().map(|d| format!("{}_", d.to_lowercase()))));
            }
        }
    }
    p
}

/// Every action with your bindings: a rebind replaces the defaults on its device type.
pub fn merge(p: &Profile) -> Vec<Bound> {
    data()
        .actions
        .iter()
        .enumerate()
        .map(|(k, a)| {
            let mut inputs: Vec<String> = a.inputs.iter().filter_map(|i| canon(i)).collect();
            let mut mine = Vec::new();
            if let Some(rs) = p.rebinds.get(&(a.map.clone(), a.name.clone())) {
                for r in rs.iter().flatten() {
                    let Some(d) = dev(r) else { continue };
                    let kd = kind(d);
                    if !mine.contains(&kd) {
                        mine.push(kd);
                        inputs.retain(|i| dev(i).map(kind) != Some(kd));
                    }
                    if r.split_once('_').is_some_and(|(_, k)| !k.is_empty()) && !inputs.contains(r) {
                        inputs.push(r.clone());
                    }
                }
            }
            Bound { action: k, inputs, mine }
        })
        .collect()
}

/// One input doing two things in the same controls group, pressed the same way, where at least
/// one of them is your own change (the game's own tap / hold pairs and its context actions
/// aren't counted).
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub input: String,
    pub group: usize,
    /// indexes into the merged list
    pub actions: Vec<usize>,
}

pub fn clashes(bound: &[Bound]) -> Vec<Clash> {
    let mut by: BTreeMap<(String, String, String), Vec<usize>> = BTreeMap::new();
    for (k, b) in bound.iter().enumerate() {
        let a = b.act();
        for i in &b.inputs {
            by.entry((a.map.clone(), i.clone(), a.how.clone())).or_default().push(k);
        }
    }
    let mut v: Vec<Clash> = by
        .into_iter()
        .filter(|((_, input, _), ks)| {
            let mut labels: Vec<&str> = ks.iter().map(|&k| bound[k].act().label.as_str()).collect();
            labels.sort();
            labels.dedup();
            labels.len() > 1 && ks.iter().any(|&k| bound[k].is_mine(input))
        })
        .map(|((_, input, _), ks)| Clash { group: bound[ks[0]].act().group, input, actions: ks })
        .collect();
    v.sort_by_key(|c| (c.group, c.input.clone()));
    v
}

/// The actions Star-Panel's deck keys and voice commands press that have no keyboard key (they
/// work through the game's actions in 5.0; with those off they do nothing).
pub fn keyless(bound: &[Bound]) -> Vec<usize> {
    let used: std::collections::HashSet<&str> = crate::keys::DEFAULTS.iter().map(|(a, _)| *a).collect();
    // an action in several groups (mobiGlas: flying and on foot) has a key if any of them has one
    let keyed: std::collections::HashSet<&str> =
        bound.iter().filter(|b| b.inputs.iter().any(|i| dev(i) == Some(Dev::Keyboard))).map(|b| b.act().name.as_str()).collect();
    let mut seen = std::collections::HashSet::new();
    bound
        .iter()
        .enumerate()
        .filter(|(_, b)| used.contains(b.act().name.as_str()) && !keyed.contains(b.act().name.as_str()))
        .filter(|(_, b)| seen.insert(b.act().name.clone()))
        .map(|(k, _)| k)
        .collect()
}

/// Bindings on a joystick number the game lists no device for (left from a time the game
/// numbered your devices otherwise; they do nothing now): (number, indexes into the merged list).
pub fn orphans(bound: &[Bound], sticks: &BTreeMap<u8, String>) -> Vec<(u8, Vec<usize>)> {
    let mut by: BTreeMap<u8, Vec<usize>> = BTreeMap::new();
    for (k, b) in bound.iter().enumerate() {
        for i in &b.inputs {
            if let Some(Dev::Stick(n)) = dev(i) {
                if !sticks.contains_key(&n) && !by.get(&n).is_some_and(|v| v.contains(&k)) {
                    by.entry(n).or_default().push(k);
                }
            }
        }
    }
    by.into_iter().collect()
}

/// A short name for a stick from the name the game lists ("R-VPC WarBRD Base" -> "R-VPC WarBRD"):
/// without bracketed parts and "Base", its last two words.
pub fn short_name(product: &str) -> String {
    let mut s = String::new();
    let mut depth = 0;
    for c in product.chars() {
        match c {
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth -= 1,
            c if depth == 0 => s.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = s.split_whitespace().filter(|w| !w.eq_ignore_ascii_case("base")).collect();
    let n = words.len();
    if n == 0 {
        return product.trim().to_string();
    }
    words[n.saturating_sub(2)..].join(" ")
}

/// actionmaps.xml beside the game's LIVE folder.
pub fn profile_path() -> PathBuf {
    crate::live_dir().join("user/client/0/Profiles/default/actionmaps.xml")
}

pub fn read(path: &Path) -> Option<Profile> {
    let text = std::fs::read(path).ok()?;
    Some(parse(&String::from_utf8_lossy(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<ActionMaps>
 <ActionProfiles version="1" profileName="default">
  <options type="keyboard" instance="1" Product="Wine Keyboard  {6F1D2B61}"/>
  <options type="joystick" instance="1" Product="R-VPC WarBRD Base  {40D53344-0000-0000-0000-504944564944}"/>
  <options type="joystick" instance="2" Product="L-VPC WarBRD-D Base  {83EB3344}"/>
  <options type="joystick" instance="5"/>
  <actionmap name="spaceship_power">
   <action name="v_power_toggle">
    <rebind input="js1_button3"/>
   </action>
   <action name="v_power_toggle_shields">
    <rebind input="kb1_ "/>
   </action>
  </actionmap>
  <actionmap name="spaceship_targeting_advanced">
   <action name="v_target_cycle_hostile_reset">
    <rebind input="js1_button15"/>
   </action>
   <action name="v_target_cycle_friendly_reset">
    <rebind input="js1_button15"/>
   </action>
  </actionmap>
 </ActionProfiles>
</ActionMaps>"#;

    fn find<'a>(b: &'a [Bound], map: &str, name: &str) -> &'a Bound {
        b.iter().find(|x| x.act().map == map && x.act().name == name).unwrap_or_else(|| panic!("{map}/{name} not in the data"))
    }

    #[test]
    fn inputs_have_one_spelling() {
        assert_eq!(canon("kb1_F6+LAlt").as_deref(), Some("kb1_lalt+f6"));
        assert_eq!(canon("kb1_lalt+f6").as_deref(), Some("kb1_lalt+f6"));
        assert_eq!(canon("kb1_mouse1").as_deref(), Some("mo1_mouse1"));
        assert_eq!(canon("kb1_lshift").as_deref(), Some("kb1_lshift"), "a modifier on its own is a key");
        assert_eq!(canon("js1_ "), None);
        assert_eq!(layer("kb1_lalt+f6"), "alt");
        assert_eq!(layer("kb1_lshift"), "");
        assert_eq!(dev("js12_button3"), Some(Dev::Stick(12)));
    }

    #[test]
    fn inputs_read_plainly() {
        let st = |n: u8| ["", "R stick", "L stick"][n as usize].to_string();
        assert_eq!(show("kb1_lalt+f6", &st), "Alt + F6");
        assert_eq!(show("js1_button15", &st), "R stick · button 15");
        assert_eq!(show("js2_rotz", &st), "L stick · Z twist");
        assert_eq!(show("mo1_mwheel_up", &st), "Wheel up");
        assert_eq!(show("kb1_np_add", &st), "Numpad +");
        assert_eq!(show("kb1_lbracket", &st), "[");
    }

    #[test]
    fn your_rebinds_replace_that_device_only() {
        let p = parse(SAMPLE);
        assert_eq!(p.sticks.get(&1).map(String::as_str), Some("R-VPC WarBRD Base"));
        assert_eq!(p.ids.get(&1), Some(&(0x3344, 0x40d5)), "from the device id beside the name");
        assert!(!p.sticks.contains_key(&5), "a slot with no device isn't listed");
        let b = merge(&p);
        let all = find(&b, "spaceship_power", "v_power_toggle");
        assert!(all.inputs.contains(&"kb1_u".to_string()), "the keyboard default stays: {:?}", all.inputs);
        assert!(all.inputs.contains(&"js1_button3".to_string()));
        assert!(all.is_mine("js1_button3") && !all.is_mine("kb1_u"));
        let sh = find(&b, "spaceship_power", "v_power_toggle_shields");
        assert!(!sh.inputs.iter().any(|i| i.starts_with("kb")), "an empty rebind unbinds: {:?}", sh.inputs);
    }

    #[test]
    fn a_clash_needs_one_of_your_changes() {
        let b = merge(&parse(SAMPLE));
        let c = clashes(&b);
        assert!(c.iter().any(|c| c.input == "js1_button15" && c.actions.len() == 2), "{c:?}");
        // the game's own pairs (F6 tap / hold, the defaults on F5) aren't clashes
        assert!(!c.iter().any(|c| c.input.starts_with("kb1_f")), "{c:?}");
        assert!(clashes(&merge(&Profile::default())).is_empty(), "the defaults alone never clash");
    }

    #[test]
    fn keyless_lists_star_panels_actions_without_a_key() {
        let b = merge(&parse(SAMPLE));
        let k = keyless(&b);
        let names: Vec<&str> = k.iter().map(|&i| b[i].act().name.as_str()).collect();
        assert!(names.contains(&"v_power_toggle_shields"), "unbound by the sample");
        assert!(!names.contains(&"v_power_toggle"));
    }

    #[test]
    fn bindings_on_a_slot_without_a_device_are_found() {
        let mut p = parse(SAMPLE);
        p.rebinds.insert(("spaceship_weapons".into(), "v_weapon_convergence_distance_abs".into()), vec![Some("js5_z".into())]);
        let b = merge(&p);
        let o = orphans(&b, &p.sticks);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].0, 5);
        assert_eq!(b[o[0].1[0]].act().name, "v_weapon_convergence_distance_abs");
        assert!(orphans(&merge(&parse(SAMPLE)), &p.sticks).is_empty(), "js1 has a device");
    }

    #[test]
    fn stick_names_shorten() {
        assert_eq!(short_name("R-VPC WarBRD Base"), "R-VPC WarBRD");
        assert_eq!(short_name("Vitaly [mega_mozg] Naidentsev Button Box"), "Button Box");
        assert_eq!(short_name("Base"), "Base");
    }

    #[test]
    fn the_data_has_the_game_groups() {
        let d = data();
        assert!(d.actions.len() > 600 && d.groups.len() > 20);
        assert!(d.actions.iter().all(|a| a.group < d.groups.len()));
        assert!(d.groups.iter().any(|g| g == "Flight - Power"));
    }
}
