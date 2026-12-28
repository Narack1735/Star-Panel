//! What can be harvested where, exactly as the harvestable map designates it.
//!
//! data/map-data.json is the one source for this table and the map page (which gets it from here when
//! it's opened): every map place (planets, moons, belts, Lagrange points, mining bases, RMB/RAB sites,
//! stations), the resource list each place uses, the values as the map shows them, and the
//! map's notes. Lists the map hides are left out.
//!
//! Location: the game's location (5.0) is matched to a map place by name, walking up from the
//! most specific; a place without its own list (a city, a station) uses its parent's. LIVE 4.10
//! doesn't send a location, so the place picked in the window is used instead.
//!
//! A `map-data.json` next to the program replaces the built-in table without a rebuild.

use std::sync::OnceLock;

use serde_json::Value;

/// The map's data in use: a copy beside the program, the installed data update's, or the built-in.
fn map_data() -> &'static str {
    static T: OnceLock<String> = OnceLock::new();
    T.get_or_init(|| {
        let local = crate::datapack::beside_program("map-data.json").filter(|t| table_ok(t));
        local.unwrap_or_else(|| crate::datapack::text("map-data.json", crate::built_in!("map-data.json")).to_string())
    })
}

/// data/map-data.json, as far as this table needs it. The order in the file counts.
#[derive(serde::Deserialize)]
struct MapData {
    systems: Ordered<MapSystem>,
    resources: MapResources,
    groups: Ordered<String>,
    hidden: Vec<String>,
    #[allow(dead_code)] // the page's; here so that a data update without it is turned down
    services: Ordered<Value>,
}
#[derive(serde::Deserialize)]
struct MapSystem {
    bodies: Vec<MapBody>,
}
#[derive(serde::Deserialize)]
struct MapBody {
    id: String,
    name: Option<String>,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    parent: String,
}
#[derive(serde::Deserialize)]
struct MapResources {
    /// list -> group -> item -> share in %, or words
    data: Ordered<Ordered<Ordered<Value>>>,
    /// place (id or name) -> the list it uses
    bodies: Ordered<MapList>,
    notes: Ordered<Ordered<String>>,
    hosts: Ordered<Vec<MapHost>>,
    #[allow(dead_code)]
    rocks: Ordered<Value>,
}
#[derive(serde::Deserialize)]
struct MapList {
    key: String,
    #[serde(default)]
    note: String,
}
#[derive(serde::Deserialize)]
struct MapHost {
    host: String,
    parts: Vec<(String, String)>,
}

/// A JSON object with its entries in the file's order.
struct Ordered<T>(Vec<(String, T)>);

impl<T> Ordered<T> {
    fn get(&self, k: &str) -> Option<&T> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
}

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Ordered<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: serde::Deserialize<'de>> serde::de::Visitor<'de> for V<T> {
            type Value = Ordered<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Ordered<T>, A::Error> {
                let mut all = Vec::new();
                while let Some(e) = m.next_entry()? {
                    all.push(e);
                }
                Ok(Ordered(all))
            }
        }
        d.deserialize_map(V(std::marker::PhantomData))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub system: String,
    pub id: String,
    pub name: String,
    pub kind: String, // planet, moon, belt, lagrange, mining, rmb, rab, station, city ...
    pub parent: String,
    pub list: String, // the map's resource list ("" = none of its own)
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub list: String,
    pub category: String, // ship, vehicle, hand, plants, salvage
    pub section: String,  // the map's section title, e.g. "Ship mining · Granite 01"
    pub item: String,
    pub value: String,    // as the map shows it: "34.8%", "In sand caves", "" ...
}

pub struct Table {
    pub places: Vec<Place>,
    pub entries: Vec<Entry>,
    notes: Vec<(String, String, String)>, // list, category, text
}

pub fn get() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| Table::from_map(map_data()).expect("map-data.json"))
}

/// Does this text load as the resource table? (datapack.rs)
pub fn table_ok(t: &str) -> bool {
    Table::from_map(t).is_ok_and(|t| t.places.len() > 50 && t.entries.len() > 50)
}

/// The window's category for one of the map's groups.
fn group_category(group: &str) -> Option<&'static str> {
    Some(match group {
        "SpaceShip_Mineables" | "PlanetSurface_Mineables" => "ship",
        "GroundVehicle_Mineables" => "vehicle",
        "FPS_Mineables" => "hand",
        "Harvestables" => "plants",
        g if g.starts_with("Salvage") => "salvage",
        _ => return None,
    })
}

/// Map place kinds in the order the picker lists them.
/// Picker entries that stand for many places with the same list:
/// (id, system, kinds, name prefix, label).
const CONDENSED: &[(&str, &str, &[&str], &str, &str)] = &[
    ("group:stanton-mining", "Stanton", &["mining"], "", "Mining bases"),
    ("group:pyro-rmb-rab", "Pyro", &["rmb", "rab"], "", "RMB / RAB sites"),
    ("group:nyx-qv", "Nyx", &["station"], "QV Breaker", "QV Breaker stations"),
];

