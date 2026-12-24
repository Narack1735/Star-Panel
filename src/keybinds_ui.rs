//! The Keybinds page (the top bar's Keybinds pill): your bindings over the game's defaults, in
//! the game's own words, with a keyboard you can switch between modifier layers, a table of each
//! controls group, and the checks (one input doing two things; Star-Panel's actions with no key).
//! Read only: the game's own controls menu is where bindings are changed.

use super::*;
use crate::keybinds::{self as kb, Bound, Clash, Dev};
use std::collections::{BTreeMap, HashMap};
use std::time::{Instant, SystemTime};

pub struct KeybindsUi {
    pub open: bool,
    search: String,
    device: Option<Dev>,
    group: Option<usize>,
    mine_only: bool,
    clash_only: bool,
    show_unbound: bool,
    layer: &'static str,
    /// a key clicked on the keyboard: only what's on it (in the shown layer)
    key: Option<String>,
    /// a row opened for the game's description
    picked: Option<usize>,
    all_keyless: bool,
    /// your short names for the sticks (saved)
    names: BTreeMap<u8, String>,
    path: std::path::PathBuf,
    found: bool,
    sticks: BTreeMap<u8, String>,
    /// the joysticks' USB ids as actionmaps.xml lists them
    ids: BTreeMap<u8, (u16, u16)>,
    read_at: Option<SystemTime>,
    checked: Option<Instant>,
    bound: Vec<Bound>,
    clashes: Vec<Clash>,
    keyless: Vec<usize>,
    /// the Controls card's tab: None = keyboard, Some(n) = the game's joystick n
    tab: Option<u8>,
    /// one input picked (a stick button clicked, or the live press followed): "js1_button15"
    input: Option<String>,
    /// LIVE: what you press on your sticks lights up (Linux)
    live: bool,
    /// the table follows each live press
    follow: bool,
    devices: Vec<crate::sticks::Device>,
    scanned: Option<Instant>,
    /// imported Joystick Diagrams pictures: device key -> file kept in stick-diagrams/ (saved)
    diagrams: BTreeMap<String, String>,
    /// the loaded pictures: device key -> the file read, its drawing and the width it was drawn at
    pictures: HashMap<String, (crate::stick_import::Template, Option<egui::TextureHandle>, u32)>,
    /// a file being chosen in the system's file window: for which stick, and the answer when it comes
    /// (Some(None): closed without one)
    choosing: Option<(u8, std::sync::Arc<std::sync::Mutex<Option<Option<std::path::PathBuf>>>>)>,
    /// what happened to the last import
    import_note: Option<(String, Color32)>,
    /// per device key: corrections to its picture's numbering (saved)
    fixes: BTreeMap<String, crate::stick_import::Fixes>,
    /// correcting the picture: press a control, then click its box
    correcting: bool,
    /// the press waiting for its box ("button12")
    pending: Option<String>,
    /// the box picked first, waiting for its control to be pressed (the box's own input, as the file has it)
    chosen_box: Option<String>,
    /// where the stick's axes were when the box was picked: moving one far enough numbers the box with it
    axis_base: Option<(String, Vec<f32>)>,
    /// sticks whose picture you removed: never picked for them again on their own (saved)
    skipped: std::collections::BTreeSet<String>,
    /// the pictures on this PC that may fit each stick, best first (looked up once a session)
    choice_cache: HashMap<String, Vec<crate::stick_import::Choice>>,
    /// sticks a picture was picked for this session (once each, even if it couldn't be read)
    auto_tried: std::collections::HashSet<String>,
    /// the stick pictures GitHub has (from the update check; set by the app each frame)
    pub sticks_offered: Option<crate::update::Sticks>,
    /// the pictures pack on this PC (read at start and after a download)
    sticks_installed: u32,
    /// the Backups card: which channel, its copies (read every few seconds), and what's open
    bk_channel: String,
    bk_list: Vec<crate::kb_backup::Backup>,
    bk_read: Option<Instant>,
    bk_compare: Option<(String, Vec<(String, String, Vec<String>, Vec<String>)>)>,
    bk_confirm: Option<String>,
    bk_note: Option<(String, Color32)>,
    /// resets the watcher found: (channel, now, the copy before)
    bk_resets: Vec<(String, crate::kb_backup::Backup, crate::kb_backup::Backup)>,
}

/// A box's input, short: "14", "h1↑", "rotz".
fn short_input(input: &str) -> String {
    input.replace("button", "").replace("hat", "h").replace("_up", "↑").replace("_down", "↓").replace("_left", "←").replace("_right", "→")
}

fn names_path() -> std::path::PathBuf {
    crate::dirs::config().join("keybinds.json")
}

/// One part of the page's saved settings: "names" (your short stick names), "diagrams" (imported pictures).
fn load_settings<K: Ord + serde::de::DeserializeOwned>(part: &str) -> BTreeMap<K, String> {
    std::fs::read_to_string(names_path())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get(part).cloned())
        .and_then(|n| serde_json::from_value::<BTreeMap<K, String>>(n).ok())
        .unwrap_or_default()
}

/// A filter chip; true when clicked. Painted at its measured size, so a wrapped row of them
/// wraps (a frame's size isn't known before it's laid out).
fn chip(ui: &mut Ui, text: &str, on: bool) -> bool {
    let fid = egui::FontId::proportional(11.5);
    let tw = ui.fonts(|f| f.layout_no_wrap(text.to_string(), fid.clone(), DIM).size().x);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(tw + 18.0, 21.0), Sense::click());
    let p = ui.painter();
    p.rect(r, CornerRadius::same(255), if on { BLUE_BG } else { INSET }, Stroke::new(1.0_f32, if on { BLUE_LINE } else if resp.hovered() { LINE2 } else { LINE }), egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, text, fid, if on { BLUE_TXT } else { DIM });
    resp.clicked()
}

/// The keyboard as drawn: rows of (key, width in key units); "" is a gap.
const ROWS: [&[(&str, f32)]; 6] = [
    &[("escape", 1.0), ("", 0.5), ("f1", 1.0), ("f2", 1.0), ("f3", 1.0), ("f4", 1.0), ("", 0.5), ("f5", 1.0), ("f6", 1.0), ("f7", 1.0), ("f8", 1.0), ("", 0.5), ("f9", 1.0), ("f10", 1.0), ("f11", 1.0), ("f12", 1.0)],
    &[("grave", 1.0), ("1", 1.0), ("2", 1.0), ("3", 1.0), ("4", 1.0), ("5", 1.0), ("6", 1.0), ("7", 1.0), ("8", 1.0), ("9", 1.0), ("0", 1.0), ("minus", 1.0), ("equals", 1.0), ("backspace", 2.0)],
    &[("tab", 1.5), ("q", 1.0), ("w", 1.0), ("e", 1.0), ("r", 1.0), ("t", 1.0), ("y", 1.0), ("u", 1.0), ("i", 1.0), ("o", 1.0), ("p", 1.0), ("lbracket", 1.0), ("rbracket", 1.0), ("backslash", 1.5)],
    &[("capslock", 1.75), ("a", 1.0), ("s", 1.0), ("d", 1.0), ("f", 1.0), ("g", 1.0), ("h", 1.0), ("j", 1.0), ("k", 1.0), ("l", 1.0), ("semicolon", 1.0), ("apostrophe", 1.0), ("enter", 2.25)],
    &[("lshift", 2.25), ("z", 1.0), ("x", 1.0), ("c", 1.0), ("v", 1.0), ("b", 1.0), ("n", 1.0), ("m", 1.0), ("comma", 1.0), ("period", 1.0), ("slash", 1.0), ("rshift", 2.75)],
    &[("lctrl", 1.5), ("", 1.0), ("lalt", 1.25), ("space", 6.25), ("ralt", 1.25), ("", 1.0), ("rctrl", 1.5)],
];

/// The block right of the main keys: (key, column, row).
const NAV: [(&str, f32, f32); 13] = [
    ("insert", 0.0, 1.0), ("home", 1.0, 1.0), ("pgup", 2.0, 1.0),
    ("delete", 0.0, 2.0), ("end", 1.0, 2.0), ("pgdn", 2.0, 2.0),
    ("up", 1.0, 4.0), ("left", 0.0, 5.0), ("down", 1.0, 5.0), ("right", 2.0, 5.0),
    ("np_add", 0.0, 0.0), ("np_subtract", 1.0, 0.0), ("np_multiply", 2.0, 0.0),
];

fn cap(k: &str) -> String {
    match k {
        "escape" => "Esc".into(),
        "backspace" => "Bksp".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        "capslock" => "Caps".into(),
        "lshift" | "rshift" => "Shift".into(),
        "lctrl" | "rctrl" => "Ctrl".into(),
        "lalt" | "ralt" => "Alt".into(),
        "insert" => "Ins".into(),
        "delete" => "Del".into(),
        "pgup" => "PgUp".into(),
        "pgdn" => "PgDn".into(),
        "np_add" => "Num +".into(),
        "np_subtract" => "Num -".into(),
        "np_multiply" => "Num *".into(),
        k => kb::show(&format!("kb1_{k}"), &|_| String::new()),
    }
}