const KIND_ORDER: &[(&str, &str)] = &[
    ("planet", "Planets and moons"),
    ("moon", "Planets and moons"),
    ("belt", "Belts"),
    ("lagrange", "Lagrange points"),
    ("mining", "Mining bases"),
    ("rmb", "RMB / RAB sites"),
    ("rab", "RMB / RAB sites"),
    ("station", "Stations"),
];

impl Table {
    /// The table as the map shows it: places in its order, each list's resources by share.
    fn from_map(text: &str) -> Result<Self, serde_json::Error> {
        let m: MapData = serde_json::from_str(text)?;
        let r = &m.resources;
        let mut t = Table { places: Vec::new(), entries: Vec::new(), notes: Vec::new() };
        for (system, s) in &m.systems.0 {
            let system: String = system.chars().take(1).flat_map(char::to_uppercase).chain(system.chars().skip(1)).collect();
            for b in &s.bodies {
                let name = b.name.clone().unwrap_or_else(|| b.id.clone());
                let list = r.bodies.get(&b.id).or_else(|| r.bodies.get(&name));
                t.places.push(Place {
                    system: system.clone(),
                    id: b.id.clone(),
                    name,
                    kind: b.kind.clone(),
                    parent: b.parent.clone(),
                    list: list.map(|l| l.key.clone()).unwrap_or_default(),
                    note: list.map(|l| l.note.clone()).unwrap_or_default(),
                });
            }
        }
        let shown = |v: &Value| v.as_f64().map(|n| format!("{n}%")).unwrap_or_else(|| v.as_str().unwrap_or("").to_string());
        // what to sort by: the share, or the number some words start with ("100 per km2 ...")
        let leading = |s: &str| s[..s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len())].parse().unwrap_or(0.0);
        let size = |v: &Value| v.as_f64().unwrap_or_else(|| leading(v.as_str().unwrap_or("")));
        for (list, groups) in &r.data.0 {
            for (group, items) in &groups.0 {
                let Some(category) = group_category(group).filter(|_| !m.hidden.contains(group)) else { continue };
                let section = m.groups.get(group).unwrap_or(group);
                let mut add = |section: String, item: &str, value: String| t.entries.push(Entry { list: list.clone(), category: category.into(), section, item: item.into(), value });
                let mut items: Vec<_> = items.0.iter().collect();
                let hosts = r.hosts.get(list).filter(|_| group == "PlanetSurface_Mineables");
                if let Some(hosts) = hosts {
                    // planet-wide shares first (estimates, with a sign for it as on the map), then per ground type
                    items.sort_by(|a, b| b.1.as_f64().unwrap_or(0.0).total_cmp(&a.1.as_f64().unwrap_or(0.0)));
                    for (item, v) in items {
                        add(section.clone(), item, if v.is_number() { format!("≈{}", shown(v)) } else { shown(v) });
                    }
                    for h in hosts {
                        let mut parts: Vec<_> = h.parts.iter().collect();
                        parts.sort_by(|a, b| leading(&b.1).total_cmp(&leading(&a.1)));
                        for (item, v) in parts {
                            add(format!("{section} · {}", h.host), item, format!("{v}%"));
                        }
                    }
                } else {
                    items.sort_by(|a, b| size(&b.1).total_cmp(&size(&a.1)));
                    for (item, v) in items {
                        add(section.clone(), item, shown(v));
                    }
                }
                if let Some(n) = r.notes.get(list).and_then(|n| n.get(group)).filter(|n| !n.is_empty()) {
                    t.notes.push((list.clone(), category.into(), n.clone()));
                }
            }
        }
        Ok(t)
    }

    pub fn place(&self, id: &str) -> Option<&Place> {
        self.places.iter().find(|p| p.id == id)
    }

    /// The place whose resource list applies: itself, or the nearest parent with a list.
    pub fn with_list<'a>(&'a self, p: &'a Place) -> Option<&'a Place> {
        let mut cur = Some(p);
        for _ in 0..4 {
            let c = cur?;
            if !c.list.is_empty() {
                return Some(c);
            }
            cur = self.place(&c.parent);
        }
        None
    }

    /// A map place by the name the game shows (any case).
    pub fn by_name(&self, name: &str) -> Option<&Place> {
        let n = name.trim();
        self.places.iter().find(|p| p.name.eq_ignore_ascii_case(n)).or_else(|| {
            // stations and Lagrange points carry a longer name on the map ("HUR-L1 Green Glade Station")
            self.places.iter().find(|p| p.name.to_lowercase().starts_with(&format!("{} ", n.to_lowercase())))
        })
    }

    /// Members of a condensed picker entry (all share one resource list).
    pub fn members(&self, group: &str) -> Vec<&Place> {
        let Some((_, system, kinds, prefix, _)) = CONDENSED.iter().find(|g| g.0 == group) else { return Vec::new() };
        self.places
            .iter()
            .filter(|p| p.system == *system && kinds.contains(&p.kind.as_str()) && p.name.starts_with(prefix) && !p.list.is_empty())
            .collect()
    }

    /// A place id or a condensed group id ("group:…") -> the place whose list to use.
    pub fn resolve<'a>(&'a self, id: &str) -> Option<&'a Place> {
        if id.starts_with("group:") {
            self.members(id).into_iter().next()
        } else {
            self.place(id)
        }
    }

    /// The picker: (system, section title, id, label). Places that all use one list are shown
    /// as a single entry (Stanton mining bases, Pyro RMB/RAB sites, Nyx QV Breaker stations).
    pub fn picker(&self) -> Vec<(String, &'static str, String, String)> {
        let mut out = Vec::new();
        for (system, title, p) in self.picker_places() {
            let group = CONDENSED.iter().find(|(gid, s, kinds, prefix, _)| {
                *s == system && kinds.contains(&p.kind.as_str()) && p.name.starts_with(prefix) && {
                    let m = self.members(gid);
                    m.len() > 1 && m.iter().all(|x| x.list == m[0].list)
                }
            });
            match group {
                Some((gid, _, _, _, label)) => {
                    if !out.iter().any(|(_, _, id, _): &(String, &str, String, String)| id == gid) {
                        out.push((system, title, gid.to_string(), format!("{label} (all {})", self.members(gid).len())));
                    }
                }
                None => out.push((system, title, p.id.clone(), p.name.clone())),
            }
        }
        out
    }

    fn picker_places(&self) -> Vec<(String, &'static str, &Place)> {
        let mut systems: Vec<String> = Vec::new();
        for p in &self.places {
            if !systems.contains(&p.system) {
                systems.push(p.system.clone());
            }
        }
        let mut out: Vec<(String, &'static str, &Place)> = Vec::new();
        for system in systems {
            for (kind, title) in KIND_ORDER {
                for p in self.places.iter().filter(|p| p.system == system && p.kind == *kind && !p.list.is_empty()) {
                    out.push((system.clone(), title, p));
                }
            }
        }
        out
    }

    /// Entries at a place for a category, in the map's order.
    pub fn at(&self, place_id: &str, category: &str) -> Vec<&Entry> {
        let Some(p) = self.resolve(place_id).and_then(|p| self.with_list(p)) else { return Vec::new() };
        self.entries.iter().filter(|e| e.list == p.list && e.category == category).collect()
    }

    /// What the card lists for a category: hand mining adds plants, "both" is ship mining
    /// followed by salvage.
    pub fn rows_for(&self, place_id: &str, category: &str) -> Vec<&Entry> {
        match category {
            "hand" => [self.at(place_id, "hand"), self.at(place_id, "plants")].concat(),
            "both" => [self.at(place_id, "ship"), self.at(place_id, "salvage")].concat(),
            c => self.at(place_id, c),
        }
    }

    pub fn notes_for(&self, place_id: &str, category: &str) -> Vec<&str> {
        match category {
            "hand" => [self.notes(place_id, "hand"), self.notes(place_id, "plants")].concat(),
            "both" => [self.notes(place_id, "ship"), self.notes(place_id, "salvage")].concat(),
            c => self.notes(place_id, c),
        }
    }

    /// The map's notes for a place and category.
    pub fn notes(&self, place_id: &str, category: &str) -> Vec<&str> {
        let Some(p) = self.resolve(place_id).and_then(|p| self.with_list(p)) else { return Vec::new() };
        self.notes.iter().filter(|(l, c, _)| *l == p.list && c == category).map(|(_, _, t)| t.as_str()).collect()
    }
}