impl KeybindsUi {
    pub fn page_ui() -> Self {
        KeybindsUi {
            open: std::env::var("SC_NETMON_VIEW").is_ok_and(|v| v.starts_with("keybinds")),
            search: String::new(),
            device: None,
            group: kb::data().groups.iter().position(|g| g == "Flight - Movement"),
            mine_only: false,
            clash_only: false,
            show_unbound: true,
            layer: "",
            key: None,
            picked: None,
            all_keyless: false,
            names: load_settings("names"),
            path: std::path::PathBuf::new(),
            found: false,
            sticks: BTreeMap::new(),
            ids: BTreeMap::new(),
            read_at: None,
            checked: None,
            bound: Vec::new(),
            clashes: Vec::new(),
            keyless: Vec::new(),
            tab: None,
            input: None,
            live: false,
            follow: true,
            devices: Vec::new(),
            scanned: None,
            diagrams: load_settings("diagrams"),
            pictures: HashMap::new(),
            choosing: None,
            import_note: None,
            fixes: std::fs::read_to_string(names_path())
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("fixes").cloned())
                .and_then(|f| serde_json::from_value(f).ok())
                .unwrap_or_default(),
            correcting: std::env::var_os("SC_NETMON_CORRECTING").is_some(), // (screenshots)
            pending: None,
            chosen_box: std::env::var("SC_NETMON_CHOSEN_BOX").ok(), // (screenshots)
            axis_base: None,
            skipped: std::fs::read_to_string(names_path())
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("skipped").cloned())
                .and_then(|f| serde_json::from_value(f).ok())
                .unwrap_or_default(),
            choice_cache: HashMap::new(),
            auto_tried: Default::default(),
            sticks_offered: None,
            sticks_installed: crate::stick_pack::installed(),
            bk_channel: "LIVE".into(),
            bk_list: Vec::new(),
            bk_read: None,
            bk_compare: None,
            bk_confirm: None,
            bk_note: None,
            bk_resets: Vec::new(),
        }
    }

    /// SC_NETMON_VIEW=keybinds:<group>:<layer>:<key> (screenshots): a group, layer and key picked.
    fn screenshot_pick(&mut self) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let Some(v) = std::env::var("SC_NETMON_VIEW").ok() else { return };
            let mut p = v.split(':').skip(1);
            if let Some(g) = p.next().filter(|g| !g.is_empty()) {
                self.group = kb::data().groups.iter().position(|x| x == g);
            }
            self.layer = match p.next() {
                Some("shift") => "shift",
                Some("ctrl") => "ctrl",
                Some("alt") => "alt",
                _ => "",
            };
            self.key = p.next().filter(|k| !k.is_empty()).map(String::from);
            // :<tab>:<input>: a joystick's tab ("1") and one of its inputs picked ("js1_button15")
            self.tab = p.next().and_then(|t| t.parse().ok());
            self.input = p.next().filter(|i| !i.is_empty()).map(String::from);
        });
    }

    /// Re-read actionmaps.xml when the game has saved it (looked at every 2 s while open).
    fn refresh(&mut self) {
        if self.checked.is_some_and(|t| t.elapsed().as_secs_f32() < 2.0) && !self.bound.is_empty() {
            return;
        }
        self.checked = Some(Instant::now());
        // SC_NETMON_KEYBINDS=<file> (screenshots): another actionmaps.xml
        let path = std::env::var_os("SC_NETMON_KEYBINDS").map(std::path::PathBuf::from).unwrap_or_else(kb::profile_path);
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if path == self.path && modified == self.read_at && !self.bound.is_empty() {
            return;
        }
        let profile = kb::read(&path);
        self.found = profile.is_some();
        let profile = profile.unwrap_or_default();
        self.path = path;
        self.read_at = modified;
        self.sticks = profile.sticks.clone();
        self.ids = profile.ids.clone();
        self.bound = kb::merge(&profile);
        self.clashes = kb::clashes(&self.bound);
        self.keyless = kb::keyless(&self.bound);
    }

    fn stick_name(&self, n: u8) -> String {
        self.names
            .get(&n)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .or_else(|| self.sticks.get(&n).map(|p| kb::short_name(p)))
            .unwrap_or(format!("Stick {n}"))
    }

    fn show(&self, input: &str) -> String {
        kb::show(input, &|n| self.stick_name(n))
    }

    fn save_names(&self) {
        let p = names_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, serde_json::json!({ "names": self.names, "diagrams": self.diagrams, "fixes": self.fixes, "skipped": self.skipped }).to_string());
    }

    /// Does a row pass the filters?
    fn shown(&self, k: usize) -> bool {
        let b = &self.bound[k];
        let a = b.act();
        let visible: Vec<&String> = b.inputs.iter().filter(|i| kb::dev(i) != Some(Dev::Gamepad)).collect();
        let q = self.search.trim().to_lowercase();
        // a search, or one input picked, looks in every group
        if q.is_empty() && self.input.is_none() {
            if self.group.is_some_and(|g| g != a.group) {
                return false;
            }
        } else {
            let hit = a.label.to_lowercase().contains(&q)
                || a.text.to_lowercase().contains(&q)
                || kb::data().groups[a.group].to_lowercase().contains(&q)
                || visible.iter().any(|i| self.show(i).to_lowercase().contains(&q));
            if !hit {
                return false;
            }
        }
        if let Some(d) = self.device {
            if !visible.iter().any(|i| kb::dev(i) == Some(d)) {
                return false;
            }
        }
        if !self.show_unbound && visible.is_empty() {
            return false;
        }
        if self.mine_only && b.mine.is_empty() {
            return false;
        }
        if self.clash_only && !self.clashes.iter().any(|c| c.actions.contains(&k)) {
            return false;
        }
        if let Some(key) = &self.key {
            if !visible.iter().any(|i| kb::key_of(i).is_some_and(|(kk, _)| kk == key) && kb::layer(i) == self.layer) {
                return false;
            }
        }
        if let Some(input) = &self.input {
            if !visible.iter().any(|i| *i == input) {
                return false;
            }
        }
        true
    }

    pub fn page(&mut self, ui: &mut Ui, full: Vec2) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.chosen_box.take().is_none() && self.pending.take().is_none() && self.key.take().is_none() && self.input.take().is_none() {
            self.open = false;
        }
        self.refresh();
        self.screenshot_pick();
        self.live_upkeep(ui);
        // a Joystick Diagrams file dropped on the window: the picture for the stick tab that's open
        let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(path) = dropped.into_iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"))) {
            match self.tab {
                Some(n) => self.import_picture(n, &path),
                None => self.import_note = Some(("Open a stick's tab first, then drop its file.".into(), WARN)),
            }
        }
        let gap = 10.0;
        let left = 280.0;
        let right = 340.0;
        let mid = (full.x - left - right - 2.0 * gap).max(560.0);
        // title line
        ui.horizontal(|ui| {
            ui.label(big("Keybinds", 19.0, TEXT));
            let changed = self.bound.iter().filter(|b| !b.mine.is_empty()).count();
            let src = if self.found {
                let chan = self.path.ancestors().nth(6).and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                format!("Your actionmaps.xml ({chan}) over the game's defaults · {} actions · {changed} changed by you", self.bound.len())
            } else {
                format!("No actionmaps.xml found, so these are the game's defaults · {} actions", self.bound.len())
            };
            ui.label(RichText::new(src).size(12.0).color(DIM)).on_hover_text(self.path.display().to_string());
        });
        ui.add_space(4.0);
        let h = full.y - 34.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            column(ui, "kb-left", left, h, |ui| self.find_card(ui));
            column(ui, "kb-mid", mid, h, |ui| {
                self.controls_card(ui);
                self.table_card(ui);
            });
            column(ui, "kb-right", right, h, |ui| {
                self.reset_banner(ui);
                self.checks_card(ui);
                self.backups_card(ui);
                self.devices_card(ui);
            });
        });
    }

    fn find_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            header(ui, "Find", |_| {});
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search actions or keys…").desired_width(ui.available_width() - 8.0));
            ui.add_space(4.0);
            ui.label(label("Device"));
            let mut devs = vec![(None, "All".to_string()), (Some(Dev::Keyboard), "Keyboard".into()), (Some(Dev::Mouse), "Mouse".into())];
            let mut sticks: Vec<u8> = self.sticks.keys().copied().collect();
            for b in &self.bound {
                for i in &b.inputs {
                    if let Some(Dev::Stick(n)) = kb::dev(i) {
                        if !sticks.contains(&n) {
                            sticks.push(n);
                        }
                    }
                }
            }
            sticks.sort();
            devs.extend(sticks.iter().map(|&n| (Some(Dev::Stick(n)), self.stick_name(n))));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for (d, name) in devs {
                    if chip(ui, &name, self.device == d) {
                        self.device = d;
                    }
                }
            });
            ui.add_space(4.0);
            ui.checkbox(&mut self.mine_only, "Changed by me");
            ui.checkbox(&mut self.clash_only, "Clashes only");
            ui.checkbox(&mut self.show_unbound, "Show unbound");
            ui.add_space(4.0);
            ui.label(label("Group"));
            let groups = &kb::data().groups;
            let count = |g: Option<usize>| self.bound.iter().filter(|b| g.is_none_or(|g| b.act().group == g)).count();
            let mut pick = None;
            let w = ui.available_width();
            for g in std::iter::once(None).chain((0..groups.len()).map(Some)) {
                let on = self.group == g;
                let name = g.map(|g| groups[g].as_str()).unwrap_or("All groups");
                let clash = g.is_some_and(|g| self.clashes.iter().any(|c| c.group == g));
                // painted at a fixed width (nested layouts would widen the column)
                let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                let p = ui.painter();
                if on {
                    p.rect(r, CornerRadius::same(5), BLUE_BG, Stroke::new(1.0_f32, BLUE_LINE), egui::StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(r, CornerRadius::same(5), INSET);
                }
                let n = count(g).to_string();
                p.text(pos2(r.right() - 7.0, r.center().y), Align2::RIGHT_CENTER, &n, egui::FontId::monospace(11.5), DIM);
                if clash {
                    p.circle_filled(pos2(r.right() - 40.0, r.center().y), 3.0, WARN);
                }
                let fid = egui::FontId::proportional(12.5);
                let room = w - 60.0;
                let mut t = name.to_string();
                while t.chars().count() > 1 && ui.fonts(|f| f.layout_no_wrap(t.clone(), fid.clone(), TEXT).size().x) > room {
                    t.pop();
                }
                if t.len() < name.len() {
                    t.pop();
                    t.push('…');
                }
                let resp = if t.len() < name.len() { resp.on_hover_text(name) } else { resp };
                ui.painter().text(pos2(r.left() + 7.0, r.center().y), Align2::LEFT_CENTER, t, fid, if on { BLUE_TXT } else { TEXT });
                if resp.clicked() {
                    pick = Some(g);
                }
            }
            if let Some(g) = pick {
                self.group = g;
                self.search.clear();
                self.picked = None;
            }
        });
    }

    /// The game's joystick numbers to show tabs for: the ones in actionmaps.xml, and any bound.
    fn stick_numbers(&self) -> Vec<u8> {
        let mut v: Vec<u8> = self.sticks.keys().copied().collect();
        for b in &self.bound {
            for i in &b.inputs {
                if let Some(Dev::Stick(n)) = kb::dev(i) {
                    if !v.contains(&n) {
                        v.push(n);
                    }
                }
            }
        }
        v.sort();
        v
    }

    /// The plugged-in device that is the game's joystick n.
    fn device_of(&self, n: u8) -> Option<&crate::sticks::Device> {
        let game = self.sticks.get(&n)?;
        self.devices.iter().find(|d| crate::sticks::is_game_device(d, game, self.ids.get(&n).copied()))
    }

    /// The game's joystick number of a plugged-in device.
    fn number_of(&self, path: &str) -> Option<u8> {
        let d = self.devices.iter().find(|d| d.path == path)?;
        self.sticks.iter().find(|(n, g)| crate::sticks::is_game_device(d, g, self.ids.get(n).copied())).map(|(n, _)| *n)
    }

    /// Keep the device list fresh, run the live reader while LIVE is on, and follow presses.
    fn live_upkeep(&mut self, ui: &Ui) {
        if self.live && crate::sticks::SUPPORTED {
            crate::sticks::set_live(true);
            let (devs, _, last, fresh) = crate::sticks::snapshot();
            if !devs.is_empty() {
                self.devices = devs;
            }
            // a box picked and an axis moved well away from where it was: that axis is the box's
            if self.correcting && self.chosen_box.is_some() {
                if let Some(n) = self.tab {
                    if let Some(d) = self.device_of(n).cloned() {
                        let now = crate::sticks::snapshot_peek().1.get(&d.path).map(|st| st.axes.clone()).unwrap_or_default();
                        match &self.axis_base {
                            Some((path, base)) if *path == d.path => {
                                let moved = now.iter().zip(base).enumerate().filter(|(_, (a, b))| (*a - *b).abs() > 0.35).max_by(|x, y| (x.1 .0 - x.1 .1).abs().total_cmp(&(y.1 .0 - y.1 .1).abs()));
                                if let Some((k, _)) = moved {
                                    if let (Some(name), Some(slot)) = (d.axis_names().get(k).cloned(), self.chosen_box.take()) {
                                        self.axis_base = None;
                                        self.correct_box(n, &slot, &name);
                                    }
                                }
                            }
                            _ if !now.is_empty() => self.axis_base = Some((d.path.clone(), now)),
                            _ => {}
                        }
                    }
                }
            } else {
                self.axis_base = None;
            }
            if fresh && self.correcting {
                if let Some(p) = &last {
                    if let Some(n) = self.number_of(&p.path).filter(|n| Some(*n) == self.tab) {
                        match self.chosen_box.take() {
                            Some(slot) => self.correct_box(n, &slot, &p.input),
                            None => self.pending = Some(p.input.clone()),
                        }
                    }
                }
            } else if fresh && self.follow {
                if let Some(p) = last {
                    if let Some(n) = self.number_of(&p.path) {
                        self.tab = Some(n);
                        self.input = Some(format!("js{n}_{}", p.input));
                        self.key = None;
                        self.picked = None;
                    }
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        } else {
            if crate::sticks::is_live() {
                crate::sticks::set_live(false);
            }
            if self.scanned.is_none_or(|t| t.elapsed().as_secs() >= 3) {
                self.scanned = Some(Instant::now());
                self.devices = crate::sticks::devices();
            }
        }
    }

    fn controls_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            header(ui, "Controls", |ui| {
                if crate::sticks::SUPPORTED {
                    let (fg, line) = if self.live { (OK, OK_LINE) } else { (DIM, LINE2) };
                    if pill(ui, if self.live { "● LIVE" } else { "LIVE" }, fg, line)
                        .interact(Sense::click())
                        .on_hover_text("Light up what you press on your sticks, throttles and button boxes (never the keyboard)")
                        .clicked()
                    {
                        self.live = !self.live;
                        self.follow = true;
                    }
                }
            });
            // tabs: the keyboard and each joystick
            let tabs: Vec<(Option<u8>, String)> = std::iter::once((None, "Keyboard".to_string())).chain(self.stick_numbers().into_iter().map(|n| (Some(n), self.stick_name(n)))).collect();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                for (t, name) in tabs {
                    if chip(ui, &name, self.tab == t) {
                        self.tab = t;
                        self.key = None;
                    }
                }
            });
            if self.live {
                self.pressed_strip(ui);
            }
            if let Some(n) = self.tab {
                self.stick_panel(ui, n);
                return;
            }
            ui.horizontal(|ui| {
                for (name, l) in [("Base", ""), ("Shift", "shift"), ("Ctrl", "ctrl"), ("Alt", "alt")].iter() {
                    if chip(ui, name, self.layer == *l) {
                        self.layer = l;
                        self.key = None;
                    }
                }
            });
            let grp = self.group.map(|g| kb::data().groups[g].clone());
            let note = match &grp {
                Some(g) => format!("Blue: {g} · grey: bound elsewhere · green dot: changed by you · click a key to list it"),
                None => "Bound keys are lit · green dot: changed by you · click a key to list it".into(),
            };
            ui.add(Label::new(RichText::new(note).size(11.0).color(FAINT)).wrap());
            // what's on each key in this layer
            let mut on: HashMap<String, Vec<usize>> = HashMap::new();
            for (k, b) in self.bound.iter().enumerate() {
                for i in &b.inputs {
                    if let Some((key, _)) = kb::key_of(i) {
                        if kb::layer(i) == self.layer {
                            on.entry(key.to_string()).or_default().push(k);
                        }
                    }
                }
            }
            let w = ui.available_width();
            let units = 15.0 + 0.5 + 3.0;
            let u = (w / units).min(52.0);
            let kh = u * 0.86;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, kh * 6.0 + u * 0.14 * 5.0), Sense::hover());
            let origin = rect.min;
            let mut clicked: Option<String> = None;
            let mut draw = |ui: &mut Ui, key: &str, r: Rect| {
                let ks = on.get(key).cloned().unwrap_or_default();
                let in_group = ks.iter().any(|&k| self.group.is_none_or(|g| self.bound[k].act().group == g));
                let mine = ks.iter().any(|&k| self.bound[k].inputs.iter().any(|i| kb::key_of(i).is_some_and(|(kk, _)| kk == key) && kb::layer(i) == self.layer && self.bound[k].is_mine(i)));
                let picked = self.key.as_deref() == Some(key);
                let lit = !ks.is_empty();
                let (fill, line, fg) = if picked {
                    (Color32::from_rgb(0x1a, 0x3a, 0x52), BLUE_TXT, BLUE_TXT)
                } else if lit && in_group && self.group.is_some() {
                    (BLUE_BG, BLUE_LINE, BLUE_TXT)
                } else if lit {
                    (Color32::from_rgb(0x1a, 0x24, 0x32), LINE2, TEXT)
                } else {
                    (INSET, LINE, FAINT)
                };
                let p = ui.painter();
                p.rect(r, CornerRadius::same(4), fill, Stroke::new(1.0_f32, line), egui::StrokeKind::Inside);
                p.text(r.left_top() + Vec2::new(4.0, 3.0), Align2::LEFT_TOP, cap(key), egui::FontId::proportional((u * 0.22).clamp(9.0, 11.5)), fg);
                if lit {
                    let first = ks.iter().find(|&&k| self.group.is_none_or(|g| self.bound[k].act().group == g)).or(ks.first()).copied().unwrap();
                    let text = &self.bound[first].act().label;
                    let fid = egui::FontId::proportional((u * 0.18).clamp(7.5, 9.5));
                    let room = r.width() - 8.0;
                    let mut t = text.clone();
                    while t.chars().count() > 1 && ui.fonts(|f| f.layout_no_wrap(t.clone(), fid.clone(), fg).size().x) > room {
                        t.pop();
                    }
                    if t.len() < text.len() {
                        t.pop();
                        t.push('…');
                    }
                    p.text(r.left_bottom() + Vec2::new(4.0, -3.0), Align2::LEFT_BOTTOM, t, fid, if in_group && self.group.is_some() { BLUE_TXT } else { DIM });
                }
                if mine {
                    p.circle_filled(r.right_top() + Vec2::new(-6.0, 6.0), 2.5, OK);
                }
                let resp = ui.interact(r, ui.id().with(("kbkey", key)), Sense::click());
                let resp = if lit {
                    let groups = &kb::data().groups;
                    let list: Vec<String> = ks.iter().map(|&k| format!("{}  ({})", self.bound[k].act().label, groups[self.bound[k].act().group])).collect();
                    resp.on_hover_text(list.join("\n"))
                } else {
                    resp
                };
                if resp.clicked() {
                    clicked = Some(key.to_string());
                }
            };
            for (row, keys) in ROWS.iter().enumerate() {
                let mut x = 0.0;
                let y = row as f32 * (kh + u * 0.14);
                for (key, wu) in keys.iter() {
                    if !key.is_empty() {
                        let r = Rect::from_min_size(origin + Vec2::new(x * u, y), Vec2::new(wu * u - u * 0.1, kh));
                        draw(ui, key, r);
                    }
                    x += wu;
                }
            }
            for (key, cx, cy) in NAV.iter() {
                let r = Rect::from_min_size(origin + Vec2::new((15.5 + cx) * u, cy * (kh + u * 0.14)), Vec2::new(u * 0.9, kh));
                draw(ui, key, r);
            }
            if let Some(k) = clicked {
                self.key = if self.key.as_deref() == Some(k.as_str()) { None } else { Some(k) };
                self.picked = None;
            }
        });
    }

    /// The last live press and what it does.
    fn pressed_strip(&mut self, ui: &mut Ui) {
        let (_, _, last) = crate::sticks::snapshot_peek();
        Frame::new().fill(Color32::from_rgb(0x12, 0x28, 0x1e)).stroke(Stroke::new(1.0_f32, OK_LINE)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(9, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(p) = last else {
                let n = self.devices.len();
                ui.label(RichText::new(if n == 0 { "LIVE: no joysticks found".to_string() } else { format!("LIVE: press a button on any of your {n} devices") }).size(12.0).color(DIM));
                return;
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Just pressed:").size(12.0).color(DIM));
                match self.number_of(&p.path) {
                    Some(n) => {
                        let input = format!("js{n}_{}", p.input);
                        ui.label(RichText::new(self.show(&input)).size(12.0).monospace().color(OK));
                        let mut labels: Vec<&str> = self.bound.iter().filter(|b| b.inputs.contains(&input)).map(|b| b.act().label.as_str()).collect();
                        labels.dedup();
                        let t = if labels.is_empty() { "nothing bound".to_string() } else { labels.join("  ·  ") };
                        ui.label(RichText::new(format!("→  {t}")).size(12.0).color(if labels.is_empty() { FAINT } else { TEXT }));
                    }
                    None => {
                        let name = self.devices.iter().find(|d| d.path == p.path).map(|d| d.name.clone()).unwrap_or_default();
                        ui.label(RichText::new(format!("{name} · {}", p.input)).size(12.0).monospace().color(OK));
                        ui.label(RichText::new("(this device isn't in your actionmaps.xml)").size(11.5).color(FAINT));
                    }
                }
            });
        });
    }

    /// One joystick as it reports itself: a tile per button (and hat direction) with what it
    /// does, a bar per axis; lit as you press them with LIVE on.
    /// A key for a device's imported picture: its USB ids, else its name.
    fn device_key(&self, n: u8) -> String {
        match self.ids.get(&n) {
            Some((v, p)) => format!("{v:04x}-{p:04x}"),
            None => self.sticks.get(&n).map(|s| s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect()).unwrap_or(format!("stick{n}")),
        }
    }

    /// The pictures on this PC that may fit joystick n, best first.
    fn choices(&mut self, n: u8) -> Vec<crate::stick_import::Choice> {
        let key = self.device_key(n);
        if !self.choice_cache.contains_key(&key) {
            let name = self.sticks.get(&n).cloned().unwrap_or_default();
            let c = crate::stick_import::choices(self.ids.get(&n).copied(), &name);
            self.choice_cache.insert(key.clone(), c);
        }
        self.choice_cache[&key].clone()
    }

    fn stick_panel(&mut self, ui: &mut Ui, n: u8) {
        let key = self.device_key(n);
        // no picture yet, and one on this PC surely fits (a fixed product, matched by its USB ids or name): use it
        if !self.diagrams.contains_key(&key) && !self.skipped.contains(&key) && self.auto_tried.insert(key.clone()) {
            let c = self.choices(n);
            if let Some(sure) = crate::stick_import::sure(&c).cloned() {
                self.import_picture(n, &sure.path);
                if let Some((t, _)) = &mut self.import_note {
                    *t = format!("{t} Picked for this stick from the pictures on this PC; Remove goes back to the drawing.");
                }
            }
        }
        if self.diagrams.contains_key(&key) && self.picture_panel(ui, n, &key) {
            self.picture_row(ui, n, &key);
            return;
        }
        self.stick_grid(ui, n);
        self.picture_row(ui, n, &key);
    }

    /// The box `slot` (as the file has it) is the control that sends `pressed`, on joystick n.
    fn correct_box(&mut self, n: u8, slot: &str, pressed: &str) {
        let key = self.device_key(n);
        let Some(slots) = self.pictures.get(&key).map(|p| p.0.slots.clone()) else { return };
        let f = self.fixes.entry(key.clone()).or_default();
        crate::stick_import::correct(f, &slots, slot, pressed);
        if f.is_empty() {
            self.fixes.remove(&key);
        }
        self.save_names();
    }

    /// Import a Joystick Diagrams file for the game's joystick n.
    fn import_picture(&mut self, n: u8, from: &std::path::Path) {
        let key = self.device_key(n);
        match crate::stick_import::import(from, &key) {
            Ok(file) => {
                self.diagrams.insert(key.clone(), file);
                self.pictures.remove(&key);
                // a left-hand ALPHA numbers part of its thumb cluster unlike the file: start from what a real one sends
                let name = from.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                let from_maps = std::fs::read_to_string(from).is_ok_and(|t| crate::stick_import::made_from_maps(&t));
                match crate::stick_import::known_fixes(&name, from_maps) {
                    Some(f) => {
                        self.fixes.insert(key.clone(), f);
                    }
                    None => {
                        self.fixes.remove(&key);
                    }
                }
                self.save_names();
                self.import_note = Some((format!("Using {} for {}.", from.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), self.stick_name(n)), OK));
            }
            Err(e) => self.import_note = Some((e, BAD)),
        }
    }

    /// Under a stick: the imported picture in use (and Remove), or how to import one.
    fn picture_row(&mut self, ui: &mut Ui, n: u8, key: &str) {
        ui.add_space(4.0);
        Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(9, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(file) = self.diagrams.get(key).cloned() {
                let from_maps = self.pictures.get(key).is_some_and(|p| p.0.from_maps);
                ui.horizontal_wrapped(|ui| {
                    let credit = if from_maps {
                        "Picture: made by Star-Panel from the maker's own button map or manual, in Joystick Diagrams' format (github.com/Rexeh/joystick-diagrams); kept on this PC."
                    } else {
                        "Picture: Joystick Diagrams (github.com/Rexeh/joystick-diagrams), the maker's render; kept on this PC."
                    };
                    ui.label(RichText::new(credit).size(11.5).color(DIM));
                    if ui.small_button("Remove").on_hover_text("Back to Star-Panel's own drawing").clicked() {
                        self.diagrams.remove(key);
                        self.pictures.remove(key);
                        self.fixes.remove(key);
                        self.skipped.insert(key.to_string());
                        let _ = std::fs::remove_file(crate::stick_import::folder().join(&file));
                        self.save_names();
                    }
                });
                // correcting the boxes: with LIVE, press a control, then click the box where it really is
                let fixed = self.fixes.get(key).map(|f| f.len()).unwrap_or(0);
                // a file whose boxes start without numbers (VKB's): how many are numbered so far
                let unset: Vec<String> = self.pictures.get(key).map(|p| p.0.slots.iter().filter(|s| crate::stick_import::is_unset(&s.input)).map(|s| s.input.clone()).collect()).unwrap_or_default();
                let numbered = unset.iter().filter(|i| self.fixes.get(key).and_then(|f| f.get(*i)).is_some_and(|v| !crate::stick_import::is_unset(v))).count();
                ui.horizontal_wrapped(|ui| {
                    let label = if self.correcting { "Done correcting" } else { "Correct the boxes" };
                    if ui.button(label).on_hover_text("When a press lights the wrong box: press the control, then click the box where it really is").clicked() {
                        self.correcting = !self.correcting;
                        self.pending = None;
                        self.chosen_box = None;
                        if self.correcting && crate::sticks::SUPPORTED {
                            self.live = true;
                        }
                    }
                    if !unset.is_empty() {
                        let col = if numbered == unset.len() { OK } else { DIM };
                        ui.label(RichText::new(format!("{numbered} of {} boxes numbered for your stick", unset.len())).size(11.5).color(col));
                    }
                    if fixed > 0 {
                        if unset.is_empty() {
                            ui.label(RichText::new(format!("{fixed} box{} corrected for your stick", if fixed == 1 { "" } else { "es" })).size(11.5).color(DIM));
                        }
                        if ui.small_button("Reset").on_hover_text(if unset.is_empty() { "Back to the file's own numbering" } else { "Clear the numbers you gave the boxes" }).clicked() {
                            self.fixes.remove(key);
                            self.save_names();
                        }
                    }
                    // only for a VIRPIL left-hand base ("L-VPC ...")
                    let left_vpc = self.ids.get(&n).is_some_and(|(v, _)| *v == 0x3344) && self.sticks.get(&n).is_some_and(|s| s.trim_start().starts_with("L-"));
                    if left_vpc && !from_maps && fixed == 0 && ui.small_button("Use the left ALPHA's numbering").on_hover_text("What a real left-hand Constellation ALPHA sends, where it differs from its file").clicked() {
                        self.fixes.insert(key.to_string(), crate::stick_import::alpha_left_fixes());
                        self.save_names();
                    }
                });
                // how to correct the diagram (open while correcting)
                egui::CollapsingHeader::new(RichText::new("How to correct the diagram").size(11.5).color(BLUE_TXT))
                    .id_salt(("how-to-correct", n))
                    .open(if self.correcting { Some(true) } else { None })
                    .show(ui, |ui| {
                        for (k, step) in [
                            "Click Correct the boxes (it turns LIVE on).",
                            "Click the box that's wrong, or one with no number yet: it turns orange.",
                            "Press the control on your stick that belongs in that box (for an axis box, move the axis well over). The box takes it, and the box that showed it before takes the old one (a swap), so nothing shows twice.",
                            "Or the other way round: press a control first, then click the box where it really is.",
                            "Each box shows the number it stands for while you correct; green means corrected.",
                            "Click Done correcting. Corrections are kept for this stick; Reset goes back to the file's numbering.",
                        ]
                        .iter()
                        .enumerate()
                        {
                            ui.add(Label::new(RichText::new(format!("{}. {step}", k + 1)).size(11.5).color(DIM)).wrap());
                        }
                        ui.add(Label::new(RichText::new("Hats: do each direction (up, right, down, left) and the press as their own boxes. Two-stage triggers: a half press, then a full press. Esc lets go of a picked box.").size(11.0).color(FAINT)).wrap());
                    });
                if self.correcting {
                    let t = match (&self.chosen_box, &self.pending) {
                        (Some(_), _) => "Box picked: now press its control on the stick (click the box again to let go).".to_string(),
                        (None, Some(p)) => format!("Pressed {}: now click the box where that control is.", kb::show(&format!("js{n}_{p}"), &|_| String::new()).trim_start_matches(" · ")),
                        (None, None) if crate::sticks::SUPPORTED => "Click a box, then press the control it belongs to (or press first, then click).".to_string(),
                        (None, None) => "LIVE input isn't available here, so presses can't be read.".to_string(),
                    };
                    ui.label(RichText::new(t).size(12.0).strong().color(OK));
                }
            } else {
                self.sticks_offer(ui);
                // pictures already on this PC (stick-templates/): this stick's maker's, best match first
                let choices = self.choices(n);
                if !choices.is_empty() {
                    ui.add(Label::new(RichText::new("Pictures on this PC (best match first; pick the one for your grip):").size(11.5).color(DIM)).wrap());
                    let mut use_path = None;
                    ui.horizontal_wrapped(|ui| {
                        for c in choices.iter().take(6) {
                            if ui.small_button(&c.name).on_hover_text(c.path.display().to_string()).clicked() {
                                use_path = Some(c.path.clone());
                            }
                        }
                        if choices.len() > 6 {
                            egui::ComboBox::from_id_salt(("all-pictures", n)).selected_text(format!("All {}…", choices.len())).show_ui(ui, |ui| {
                                for c in &choices {
                                    if ui.selectable_label(false, &c.name).clicked() {
                                        use_path = Some(c.path.clone());
                                    }
                                }
                            });
                        }
                    });
                    if let Some(p) = use_path {
                        self.import_picture(n, &p);
                    }
                    ui.add_space(4.0);
                }
                ui.add(Label::new(RichText::new("Or another picture (a Joystick Diagrams .svg): choose the file, or drop it on this window.").size(11.5).color(DIM)).wrap());
                let answer = self.choosing.as_ref().filter(|(m, _)| *m == n).and_then(|(_, a)| a.lock().ok()?.clone());
                if let Some(got) = answer {
                    self.choosing = None;
                    if let Some(path) = got {
                        self.import_picture(n, &path);
                    }
                }
                if self.choosing.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Choose the file in the window that opened…").size(11.5).color(DIM));
                    });
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                } else if ui.button("Choose a file…").clicked() {
                    // the system's own file window, opened wherever it last was (no folder given)
                    let a = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let to = std::sync::Arc::clone(&a);
                    std::thread::spawn(move || {
                        let got = rfd::FileDialog::new().set_title("A picture of your stick").add_filter("Stick picture (.svg)", &["svg"]).pick_file();
                        if let Ok(mut t) = to.lock() {
                            *t = Some(got);
                        }
                    });
                    self.choosing = Some((n, a));
                }
            }
            if let Some((t, c)) = &self.import_note {
                ui.add(Label::new(RichText::new(t).size(11.5).color(*c)).wrap());
            }
        });
    }

    /// The stick pictures download: offered when they're not on this PC, or newer ones are out.
    fn sticks_offer(&mut self, ui: &mut Ui) {
        if crate::stick_pack::take_new() {
            self.sticks_installed = crate::stick_pack::installed();
            self.choice_cache.clear();
            self.auto_tried.clear();
        }
        // SC_NETMON_STICKS_GET=1 (screenshots, with SC_NETMON_STICKS): as if Download was clicked
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            if std::env::var_os("SC_NETMON_STICKS_GET").is_some() && std::env::var_os("SC_NETMON_STICKS").is_some() {
                crate::stick_pack::get();
            }
        });
        let job = crate::stick_pack::state();
        let offered = self.sticks_offered.as_ref();
        let newer = offered.is_some_and(|o| o.pack > self.sticks_installed);
        let size = offered.map(|o| format!(" ({:.0} MB)", o.size as f64 / 1e6)).unwrap_or_default();
        let ask = match (&job, self.sticks_installed) {
            (crate::stick_pack::Job::Busy, _) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Downloading the stick pictures…").size(11.5).color(DIM));
                });
                None
            }
            (crate::stick_pack::Job::Done(k), _) => {
                ui.add(Label::new(RichText::new(format!("{k} stick pictures are on this PC now.")).size(11.5).color(OK)).wrap());
                None
            }
            (crate::stick_pack::Job::Failed(e), _) => {
                ui.add(Label::new(RichText::new(format!("The stick pictures didn't download: {e}")).size(11.5).color(BAD)).wrap());
                Some("Try again")
            }
            (_, 0) => {
                let what = offered.map(|o| format!("{} sticks", o.count)).unwrap_or("many sticks".into());
                ui.add(Label::new(RichText::new(format!("Pictures of {what} (VIRPIL, VKB, Thrustmaster, WinWing, Logitech and Saitek, Turtle Beach), with a box beside every control, are an optional download:")).size(11.5).color(DIM)).wrap());
                Some("Download stick pictures")
            }
            _ if newer => {
                ui.add(Label::new(RichText::new("Newer stick pictures are out:").size(11.5).color(DIM)).wrap());
                Some("Update stick pictures")
            }
            _ => None,
        };
        if let Some(label) = ask {
            if ui.button(format!("{label}{size}")).on_hover_text("From Star-Panel's GitHub; checked against Star-Panel's signature before anything is kept").clicked() {
                crate::stick_pack::get();
            }
            ui.add_space(4.0);
        }
    }

    /// The imported picture with your bindings in its boxes, lit as you press them. False if the
    /// file can't be read or drawn (then the drawing is shown instead).
    fn picture_panel(&mut self, ui: &mut Ui, n: u8, key: &str) -> bool {
        if !self.pictures.contains_key(key) {
            let Some(t) = self.diagrams.get(key).and_then(|f| crate::stick_import::load(f)) else { return false };
            self.pictures.insert(key.to_string(), (t, None, 0));
        }
        let w = ui.available_width();
        let ppp = ui.ctx().pixels_per_point();
        let want = (w * ppp).round() as u32;
        {
            let (t, tex, at) = self.pictures.get_mut(key).unwrap();
            if tex.is_none() || (*at as f32 - want as f32).abs() > want as f32 * 0.1 {
                match t.render(want.max(64)) {
                    Some((pw, ph, px)) => {
                        *tex = Some(ui.ctx().load_texture(format!("stick-{key}"), egui::ColorImage::from_rgba_unmultiplied([pw as usize, ph as usize], &px), egui::TextureOptions::LINEAR));
                        *at = want;
                    }
                    None => return false,
                }
            }
        }
        let (view, slots, tex) = {
            let (t, tex, _) = &self.pictures[key];
            (t.view, t.slots.clone(), tex.clone().unwrap())
        };
        let scale = w / view[2];
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, view[3] * scale), Sense::hover());
        ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        let to = |x: f32, y: f32| rect.min + Vec2::new((x - view[0]) * scale, (y - view[1]) * scale);
        // what's held now on this stick
        let dev = self.device_of(n).cloned();
        let live = if self.live { dev.as_ref().and_then(|d| crate::sticks::snapshot_peek().1.get(&d.path).cloned()) } else { None };
        let held = |input: &str| -> bool {
            let (Some(s), Some(d)) = (live.as_ref(), dev.as_ref()) else { return false };
            if let Some(k) = input.strip_prefix("button").and_then(|k| k.parse::<usize>().ok()) {
                return s.pressed.get(k.wrapping_sub(1)).copied().unwrap_or(false);
            }
            if let Some(rest) = input.strip_prefix("hat") {
                let (h, dir) = rest.split_once('_').unwrap_or(("1", ""));
                let (x, y) = s.hats.get(h.parse::<usize>().unwrap_or(1).wrapping_sub(1)).copied().unwrap_or((0, 0));
                return match dir { "up" => y < 0, "down" => y > 0, "left" => x < 0, "right" => x > 0, _ => false };
            }
            d.axis_names().iter().position(|a| a == input).and_then(|k| s.axes.get(k)).is_some_and(|v| (v - 0.5).abs() > 0.06)
        };
        let groups = &kb::data().groups;
        let mut clicked = None;
        let fixes = self.fixes.get(key).cloned().unwrap_or_default();
        let mut correct_to: Option<String> = None;
        let axes = dev.as_ref().map(|d| d.axis_names());
        let prefix_n = format!("js{n}_");
        let bound_here = |i: &str| self.bound.iter().any(|b| b.inputs.iter().any(|x| x.strip_prefix(&prefix_n) == Some(i)));
        for slot in &slots {
            // your correction first; else the file's own, with its "Z" read as the twist where this stick has Rz
            let input = match fixes.get(&slot.input) {
                Some(f) => f.clone(),
                None => crate::stick_import::axis_alias(&slot.input, axes.as_deref(), &bound_here),
            };
            let full = format!("js{n}_{input}");
            let ks: Vec<usize> = (0..self.bound.len()).filter(|&k| self.bound[k].inputs.contains(&full)).collect();
            let b = slot.rect.map(|r| Rect::from_min_max(to(r[0], r[1]), to(r[0] + r[2], r[1] + r[3]))).unwrap_or_else(|| Rect::from_center_size(to(slot.at.0, slot.at.1), Vec2::new(80.0 * scale, 30.0 * scale)));
            let b = b.shrink(1.5 * scale.max(0.5));
            let is_held = held(&input);
            let in_group = self.group.is_some() && ks.iter().any(|&k| self.group == Some(self.bound[k].act().group));
            let picked = self.input.as_deref() == Some(full.as_str());
            let mine = ks.iter().any(|&k| self.bound[k].is_mine(&full));
            let chosen = self.correcting && self.chosen_box.as_deref() == Some(slot.input.as_str());
            let (fill, line) = if chosen {
                (Color32::from_rgb(255, 236, 196), Color32::from_rgb(214, 140, 20))
            } else if is_held {
                (Color32::from_rgb(196, 244, 220), Color32::from_rgb(20, 150, 95))
            } else if picked {
                (Color32::from_rgb(205, 228, 250), Color32::from_rgb(30, 110, 190))
            } else if in_group {
                (Color32::from_rgb(222, 238, 252), Color32::from_rgb(70, 140, 200))
            } else {
                (Color32::WHITE, Color32::TRANSPARENT)
            };
            let p = ui.painter();
            p.rect(b, CornerRadius::same(3), fill, Stroke::new(if line == Color32::TRANSPARENT { 0.0 } else { 1.6_f32 }, line), egui::StrokeKind::Inside);
            let label = ks.iter().copied().find(|&k| self.group == Some(self.bound[k].act().group)).or(ks.first().copied()).map(|k| self.bound[k].act().label.clone());
            let unset = crate::stick_import::is_unset(&input);
            let (text, col) = match &label {
                Some(l) => (l.clone(), Color32::from_rgb(24, 28, 34)),
                None if unset => ("no number yet".to_string(), Color32::from_rgb(170, 150, 120)),
                None => ("—".to_string(), Color32::from_rgb(150, 156, 164)),
            };
            // fit: up to two lines in the box, shrinking the font a little first
            let mut size = (b.height() * 0.36).clamp(7.0, 11.5);
            let mut g = ui.fonts(|f| f.layout(text.clone(), egui::FontId::proportional(size), col, b.width() - 6.0));
            while (g.rows.len() > 2 || g.size().y > b.height() - 2.0) && size > 7.0 {
                size -= 0.5;
                g = ui.fonts(|f| f.layout(text.clone(), egui::FontId::proportional(size), col, b.width() - 6.0));
            }
            // still too big: one line, cut short (the whole name is in the hover text)
            if g.rows.len() > 2 || g.size().y > b.height() - 2.0 {
                let fid = egui::FontId::proportional(size);
                let mut t = text.clone();
                while t.chars().count() > 1 && ui.fonts(|f| f.layout_no_wrap(format!("{t}…"), fid.clone(), col).size().x) > b.width() - 6.0 {
                    t.pop();
                }
                g = ui.fonts(|f| f.layout_no_wrap(format!("{}…", t.trim_end()), fid, col));
            }
            ui.painter().galley(b.center() - g.size() / 2.0, g, col);
            if ks.len() > 1 {
                ui.painter().text(b.right_top() + Vec2::new(-3.0, 1.0), Align2::RIGHT_TOP, format!("+{}", ks.len() - 1), egui::FontId::proportional(8.0), Color32::from_rgb(110, 116, 124));
            }
            if mine {
                ui.painter().circle_filled(b.left_top() + Vec2::new(4.0, 4.0), 2.4, Color32::from_rgb(20, 160, 100));
            }
            if self.correcting {
                // the input this box stands for, so corrections can be checked at a glance
                let tag = if unset { "?".to_string() } else { short_input(&input) };
                ui.painter().text(b.left_bottom() + Vec2::new(2.0, -1.0), Align2::LEFT_BOTTOM, tag, egui::FontId::monospace(8.0), if fixes.contains_key(&slot.input) { Color32::from_rgb(20, 140, 90) } else { Color32::from_rgb(120, 126, 134) });
            }
            // a sheet's own number cell: the number you gave the box
            if let (Some(c), false) = (slot.num, unset) {
                let cr = Rect::from_min_max(to(c[0], c[1]), to(c[0] + c[2], c[1] + c[3])).shrink(1.0);
                ui.painter().rect_filled(cr, CornerRadius::same(2), Color32::WHITE);
                let t = short_input(&input);
                let fs = (cr.height() * 0.62).clamp(6.5, 11.0);
                let mut size = fs;
                while size > 6.0 && ui.fonts(|f| f.layout_no_wrap(t.clone(), egui::FontId::proportional(size), Color32::BLACK).size().x) > cr.width() - 2.0 {
                    size -= 0.5;
                }
                ui.painter().text(cr.center(), Align2::CENTER_CENTER, t, egui::FontId::proportional(size), Color32::from_rgb(24, 28, 34));
            }
            let resp = ui.interact(b, ui.id().with(("jd", n, &slot.input)), Sense::click());
            let tip = if unset {
                if crate::stick_import::wants_axis(&input) {
                    "No axis yet: click Correct the boxes, click this box, then move its axis well over.".to_string()
                } else {
                    "No number yet: click Correct the boxes, click this box, then press its control.".to_string()
                }
            } else if ks.is_empty() {
                format!("{}: nothing bound", self.show(&full))
            } else {
                format!("{}\n{}", self.show(&full), ks.iter().map(|&k| format!("{}  ({})", self.bound[k].act().label, groups[self.bound[k].act().group])).collect::<Vec<_>>().join("\n"))
            };
            if resp.on_hover_text(tip).clicked() {
                if self.correcting && self.pending.is_some() {
                    correct_to = Some(slot.input.clone());
                } else if self.correcting {
                    // pick this box (again: let go of it); its control's press comes next
                    self.chosen_box = if self.chosen_box.as_deref() == Some(slot.input.as_str()) { None } else { Some(slot.input.clone()) };
                } else {
                    clicked = Some(full);
                }
            }
        }
        if let (Some(slot), Some(pressed)) = (correct_to, self.pending.take()) {
            self.correct_box(n, &slot, &pressed);
        }
        if let Some(i) = clicked {
            self.input = if self.input.as_deref() == Some(i.as_str()) { None } else { Some(i) };
            self.follow = false;
            self.picked = None;
        }
        true
    }

    fn stick_grid(&mut self, ui: &mut Ui, n: u8) {
        let dev = self.device_of(n).cloned();
        let prefix = format!("js{n}_");
        // what's bound on this stick, by the game's input name ("button15", "rotz", "hat1_up")
        let mut on: HashMap<String, Vec<usize>> = HashMap::new();
        for (k, b) in self.bound.iter().enumerate() {
            for i in &b.inputs {
                if let Some(rest) = i.strip_prefix(&prefix) {
                    on.entry(rest.to_string()).or_default().push(k);
                }
            }
        }
        let num = |s: &str, pre: &str| s.strip_prefix(pre).and_then(|r| r.split('_').next()).and_then(|x| x.parse::<usize>().ok());
        let (buttons, axes, hats): (usize, Vec<String>, usize) = match &dev {
            Some(d) => (d.buttons.len(), d.axis_names(), d.hats),
            None => {
                // not plugged in: up to the highest button bound (a row of 8 at least), the axes bound
                let top = on.keys().filter_map(|k| num(k, "button")).max().unwrap_or(0);
                let mut ax: Vec<String> = on.keys().filter(|k| num(k, "button").is_none() && !k.starts_with("hat")).cloned().collect();
                ax.sort();
                (top.div_ceil(8).max(1) * 8, ax, on.keys().filter_map(|k| num(k, "hat")).max().unwrap_or(0))
            }
        };
        let live = if self.live { crate::sticks::snapshot_peek().1.get(dev.as_ref().map(|d| d.path.as_str()).unwrap_or("")).cloned() } else { None };
        let grp = self.group.map(|g| kb::data().groups[g].clone());
        let what = match &dev {
            Some(_) => format!("{buttons} buttons, {} axes{}, as the device reports itself", axes.len(), if hats > 0 { format!(", {hats} hat{}", if hats == 1 { "" } else { "s" }) } else { String::new() }),
            None if crate::sticks::SUPPORTED => "Not plugged in: the buttons up to the highest one bound".into(),
            None => "The buttons up to the highest one bound".into(),
        };
        let colours = match &grp {
            Some(g) => format!(" · blue: {g} · grey: bound elsewhere · green dot: changed by you · click one to list it"),
            None => " · bound ones are lit · green dot: changed by you · click one to list it".into(),
        };
        ui.add(Label::new(RichText::new(format!("{what}{colours}")).size(11.0).color(FAINT)).wrap());
        // tiles: buttons, then each hat's four directions
        let mut tiles: Vec<(String, String, bool)> = (1..=buttons)
            .map(|b| (format!("button{b}"), b.to_string(), live.as_ref().is_some_and(|s| s.pressed.get(b - 1).copied().unwrap_or(false))))
            .collect();
        for h in 1..=hats {
            let held = live.as_ref().and_then(|s| s.hats.get(h - 1).copied()).unwrap_or((0, 0));
            for (dir, on_) in [("up", held.1 < 0), ("down", held.1 > 0), ("left", held.0 < 0), ("right", held.0 > 0)] {
                tiles.push((format!("hat{h}_{dir}"), format!("Hat {h} {dir}"), on_));
            }
        }
        let w = ui.available_width();
        let axes_w = if axes.is_empty() { 0.0 } else { 180.0 };
        let grid_w = w - axes_w - if axes.is_empty() { 0.0 } else { 14.0 };
        let gap = 6.0;
        let cols = ((grid_w + gap) / (70.0 + gap)).floor().max(1.0) as usize;
        let tw = (grid_w - gap * (cols as f32 - 1.0)) / cols as f32;
        let th = 46.0;
        let rows = tiles.len().div_ceil(cols);
        let grid_h = rows as f32 * (th + gap);
        let axes_h = axes.len() as f32 * 38.0 + 16.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, grid_h.max(axes_h)), Sense::hover());
        let mut clicked = None;
        let groups = &kb::data().groups;
        for (k, (input, cap_, held)) in tiles.iter().enumerate() {
            let r = Rect::from_min_size(rect.min + Vec2::new((k % cols) as f32 * (tw + gap), (k / cols) as f32 * (th + gap)), Vec2::new(tw, th));
            let ks = on.get(input).cloned().unwrap_or_default();
            let in_group = self.group.is_some() && ks.iter().any(|&b| self.group == Some(self.bound[b].act().group));
            let full = format!("{prefix}{input}");
            let picked = self.input.as_deref() == Some(full.as_str());
            let mine = ks.iter().any(|&b| self.bound[b].is_mine(&full));
            let (fill, line, fg) = if *held {
                (Color32::from_rgb(0x14, 0x46, 0x32), OK, OK)
            } else if picked {
                (Color32::from_rgb(0x1a, 0x3a, 0x52), BLUE_TXT, BLUE_TXT)
            } else if in_group {
                (BLUE_BG, BLUE_LINE, BLUE_TXT)
            } else if !ks.is_empty() {
                (Color32::from_rgb(0x1a, 0x24, 0x32), LINE2, TEXT)
            } else {
                (INSET, LINE, FAINT)
            };
            let p = ui.painter();
            p.rect(r, CornerRadius::same(5), fill, Stroke::new(if *held || picked { 2.0_f32 } else { 1.0 }, line), egui::StrokeKind::Inside);
            p.text(r.left_top() + Vec2::new(5.0, 4.0), Align2::LEFT_TOP, cap_, egui::FontId::proportional(11.5), fg);
            if ks.len() > 1 {
                p.text(r.right_top() + Vec2::new(-5.0, 4.0), Align2::RIGHT_TOP, format!("+{}", ks.len() - 1), egui::FontId::proportional(9.5), FAINT);
            }
            if !ks.is_empty() {
                let first = ks.iter().copied().find(|&b| self.group == Some(self.bound[b].act().group)).unwrap_or(ks[0]);
                let label = &self.bound[first].act().label;
                let fid = egui::FontId::proportional(9.0);
                let col = if *held { OK } else if in_group { BLUE_TXT } else { DIM };
                let g = ui.fonts(|f| f.layout(label.clone(), fid.clone(), col, tw - 14.0));
                // two lines at most
                let mut text = label.clone();
                if g.rows.len() > 2 {
                    while text.chars().count() > 1 && ui.fonts(|f| f.layout(format!("{text}…"), fid.clone(), col, tw - 14.0).rows.len()) > 2 {
                        text.pop();
                    }
                    text.push('…');
                }
                let g = ui.fonts(|f| f.layout(text, fid, col, tw - 14.0));
                ui.painter().galley(r.left_top() + Vec2::new(5.0, 19.0), g, col);
            }
            if mine {
                ui.painter().circle_filled(r.right_bottom() + Vec2::new(-7.0, -7.0), 2.5, OK);
            }
            let resp = ui.interact(r, ui.id().with(("stick", n, k)), Sense::click());
            let resp = if ks.is_empty() {
                resp.on_hover_text("Nothing bound")
            } else {
                resp.on_hover_text(ks.iter().map(|&b| format!("{}  ({})", self.bound[b].act().label, groups[self.bound[b].act().group])).collect::<Vec<_>>().join("\n"))
            };
            if resp.clicked() {
                clicked = Some(full);
            }
        }
        // axes: what each does, and where it is now
        if !axes.is_empty() {
            let x0 = rect.left() + grid_w + 14.0;
            let p = ui.painter();
            p.text(pos2(x0, rect.top()), Align2::LEFT_TOP, "AXES", egui::FontId::proportional(10.0), DIM);
            for (k, a) in axes.iter().enumerate() {
                let y = rect.top() + 16.0 + k as f32 * 38.0;
                let shown = match a.as_str() { "x" => "X".to_string(), "y" => "Y".into(), "z" => "Z".into(), "rotx" => "X turn".into(), "roty" => "Y turn".into(), "rotz" => "Twist".into(), s => s.replace("slider", "Slider ") };
                p.text(pos2(x0, y), Align2::LEFT_TOP, shown, egui::FontId::proportional(11.5), TEXT);
                let ks = on.get(a).cloned().unwrap_or_default();
                let label = ks.first().map(|&b| self.bound[b].act().label.clone()).unwrap_or("—".into());
                let in_group = ks.iter().any(|&b| self.group == Some(self.bound[b].act().group));
                let fid = egui::FontId::proportional(10.0);
                let mut t = label.clone();
                while t.chars().count() > 1 && ui.fonts(|f| f.layout_no_wrap(t.clone(), fid.clone(), DIM).size().x) > 115.0 {
                    t.pop();
                }
                if t.len() < label.len() {
                    t.pop();
                    t.push('…');
                }
                p.text(pos2(rect.right(), y), Align2::RIGHT_TOP, t, fid, if in_group { BLUE_TXT } else if ks.is_empty() { FAINT } else { DIM });
                let bar = Rect::from_min_max(pos2(x0, y + 18.0), pos2(rect.right(), y + 24.0));
                p.rect(bar, CornerRadius::same(3), TRACK, Stroke::new(1.0_f32, LINE), egui::StrokeKind::Inside);
                let v = live.as_ref().and(dev.as_ref()).and_then(|d| {
                    let at = d.axis_names().iter().position(|x| x == a)?;
                    live.as_ref()?.axes.get(at).copied()
                });
                if let Some(v) = v {
                    let mid = bar.center().x;
                    let at = bar.left() + bar.width() * v;
                    let moved = (v - 0.5).abs() > 0.04;
                    p.rect_filled(Rect::from_min_max(pos2(mid.min(at), bar.top() + 1.0), pos2(mid.max(at) + 1.0, bar.bottom() - 1.0)), CornerRadius::same(2), if moved { OK } else { LINE2 });
                }
            }
        }
        // bound, but the device has no such input (left from another device, or numbered otherwise)
        if dev.is_some() {
            let mut missing: Vec<&String> = on
                .keys()
                .filter(|k| !tiles.iter().any(|t| &t.0 == *k) && !axes.contains(k))
                .collect();
            missing.sort();
            if !missing.is_empty() {
                let list: Vec<String> = missing.iter().map(|k| kb::show(&format!("{prefix}{k}"), &|_| String::new()).trim_start_matches(" · ").to_string()).collect();
                ui.add(Label::new(RichText::new(format!("Bound, but not on this device: {}", list.join(", "))).size(11.0).color(WARN)).wrap())
                    .on_hover_text("Bindings for an input the device doesn't report: left from another device, or the device is numbered differently in the game");
            }
        }
        if let Some(i) = clicked {
            self.input = if self.input.as_deref() == Some(i.as_str()) { None } else { Some(i) };
            self.follow = false;
            self.picked = None;
        }
    }

    fn table_card(&mut self, ui: &mut Ui) {
        let rows: Vec<usize> = (0..self.bound.len()).filter(|&k| self.shown(k)).collect();
        let groups = &kb::data().groups;
        let title = if let Some(i) = &self.input {
            format!("On {}", self.show(i))
        } else if !self.search.trim().is_empty() {
            "Search".to_string()
        } else {
            self.group.map(|g| groups[g].clone()).unwrap_or("All groups".into())
        };
        card(ui, |ui| {
            let changed = rows.iter().filter(|&&k| !self.bound[k].mine.is_empty()).count();
            header(ui, &title, |ui| {
                ui.label(RichText::new(format!("{} action{} · {changed} changed by you", rows.len(), if rows.len() == 1 { "" } else { "s" })).size(11.5).color(FAINT));
            });
            if self.input.is_some() || (self.live && !self.follow) {
                ui.horizontal(|ui| {
                    if self.live && self.follow {
                        ui.label(RichText::new("Following the live press").size(12.0).color(OK));
                        if ui.small_button("Stop following").clicked() {
                            self.follow = false;
                        }
                    } else if self.live && ui.small_button("Follow presses").clicked() {
                        self.follow = true;
                    }
                    if self.input.is_some() && ui.small_button("Show all").clicked() {
                        self.input = None;
                    }
                });
            }
            if let Some(k) = self.key.clone() {
                ui.horizontal(|ui| {
                    let lay = match self.layer {
                        "shift" => "Shift + ",
                        "ctrl" => "Ctrl + ",
                        "alt" => "Alt + ",
                        _ => "",
                    };
                    ui.label(RichText::new(format!("On {lay}{}", cap(&k))).size(12.0).color(BLUE_TXT));
                    if ui.small_button("Show all").clicked() {
                        self.key = None;
                    }
                });
            }
            let w = ui.available_width();
            let (c_kb, c_js, c_how) = (w * 0.36, w * 0.52, w - 78.0);
            let head = |ui: &mut Ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 16.0), Sense::hover());
                let p = ui.painter();
                let f = egui::FontId::proportional(10.5);
                for (x, t) in [(0.0, "ACTION"), (c_kb, "KEY / MOUSE"), (c_js, "JOYSTICK"), (c_how, "HOW")] {
                    p.text(r.left_top() + Vec2::new(x + 6.0, 2.0), Align2::LEFT_TOP, t, f.clone(), DIM);
                }
            };
            head(ui);
            if rows.is_empty() {
                ui.label(RichText::new("Nothing matches.").size(12.5).color(DIM));
            }
            let mut pick = None;
            for (n, &k) in rows.iter().enumerate() {
                let b = &self.bound[k];
                let a = b.act();
                let keys: Vec<&String> = b.inputs.iter().filter(|i| matches!(kb::dev(i), Some(Dev::Keyboard | Dev::Mouse))).collect();
                let sticks: Vec<&String> = b.inputs.iter().filter(|i| matches!(kb::dev(i), Some(Dev::Stick(_)))).collect();
                let open = self.picked == Some(k);
                let clash = self.clashes.iter().any(|c| c.actions.contains(&k));
                let resp = Frame::new()
                    .fill(if open { BLUE_BG } else if n % 2 == 0 { INSET } else { Color32::TRANSPARENT })
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.set_width(w - 12.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let cell = |ui: &mut Ui, cw: f32, body: &mut dyn FnMut(&mut Ui)| {
                                ui.allocate_ui_with_layout(Vec2::new(cw, 0.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_width(cw - 8.0);
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    body(ui);
                                });
                            };
                            let bound_any = !keys.is_empty() || !sticks.is_empty();
                            cell(ui, c_kb, &mut |ui| {
                                ui.horizontal(|ui| {
                                    if clash {
                                        let (r, resp) = ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                                        ui.painter().circle_filled(r.center(), 3.0, WARN);
                                        resp.on_hover_text("This input does something else here too");
                                    }
                                    ui.add(Label::new(RichText::new(&a.label).size(12.5).color(if bound_any { TEXT } else { FAINT })).wrap());
                                });
                                if self.group.is_none() || !self.search.trim().is_empty() || self.input.is_some() {
                                    ui.label(RichText::new(&groups[a.group]).size(10.5).color(FAINT));
                                }
                            });
                            let list = |ui: &mut Ui, v: &[&String]| {
                                if v.is_empty() {
                                    ui.label(RichText::new("—").size(12.0).color(FAINT));
                                }
                                for i in v {
                                    let mine = b.is_mine(i);
                                    ui.add(Label::new(RichText::new(self.show(i)).size(11.5).monospace().color(if mine { OK } else { TEXT })).wrap())
                                        .on_hover_text(if mine { "Changed by you" } else { "The game's default" });
                                }
                            };
                            cell(ui, c_js - c_kb, &mut |ui| list(ui, &keys));
                            cell(ui, c_how - c_js, &mut |ui| list(ui, &sticks));
                            cell(ui, w - 12.0 - c_how, &mut |ui| {
                                // an axis (stick X, twist, slider, mouse movement) isn't pressed
                                let axis = b.inputs.iter().any(|i| {
                                    let k = i.split_once('_').map(|x| x.1).unwrap_or("");
                                    matches!(kb::dev(i), Some(Dev::Stick(_))) && (matches!(k, "x" | "y" | "z" | "rotx" | "roty" | "rotz") || k.starts_with("slider"))
                                        || k.starts_with("maxis")
                                });
                                let how = match a.how.as_str() {
                                    "hold" => "Hold",
                                    "double" => "Double tap",
                                    _ if axis => "Axis",
                                    _ => "Tap",
                                };
                                ui.label(RichText::new(how).size(11.5).color(DIM));
                            });
                        });
                        if open {
                            let t = if a.text.is_empty() || a.text == a.label { "The game gives no description for this one.".to_string() } else { a.text.clone() };
                            ui.add(Label::new(RichText::new(t).size(11.5).color(DIM)).wrap());
                            ui.label(RichText::new(format!("{} · {}", a.map, a.name)).size(10.5).monospace().color(FAINT));
                        }
                    })
                    .response
                    .interact(Sense::click());
                if resp.clicked() {
                    pick = Some(k);
                }
            }
            if let Some(k) = pick {
                self.picked = if self.picked == Some(k) { None } else { Some(k) };
            }
            ui.add_space(2.0);
            ui.label(RichText::new("Green: changed by you · click a row for the game's description · change bindings in the game's own controls menu").size(11.0).color(FAINT));
        });
    }

    fn checks_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            header(ui, "Checks", |_| {});
            let groups = &kb::data().groups;
            let n = self.clashes.len();
            if n == 0 {
                ui.label(RichText::new("No input does two things").size(13.0).strong().color(OK));
            } else {
                Frame::new().fill(Color32::from_rgb(0x30, 0x24, 0x0e)).stroke(Stroke::new(1.0_f32, WARN_LINE)).corner_radius(CornerRadius::same(5)).inner_margin(Margin::symmetric(9, 4)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("{n} input{} do{} two things", if n == 1 { "" } else { "s" }, if n == 1 { "es" } else { "" })).size(13.0).strong().color(WARN));
                });
            }
            let mut go = None;
            for c in &self.clashes {
                let r = ui
                    .vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(Label::new(RichText::new(self.show(&c.input)).size(12.0).monospace().color(TEXT)).wrap());
                        ui.label(RichText::new(&groups[c.group]).size(10.5).color(FAINT));
                        let mut labels: Vec<&str> = c.actions.iter().map(|&k| self.bound[k].act().label.as_str()).collect();
                        labels.dedup();
                        for l in labels {
                            ui.add(Label::new(RichText::new(format!("· {l}")).size(11.5).color(DIM)).wrap());
                        }
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_text("Show them in the table");
                if r.clicked() {
                    go = Some(c.group);
                }
                ui.add_space(3.0);
            }
            if let Some(g) = go {
                self.group = Some(g);
                self.search.clear();
                self.clash_only = true;
                self.key = None;
            }
            ui.add(Label::new(RichText::new("Only clashes that involve your own changes; the game's own tap / hold pairs aren't counted.").size(11.0).color(FAINT)).wrap());
            // bindings on a joystick slot with no device: they do nothing
            let orphans = kb::orphans(&self.bound, &self.sticks);
            if !orphans.is_empty() {
                ui.separator();
                let n: usize = orphans.iter().map(|o| o.1.len()).sum();
                ui.label(RichText::new(format!("{n} binding{} on a joystick with no device", if n == 1 { "" } else { "s" })).size(13.0).strong().color(WARN));
                let mut go = None;
                for (num, ks) in &orphans {
                    for &k in ks {
                        let b = &self.bound[k];
                        let input = b.inputs.iter().find(|i| kb::dev(i) == Some(Dev::Stick(*num))).cloned().unwrap_or_default();
                        let r = ui
                            .add(Label::new(RichText::new(format!("· {} — {}", self.show(&input), b.act().label)).size(11.5).color(DIM)).wrap().sense(Sense::click()))
                            .on_hover_text("Show it in the table");
                        if r.clicked() {
                            go = Some((*num, input));
                        }
                    }
                }
                if let Some((num, input)) = go {
                    self.tab = Some(num);
                    self.input = Some(input);
                    self.follow = false;
                    self.key = None;
                }
                ui.add(Label::new(RichText::new("actionmaps.xml lists no device in that slot, so these do nothing in the game: left from a time the game numbered your devices otherwise. Bind them again in the game's controls menu.").size(11.0).color(FAINT)).wrap());
            }
            ui.separator();
            let k = self.keyless.len();
            ui.label(RichText::new(format!("{k} action{} Star-Panel uses ha{} no key", if k == 1 { "" } else { "s" }, if k == 1 { "s" } else { "ve" })).size(13.0).strong().color(TEXT));
            let shown = if self.all_keyless { k } else { k.min(5) };
            let mut find = None;
            for &i in &self.keyless[..shown] {
                let a = self.bound[i].act();
                if ui.add(Label::new(RichText::new(format!("· {}", a.label)).size(11.5).color(DIM)).sense(Sense::click())).on_hover_text(groups[a.group].as_str()).clicked() {
                    find = Some(a.label.clone());
                }
            }
            if k > 5 && ui.small_button(if self.all_keyless { "Show fewer".to_string() } else { format!("Show all {k}") }).clicked() {
                self.all_keyless = !self.all_keyless;
            }
            if let Some(l) = find {
                self.search = l;
                self.key = None;
            }
            ui.add(Label::new(RichText::new("Fine while Star-Panel uses the game's own actions (Options). With those off, these deck keys and voice commands do nothing until they have a key.").size(11.0).color(FAINT)).wrap());
        });
    }