/// Which kind of harvesting you're set up for: a mining ship, a salvage ship, a mining ground
/// vehicle, or on foot. None in other ships (the card stays hidden).
pub fn category(live: &Value) -> Option<(&'static str, &'static str)> {
    let sec = |k: &str| {
        let x = live.pointer(&format!("/sections/{k}"))?;
        (!x["stale"].as_bool().unwrap_or(true)).then(|| &x["data"])
    };
    // a mining or salvage turret is for that, whether or not the game sends its ship
    let seat = sec("actor").and_then(|a| a.pointer("/state/seat_name_raw")).and_then(Value::as_str).unwrap_or("");
    match crate::names::tool_turret(seat) {
        Some((crate::names::Tool::Mining, _)) => return Some(("ship", "Ship mining")),
        Some((crate::names::Tool::Salvage, _)) => return Some(("salvage", "Salvage")),
        None => {}
    }
    if let Some(v) = sec("vehicle").map(|v| &v["state"]) {
        let class = v.pointer("/class_name").and_then(Value::as_str).unwrap_or("");
        let names = crate::names::get();
        let role = names.ship_role(class).map(|(_, r)| r.to_lowercase()).unwrap_or_default();
        let ground = v.pointer("/type").and_then(Value::as_i64) == Some(2);
        // by role, or by the ship's parts (multi-role ships like the Gatac Hyun are "Generalist"
        // but carry a mining arm and salvage arms)
        let mining = role.contains("mining") || names.has_part(class, "mining");
        let salvage = role.contains("salvage") || names.has_part(class, "salvage");
        // a ship that can do both: on 5.0 the operator mode says which one you're doing
        let op = sec("actor").and_then(|a| a.pointer("/state/operator_mode")).and_then(Value::as_i64);
        return match (mining, salvage, op) {
            (true, true, Some(7)) | (true, false, _) => Some(if ground { ("vehicle", "Ground vehicle mining") } else { ("ship", "Ship mining") }),
            (true, true, Some(11)) | (false, true, _) => Some(("salvage", "Salvage")),
            (true, true, _) => Some(("both", "Mining and salvage")),
            _ => None,
        };
    }
    let foot = sec("actor").and_then(|a| a.pointer("/state/locomotion")).and_then(Value::as_i64);
    // ground vehicles known only from the seat: the ATLS GEO mines by-hand deposits, the ROCs the
    // ground-vehicle ones
    if let Some(r) = sec("actor").and_then(|a| a.pointer("/state/seat_name_raw")).and_then(Value::as_str).and_then(crate::names::ride) {
        if r.class == "argo_atls_geo" {
            return Some(("hand", "Hand mining"));
        }
        let role = crate::names::get().ship_role(r.class).map(|(_, r)| r.to_lowercase()).unwrap_or_default();
        return role.contains("mining").then_some(("vehicle", "Ground vehicle mining"));
    }
    matches!(foot, Some(1 | 2)).then_some(("hand", "Hand mining"))
}

/// The game's location as a map place id, most specific first (5.0 only).
pub fn place_from_game(live: &Value) -> Option<String> {
    let x = live.pointer("/sections/actor")?;
    if x["stale"].as_bool().unwrap_or(true) {
        return None;
    }
    let names: Vec<&str> = x["data"]
        .pointer("/state/location/hierarchy")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|p| p.pointer("/display_name").and_then(Value::as_str))
        .collect();
    let t = get();
    names.iter().rev().filter_map(|n| t.by_name(n)).find_map(|p| t.with_list(p)).map(|p| p.id.clone())
}

fn picked_file() -> std::path::PathBuf {
    crate::dirs::config().join("resource-location.txt")
}

/// The place picked by hand (used when the game doesn't say where you are).
pub fn picked() -> Option<String> {
    std::fs::read_to_string(picked_file()).ok().map(|s| s.trim().to_string()).filter(|s| get().resolve(s).is_some())
}

pub fn set_picked(place_id: &str) {
    let _ = crate::dirs::save(&picked_file(), place_id);
}

/// Where you are for resource purposes: (map place id, from the game?).
pub fn current_place(live: &Value) -> Option<(String, bool)> {
    place_from_game(live).or_else(near).map(|p| (p, true)).or_else(|| picked().map(|p| (p, false)))
}

/// Out among the rocks of a Lagrange point the game says only "Stanton" (seen at MIC-L2,
/// 2026-12-24). This follows where that is: the last place the game named, or the one last jumped to.
#[derive(Default)]
pub struct Near {
    place: Option<String>,
    /// in a jump: where to (as the game last said) and how far it still was
    jump: Option<(String, f64)>,
}

impl Near {
    fn follow(&mut self, live: &Value) {
        let fresh = |s: &str| live.pointer(&format!("/sections/{s}")).filter(|x| !x["stale"].as_bool().unwrap_or(true)).map(|x| &x["data"]);
        let Some(system) = fresh("actor").and_then(|a| a.pointer("/state/location/hierarchy/0/display_name")).and_then(Value::as_str) else { return };
        let t = get();
        if let Some(q) = fresh("vehicle").and_then(|v| v.pointer("/state/quantum_travel")) {
            if q["state"].as_i64() == Some(4) {
                let was = self.jump.take().unwrap_or((String::new(), 0.0));
                let to = q.pointer("/destination/display_name").and_then(Value::as_str).filter(|n| !n.is_empty()).map_or(was.0, String::from);
                self.jump = Some((to, q["remaining_distance_m"].as_f64().unwrap_or(was.1)));
                self.place = None;
                return;
            }
            if let Some((to, left)) = self.jump.take() {
                // (pulled out of the jump far from its end: that's nowhere in particular)
                self.place = (left < 1.0e8).then(|| t.by_name(&to)).flatten().and_then(|p| t.with_list(p)).map(|p| p.id.clone());
            }
        }
        if let Some(p) = place_from_game(live) {
            self.place = Some(p);
        }
        // another system
        let here = |p: &String| t.place(p).is_some_and(|p| system.to_lowercase().starts_with(&p.system.to_lowercase()));
        self.place = self.place.take().filter(here);
    }
}

static NEAR: std::sync::Mutex<Option<(Near, u64)>> = std::sync::Mutex::new(None);