/// When a copy was made, for the Backups card: "Today 02:17", "Mon 22 Dec 23:49".
fn when(at: u64) -> String {
    let (y, m, d, hh, mm) = crate::session::local_parts(at);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|x| x.as_secs()).unwrap_or(at);
    let (ny, nm, nd, _, _) = crate::session::local_parts(now);
    let (py, pm, pd, _, _) = crate::session::local_parts(now.saturating_sub(86_400));
    let day = if (y, m, d) == (ny, nm, nd) {
        "Today".to_string()
    } else if (y, m, d) == (py, pm, pd) {
        "Yesterday".to_string()
    } else {
        const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{} {d} {}{}", crate::session::weekday(at), MON[(m as usize).saturating_sub(1) % 12], if y != ny { format!(" {y}") } else { String::new() })
    };
    format!("{day} {hh:02}:{mm:02}")
}

    /// A patch (or anything) wiped most of your rebinds: say so, with the copy from before.
    fn reset_banner(&mut self, ui: &mut Ui) {
        self.bk_resets.extend(crate::kb_backup::take_resets());
        let Some((ch, now, before)) = self.bk_resets.first().cloned() else { return };
        card(ui, |ui| {
            ui.label(RichText::new(format!("Your {ch} bindings look reset")).size(13.5).strong().color(WARN));
            ui.add(Label::new(RichText::new(format!("{} of your rebinds before, {} now (since {}). The copy from {} has them all.", before.meta.rebinds, now.meta.rebinds, Self::when(now.at), Self::when(before.at))).size(12.0).color(DIM)).wrap());
            ui.horizontal(|ui| {
                if ui.button(format!("Restore {}", Self::when(before.at))).clicked() {
                    self.bk_channel = ch.clone();
                    self.bk_confirm = Some(before.file.clone());
                    self.bk_read = None;
                }
                if ui.small_button("Not now").clicked() {
                    self.bk_resets.remove(0);
                }
            });
        });
    }

    /// Copies of actionmaps.xml, made whenever the game changes it: compare, pin, restore.
    fn backups_card(&mut self, ui: &mut Ui) {
        use crate::kb_backup as bk;
        let channels: Vec<crate::game_install::Channel> = crate::game_install::channels().into_iter().filter(|c| bk::profile_of(&c.dir).is_file() || !bk::list(&c.name).is_empty()).collect();
        if !channels.iter().any(|c| c.name == self.bk_channel) {
            if let Some(c) = channels.first() {
                self.bk_channel = c.name.clone();
            }
        }
        if self.bk_read.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            self.bk_list = bk::list(&self.bk_channel);
            self.bk_read = Some(Instant::now());
        }
        let channel = channels.iter().find(|c| c.name == self.bk_channel).cloned();
        card(ui, |ui| {
            header(ui, "Backups", |ui| {
                for c in &channels {
                    if ui.selectable_label(self.bk_channel == c.name, RichText::new(&c.name).size(11.5)).clicked() {
                        self.bk_channel = c.name.clone();
                        self.bk_read = None;
                        self.bk_compare = None;
                        self.bk_confirm = None;
                    }
                }
            });
            let Some(channel) = channel else {
                ui.label(RichText::new("No game install found.").size(12.0).color(DIM));
                return;
            };
            let profile = bk::profile_of(&channel.dir);
            let build = channel.version.clone().unwrap_or_default();
            ui.add(Label::new(RichText::new("A copy of your bindings each time the game changes them (checked every minute).").size(11.0).color(FAINT)).wrap());
            let list = self.bk_list.clone();
            if list.is_empty() {
                ui.label(RichText::new("No copies yet.").size(12.0).color(DIM));
            }
            for b in list.iter().take(8) {
                ui.horizontal(|ui| {
                    let star = if b.meta.pinned { "★" } else { "☆" };
                    if ui.small_button(star).on_hover_text(if b.meta.pinned { "Pinned: kept for good. Click to unpin." } else { "Pin: keep this copy for good" }).clicked() {
                        bk::set_meta(&self.bk_channel, &b.file, |m| m.pinned = !m.pinned);
                        self.bk_read = None;
                    }
                    let mut what = format!("{} · {} rebinds", Self::when(b.at), b.meta.rebinds);
                    if b.meta.before_restore {
                        what += " · before a restore";
                    }
                    ui.label(RichText::new(what).size(12.0)).on_hover_text(format!("Game build {}", if b.meta.build.is_empty() { "unknown" } else { &b.meta.build }));
                });
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    if ui.small_button("Compare").on_hover_text("What differs from your bindings now").clicked() {
                        let then = std::fs::read_to_string(bk::folder().join(&self.bk_channel).join(&b.file)).unwrap_or_default();
                        let now = std::fs::read_to_string(&profile).unwrap_or_default();
                        let c = bk::compare(&then, &now);
                        self.bk_compare = if self.bk_compare.as_ref().is_some_and(|(f, _)| *f == b.file) { None } else { Some((b.file.clone(), c)) };
                    }
                    if ui.small_button("Restore…").clicked() {
                        self.bk_confirm = Some(b.file.clone());
                    }
                });
                if let Some((f, diff)) = &self.bk_compare {
                    if *f == b.file {
                        Frame::new().fill(INSET).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(8, 5)).show(ui, |ui| {
                            if diff.is_empty() {
                                ui.label(RichText::new("The same as your bindings now.").size(11.5).color(DIM));
                            } else {
                                ui.label(RichText::new(format!("{} action{} differ (then → now):", diff.len(), if diff.len() == 1 { "" } else { "s" })).size(11.5).color(DIM));
                                for (_, action, then, now) in diff.iter().take(12) {
                                    let label = kb::data().actions.iter().find(|a| a.name == *action).map(|a| a.label.clone()).unwrap_or_else(|| action.clone());
                                    let show = |v: &Vec<String>| if v.is_empty() { "default".to_string() } else { v.join(", ") };
                                    ui.add(Label::new(RichText::new(format!("{label}: {} → {}", show(then), show(now))).size(11.0)).wrap());
                                }
                                if diff.len() > 12 {
                                    ui.label(RichText::new(format!("… and {} more", diff.len() - 12)).size(11.0).color(FAINT));
                                }
                            }
                        });
                    }
                }
                if self.bk_confirm.as_deref() == Some(b.file.as_str()) {
                    Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, WARN)).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                        let running = crate::game_running();
                        ui.add(Label::new(RichText::new(format!("Put the {} copy back as your {} bindings? Your bindings now are saved first (pinned), so this can be undone.", Self::when(b.at), self.bk_channel)).size(11.5)).wrap());
                        if running {
                            ui.add(Label::new(RichText::new("Close the game first: it writes its bindings when it closes, over a restored file.").size(11.5).color(WARN)).wrap());
                        }
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!running, egui::Button::new("Restore")).clicked() {
                                self.bk_note = Some(match bk::restore_into(&bk::folder().join(&self.bk_channel), &profile, &b.file, &build, running) {
                                    Ok(()) => (format!("Restored the {} copy. The game uses it next time it starts.", Self::when(b.at)), OK),
                                    Err(e) => (e, BAD),
                                });
                                self.bk_confirm = None;
                                self.bk_read = None;
                                self.read_at = None; // re-read actionmaps.xml for the page
                            }
                            if ui.small_button("Cancel").clicked() {
                                self.bk_confirm = None;
                            }
                        });
                    });
                }
            }
            if list.len() > 8 {
                ui.label(RichText::new(format!("… {} older copies kept", list.len() - 8)).size(11.0).color(FAINT));
            }
            ui.horizontal(|ui| {
                if ui.small_button("Back up now").clicked() {
                    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|x| x.as_secs()).unwrap_or(0);
                    self.bk_note = Some(match bk::snapshot_into(&bk::folder().join(&self.bk_channel), &profile, &build, now) {
                        Ok(bk::Made::Same) => ("Nothing changed since the newest copy.".into(), DIM),
                        Ok(_) => ("Copied.".into(), OK),
                        Err(e) => (format!("Couldn't copy: {e}"), BAD),
                    });
                    self.bk_read = None;
                }
                if ui.small_button("Open folder").clicked() {
                    let dir = bk::folder().join(&self.bk_channel);
                    let _ = std::fs::create_dir_all(&dir);
                    crate::resources::open_url(&format!("file://{}", dir.display()));
                }
            });
            if let Some((t, c)) = &self.bk_note {
                ui.add(Label::new(RichText::new(t).size(11.5).color(*c)).wrap());
            }
        });
    }

    fn devices_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            header(ui, "Devices", |_| {});
            if self.sticks.is_empty() {
                ui.label(RichText::new("No joysticks listed in actionmaps.xml.").size(12.0).color(DIM));
            }
            let mut save = false;
            let sticks: Vec<(u8, String)> = self.sticks.iter().map(|(n, p)| (*n, p.clone())).collect();
            for (n, prod) in sticks {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("js{n}")).size(12.0).monospace().color(BLUE_TXT));
                    let mut name = self.names.get(&n).cloned().unwrap_or_else(|| kb::short_name(&prod));
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(110.0)).on_hover_text("The short name shown in the table").changed() {
                        self.names.insert(n, name);
                        save = true;
                    }
                });
                ui.add(Label::new(RichText::new(&prod).size(11.5).color(DIM)).wrap());
            }
            if save {
                self.save_names();
            }
            ui.add(Label::new(RichText::new("As the game numbers them. The short names are yours to change.").size(11.0).color(FAINT)).wrap());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> KeybindsUi {
        let mut p = KeybindsUi::page_ui();
        let profile = kb::parse(r#"<ActionProfiles><options type="joystick" instance="1" Product="R-VPC WarBRD Base  {1}"/>
            <actionmap name="spaceship_power"><action name="v_power_toggle"><rebind input="js1_button3"/></action></actionmap></ActionProfiles>"#);
        p.sticks = profile.sticks.clone();
        p.bound = kb::merge(&profile);
        p.clashes = kb::clashes(&p.bound);
        p.checked = Some(Instant::now());
        p
    }

    fn shown(p: &KeybindsUi) -> Vec<&'static kb::Action> {
        (0..p.bound.len()).filter(|&k| p.shown(k)).map(|k| p.bound[k].act()).collect()
    }

    #[test]
    fn a_group_shows_its_own_actions_and_a_search_spans_all() {
        let mut p = page();
        let power = kb::data().groups.iter().position(|g| g == "Flight - Power").unwrap();
        p.group = Some(power);
        assert!(shown(&p).iter().all(|a| a.group == power));
        p.search = "mobiglas".into();
        let hits = shown(&p);
        assert!(!hits.is_empty() && hits.iter().any(|a| a.group != power), "a search looks in every group");
    }

    #[test]
    fn a_key_on_the_keyboard_lists_what_is_on_it_in_that_layer() {
        let mut p = page();
        p.group = None;
        p.key = Some("f6".into());
        let base = shown(&p);
        assert!(!base.is_empty());
        assert!(base.iter().all(|a| a.inputs.iter().any(|i| i == "kb1_f6")), "base layer: plain F6 only");
        p.layer = "alt";
        let alt = shown(&p);
        assert!(!alt.is_empty() && alt.iter().all(|a| a.inputs.iter().any(|i| i == "kb1_lalt+f6")));
    }

    #[test]
    fn device_and_changed_filters() {
        let mut p = page();
        p.group = None;
        p.device = Some(Dev::Stick(1));
        p.mine_only = true;
        let v = shown(&p);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "v_power_toggle");
        assert_eq!(p.stick_name(1), "R-VPC WarBRD");
        p.names.insert(1, "R stick".into());
        assert_eq!(p.show("js1_button3"), "R stick · button 3");
    }
}