fn near_file() -> std::path::PathBuf {
    crate::dirs::cache().join("near-place.json")
}

/// Look at where the game says you are (each frame). It's kept on disk, so starting Star-Panel again
/// while you're out there doesn't lose it; after a quarter of an hour it's too old to trust.
pub fn follow(live: &Value) {
    let now = crate::now_secs();
    let Ok(mut n) = NEAR.lock() else { return };
    let (near, saved) = n.get_or_insert_with(|| {
        let v: Value = std::fs::read_to_string(near_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let place = v["place"].as_str().filter(|_| v["at"].as_u64().is_some_and(|at| at <= now && now - at < 900)).map(String::from);
        (Near { place, jump: None }, 0)
    });
    let before = near.place.clone();
    near.follow(live);
    if near.place != before || now >= *saved + 60 {
        *saved = now;
        let _ = crate::dirs::save_cache(&near_file(), serde_json::json!({ "place": near.place, "at": now }).to_string());
    }
}

/// The place you're near, where the game names none.
fn near() -> Option<String> {
    NEAR.lock().ok()?.as_ref()?.0.place.clone()
}

pub fn place_name(id: &str) -> String {
    if let Some((_, _, _, _, label)) = CONDENSED.iter().find(|g| g.0 == id) {
        return label.to_string();
    }
    get().place(id).map(|p| p.name.clone()).unwrap_or_else(|| id.to_string())
}

/// The map place to open for an id (a condensed group opens at its first member).
pub fn map_id(id: &str) -> String {
    get().resolve(id).map(|p| p.id.clone()).unwrap_or_else(|| id.to_string())
}

/// The harvestable map page. It's built into the program: as a file in the Windows package, the planet
/// pictures packed in it are what we think Defender took for malware ("Trojan:Script/Ulthar.A!ml").
/// A web view needs a file, so it's written to the cache when the map is opened.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn map_page() -> Option<std::path::PathBuf> {
    map_path()
}

#[cfg_attr(not(windows), allow(dead_code))]
/// The file's address, for a web view or browser. Windows' long path form (\\?\C:\...) isn't one.
pub fn file_url(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = match s.strip_prefix("//?/") {
        Some(rest) => rest.strip_prefix("UNC/").map(|u| format!("//{u}")).unwrap_or_else(|| rest.to_string()),
        None => s,
    };
    let mut out = String::from(if s.starts_with("//") { "file:" } else if s.starts_with('/') { "file://" } else { "file:///" });
    for c in s.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            _ => out.push(c),
        }
    }
    out
}

/// A place asked for with a Map button, for the map inside the window (map_view.rs): None when
/// nobody asked, Some(None) for the map without a place.
static MAP_REQUEST: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);
/// Set by the window when it shows the map itself.
pub static MAP_INSIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_map_request() -> Option<Option<String>> {
    MAP_REQUEST.lock().ok()?.take()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn map_data_script() -> String {
    data_script()
}

fn map_path() -> Option<std::path::PathBuf> {
    page_in(&crate::dirs::cache())
}

fn page_in(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let out = dir.join("map-page.html");
    let page = crate::built_in_bytes!("harvestable_map.html");
    if std::fs::read(&out).is_ok_and(|have| have == page) {
        return Some(out);
    }
    crate::dirs::save_cache(&out, page).ok()?;
    Some(out)
}

/// Open the map at a place (by its map id): in Star-Panel's own map window (star-panel-map, a
/// built-in web view with the refinery popup added), or the default browser if that can't start.
pub fn open_map(place_id: Option<&str>) -> bool {
    if MAP_INSIDE.load(std::sync::atomic::Ordering::Relaxed) {
        if let Ok(mut r) = MAP_REQUEST.lock() {
            *r = Some(place_id.map(String::from));
            return true;
        }
    }
    let Some(path) = map_path() else { return false };
    if open_in_viewer(&path, place_id.map(map_id).as_deref()) {
        return true;
    }
    open_map_in_browser(place_id)
}

/// The map in the default browser (a browser runs no script of ours, so the page gets the data in use).
pub fn open_map_in_browser(place_id: Option<&str>) -> bool {
    let Some(path) = map_path() else { return false };
    // a browser runs no script of ours: where the data is newer than the page's own, a copy with it
    let path = if crate::datapack::updated() { page_with_data(&path).unwrap_or(path) } else { path };
    let mut url = format!("file://{}", path.to_string_lossy().replace('\\', "/").replace(' ', "%20"));
    if cfg!(windows) && !url.starts_with("file:///") {
        url = url.replacen("file://", "file:///", 1);
    }
    if let Some(p) = place_id.map(map_id) {
        url.push_str(&format!("#body={}", p.replace(' ', "%20")));
    }
    open_url(&url)
}

/// Open an address in the default browser.
pub fn open_url(url: &str) -> bool {
    #[cfg(windows)]
    let r = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    r.is_ok()
}

/// The map viewer next to this program (star-panel-map[.exe]).
fn viewer_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.with_file_name(if cfg!(windows) { "star-panel-map.exe" } else { "star-panel-map" });
    // without its loader Windows shows an error box instead of a window, and it counts as started
    if cfg!(windows) && !exe.with_file_name("WebView2Loader.dll").exists() {
        return None;
    }
    p.exists().then_some(p)
}

/// What gives the page the data in use, before its own script runs.
fn data_script() -> String {
    format!("window.STAR_PANEL_MAP_DATA = {};", map_data().trim().replace("</", "<\\/"))
}

/// The page with the data in use written in, kept in the cache.
fn page_with_data(page: &std::path::Path) -> Option<std::path::PathBuf> {
    let html = std::fs::read_to_string(page).ok()?;
    let out = crate::dirs::cache().join("harvestable_map.html");
    crate::dirs::save_cache(&out, with_data(&html)?).ok()?;
    Some(out)
}

fn with_data(html: &str) -> Option<String> {
    let at = html.find("<head>")? + "<head>".len();
    Some(format!("{}<script>{}</script>{}", &html[..at], data_script(), &html[at..]))
}

/// The refinery popup for the map, filled from data/sc-refinery-data.json.
pub fn map_popup_script() -> String {
    let data: serde_json::Map<String, Value> = crate::refinery::all()
        .iter()
        .map(|r| (r.place.clone(), serde_json::json!({ "name": r.name, "b": r.bonuses.iter().map(|(o, v)| serde_json::json!([o, v])).collect::<Vec<_>>() })))
        .collect();
    let mut ores: Vec<String> = crate::refinery_calc::data().ores.iter().map(|o| o.name.clone()).collect();
    ores.sort();
    crate::datapack::text("map-refineries.js", crate::built_in!("map-refineries.js"))
        .replace("__DATA__", &Value::Object(data).to_string())
        .replace("__ORES__", &serde_json::to_string(&ores).unwrap_or_else(|_| "[]".into()))
}

fn open_in_viewer(map: &std::path::Path, place: Option<&str>) -> bool {
    let Some(viewer) = viewer_path() else { return false };
    let script = crate::dirs::cache().join("map-refineries.js");
    if crate::dirs::save_cache(&script, format!("{}\n{}", data_script(), map_popup_script())).is_err() {
        return false;
    }
    let mut cmd = std::process::Command::new(viewer);
    cmd.arg(map).arg(place.unwrap_or("")).arg(&script).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return false };
    // a viewer that dies at once (no web engine installed) falls back to the browser
    std::thread::sleep(std::time::Duration::from_millis(400));
    !matches!(child.try_wait(), Ok(Some(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn map_addresses() {
        assert_eq!(file_url(std::path::Path::new(r"\\?\C:\Users\A B\map-page.html")), "file:///C:/Users/A%20B/map-page.html");
        assert_eq!(file_url(std::path::Path::new("/home/you/map-page.html")), "file:///home/you/map-page.html");
        // a Map button asks the window for the map when it shows it inside, and not otherwise
        MAP_INSIDE.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(open_map(Some("hurston")));
        assert_eq!(take_map_request(), Some(Some("hurston".into())));
        assert_eq!(take_map_request(), None);
        MAP_INSIDE.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn the_map_page_is_built_in() {
        let dir = std::env::temp_dir().join(format!("sp-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = page_in(&dir).unwrap();
        let html = std::fs::read_to_string(&p).unwrap();
        assert!(html.contains("const MAP_DATA = window.STAR_PANEL_MAP_DATA || {") && html.trim_end().ends_with("</html>"));
        assert!(with_data(&html).is_some());
        // one cut short (a full disk, say) is written again
        std::fs::write(&p, "half").unwrap();
        assert_eq!(std::fs::read_to_string(page_in(&dir).unwrap()).unwrap(), html);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn map_popup_carries_the_refinery_data() {
        let s = map_popup_script();
        assert!(!s.contains("__DATA__") && !s.contains("__ORES__"));
        assert!(s.contains("\"levski\"") && s.contains("Construction Rubble"), "Levski's bonuses from the JSON");
    }

    #[test]
    fn the_map_gets_the_same_data() {
        assert!(!table_ok("") && !table_ok("{}") && !table_ok(&map_data().replace("\"services\"", "\"x\"")));
        let page = with_data("<html><head><title>x</title></head></html>").unwrap();
        let js = page.strip_prefix("<html><head><script>window.STAR_PANEL_MAP_DATA = ").unwrap().split_once(";</script><title>").unwrap().0;
        assert!(!js.contains("</"), "nothing in the data ends the script");
        let (a, b): (Value, Value) = (serde_json::from_str(js).unwrap(), serde_json::from_str(map_data()).unwrap());
        assert_eq!(a, b);
    }

    #[test]
    fn follows_the_map() {
        let t = get();
        // places as the map designates them: mining bases, RMB/RAB sites, Lagrange points
        assert!(t.places.iter().filter(|p| p.kind == "mining" && !p.list.is_empty()).count() >= 40);
        assert!(t.places.iter().any(|p| p.kind == "rab" && !p.list.is_empty()));
        assert!(t.places.iter().any(|p| p.id == "hur-l1" && p.list == "lagrange_a"));
        // nothing the map doesn't have
        assert!(!t.places.iter().any(|p| p.name.to_lowercase().contains("warm")));
        assert!(!t.entries.iter().any(|e| e.section.contains("broken ships")), "hidden on the map");
        // names and values as the map shows them
        let daymar = t.at("daymar", "vehicle");
        assert_eq!(daymar.first().map(|e| (e.item.as_str(), e.value.as_str())), Some(("Carinite", "48%")));
        assert!(t.at("daymar", "ship").iter().any(|e| e.item == "Quantainium" && e.value == "2%"));
        // a mining base uses the list the map gives it
        let mb = t.place("hur-mb1").unwrap();
        assert_eq!(mb.list, "aaronhalo");
        assert!(!t.at("hur-mb1", "ship").is_empty());
        // Nyx I: per-ground tables and the map's notes
        let nyx = t.at("nyx-i", "ship");
        assert_eq!(nyx.first().map(|e| (e.section.as_str(), e.item.as_str())), Some(("Ship mining", "Copper")), "planet-wide shares come first");
        assert!(nyx[0].value.starts_with('≈'));
        assert!(t.at("nyx-i", "ship").iter().any(|e| e.section == "Ship mining · Granite 01" && e.item == "Hephaestanite"));
        assert!(!t.notes("nyx-i", "plants").is_empty());
        // condensed picker entries
        let pick = t.picker();
        let one = |id: &str| pick.iter().filter(|(_, _, i, _)| i == id).count();
        assert_eq!(one("group:stanton-mining"), 1);
        assert_eq!(one("group:pyro-rmb-rab"), 1);
        assert_eq!(one("group:nyx-qv"), 1);
        assert!(!pick.iter().any(|(_, _, i, _)| i == "hur-mb1" || i == "rab-14" || i == "brk-127"));
        assert!(pick.iter().any(|(_, _, i, _)| i == "pss-alpha"), "other Nyx stations stay");
        assert_eq!(t.at("group:stanton-mining", "ship"), t.at("hur-mb1", "ship"));
        assert_eq!(place_name("group:pyro-rmb-rab"), "RMB / RAB sites");
        // a city with no list of its own uses its planet's
        let lorville = t.by_name("Lorville").unwrap();
        assert_eq!(t.with_list(lorville).map(|p| p.id.as_str()), Some("hurston"));
    }

    #[test]
    fn game_location_and_ship_type() {
        let live = json!({ "sections": { "actor": { "stale": false, "data": { "state": { "location": { "hierarchy": [
            { "display_name": "Stanton" }, { "display_name": "Hurston" }, { "display_name": "Lorville" } ] } } } } } });
        assert_eq!(place_from_game(&live).as_deref(), Some("hurston"));
        // out in MIC-L2's rocks, as the game had it on 2026-12-24
        let at = |names: &[&str], qt: Value| {
            let h: Vec<Value> = names.iter().map(|n| json!({ "display_name": n })).collect();
            json!({ "sections": { "actor": { "stale": false, "data": { "state": { "location": { "hierarchy": h } } } }, "vehicle": { "stale": false, "data": { "state": { "quantum_travel": qt } } } } })
        };
        let open = ["Stanton System", "Stanton"];
        let jump = |to: &str, left: f64| json!({ "state": 4, "destination": { "display_name": to }, "remaining_distance_m": left });
        let idle = || json!({ "state": 2 });
        let mut n = Near::default();
        let mut go = |names: &[&str], qt: Value| {
            n.follow(&at(names, qt));
            n.place.clone().unwrap_or_default()
        };
        assert_eq!(go(&open, idle()), "");
        assert_eq!(go(&["Stanton System", "Stanton", "MIC-L1 Shallow Frontier Station"], idle()), "mic-l1");
        assert_eq!(go(&open, idle()), "mic-l1", "flown out of the station");
        assert_eq!(go(&open, jump("MIC-L2 Long Forest Station", 9.0e9)), "", "in the jump");
        assert_eq!(go(&open, jump("", 4000.0)), "");
        assert_eq!(go(&open, idle()), "mic-l2", "arrived");
        assert_eq!(go(&open, idle()), "mic-l2");
        go(&open, jump("MIC-L1 Shallow Frontier Station", 9.0e9));
        assert_eq!(go(&open, idle()), "", "pulled out half-way");
        go(&open, jump("MIC-L2 Long Forest Station", 10.0));
        assert_eq!(go(&open, idle()), "mic-l2");
        go(&open, jump("Somewhere Else", 10.0));
        assert_eq!(go(&open, idle()), "", "a place the map doesn't have");
        go(&open, jump("MIC-L2", 10.0));
        assert_eq!(go(&open, idle()), "mic-l2");
        assert_eq!(go(&["Pyro System"], idle()), "", "another system");
        let ship = |class: &str, ty: i64| json!({ "sections": { "vehicle": { "stale": false, "data": { "state": { "class_name": class, "type": ty } } } } });
        assert_eq!(category(&ship("MISC_Prospector", 1)).map(|c| c.0), Some("ship"));
        assert_eq!(category(&ship("DRAK_Vulture", 1)).map(|c| c.0), Some("salvage"));
        assert_eq!(category(&ship("GRIN_ROC", 2)).map(|c| c.0), Some("vehicle"));
        assert_eq!(category(&ship("ANVL_Arrow", 1)), None);
        // a MOLE's or MOTH's turret, by the seat alone
        let turret = |seat: &str| json!({ "sections": { "actor": { "stale": false, "data": { "state": { "seat_name_raw": seat, "locomotion": 3 } } } } });
        assert_eq!(category(&turret("ARGO_MOLE_TurretLeft_SeatAccess_1")).map(|c| c.0), Some("ship"));
        assert_eq!(category(&turret("ARGO_MOTH_TurretFront_SeatAccess_1")).map(|c| c.0), Some("salvage"));
        // in ground vehicles the game sends only the seat
        let seat = |raw: &str| json!({ "sections": { "actor": { "stale": false, "data": { "state": { "locomotion": 3, "seat_name_raw": raw } } } } });
        assert_eq!(category(&seat("ARGO_ATLS_GEO_SCItem_Seat_Driver_1")).map(|c| c.0), Some("hand"));
        assert_eq!(category(&seat("GRIN_ROC_Seat_Driver_1")).map(|c| c.0), Some("vehicle"));
        assert_eq!(category(&seat("ARGO_ATLS_PowerSuit_SCItem_Seat_Driver_1")), None);
        assert_eq!(category(&seat("GRIN_MDC_SCItem_SeatDashboard_Pilot_1")), None);
        // the Gatac Hyun is "Generalist" but has a mining arm and salvage arms
        assert_eq!(category(&ship("GAMA_Hyun", 1)).map(|c| c.0), Some("both"));
    }
}

// ---------------------------------------------------------------- resource signatures (the mining card's RS list)

/// What a scan shows for each rock (data/rs.json, tools/gen_rs.py): a ship rock's RS and the cluster
/// sizes it can come in (rocks, % chance); ROC and hand deposits all read one number each.
#[derive(serde::Deserialize, Default)]
pub struct Signatures {
    #[serde(default)]
    pub ship: std::collections::HashMap<String, ShipRock>,
    #[serde(default)]
    pub vehicle: Deposits,
    #[serde(default)]
    pub hand: Deposits,
}

#[derive(serde::Deserialize, Default, Clone)]
pub struct ShipRock {
    pub rs: u32,
    pub sizes: Vec<(u32, u32)>, // rocks in the cluster, % chance
}

#[derive(serde::Deserialize, Default)]
pub struct Deposits {
    #[serde(default)]
    pub rs: u32,
    #[serde(default)]
    pub groups: std::collections::HashMap<String, (u32, u32)>, // fewest, most in a group
}

pub fn signatures() -> &'static Signatures {
    static S: std::sync::OnceLock<Signatures> = std::sync::OnceLock::new();
    S.get_or_init(|| serde_json::from_str(crate::datapack::text("rs.json", crate::built_in!("rs.json"))).unwrap_or_default())
}

/// A deposit's group size by the map's name for it (the map calls the Beradom ROC rock "Carinite").
pub fn deposit_group(d: &Deposits, name: &str) -> Option<(u32, u32)> {
    d.groups.get(name).copied().or_else(|| if name == "Carinite" { d.groups.get("Beradom").copied() } else { None })
}

#[cfg(test)]
mod rs_tests {
    use super::*;

    #[test]
    fn signatures_and_the_cluster_sizes_rocks_come_in() {
        let s = signatures();
        let q = &s.ship["Quantainium"];
        assert_eq!((q.rs, q.sizes.clone()), (3170, vec![(1, 75), (2, 25)]));
        let si = &s.ship["Silicon"];
        assert_eq!((si.rs, si.sizes.iter().map(|x| x.0).collect::<Vec<_>>()), (4255, vec![4, 5, 6]));
        // every ship rock's chances add up to (about) 100 %
        for (name, r) in &s.ship {
            let total: u32 = r.sizes.iter().map(|x| x.1).sum();
            assert!((98..=102).contains(&total), "{name}: {total}");
        }
        assert_eq!((s.vehicle.rs, s.hand.rs), (4000, 3000));
        assert_eq!(deposit_group(&s.vehicle, "Carinite"), Some((10, 21)), "the map's name for the Beradom ROC rock");
        assert_eq!(deposit_group(&s.hand, "Hadanite"), Some((10, 25)));
    }
}
