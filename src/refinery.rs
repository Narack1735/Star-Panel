//! Refinery ore bonuses (data/sc-refinery-data.json, the one refinery data source). Each refinery is a place in the harvestables map. The window shows a
//! refinery card when the game (5.0) says you are at one, or quantum travelling to one.

use std::sync::OnceLock;

use serde_json::Value;

pub struct Refinery {
    pub id: String,    // the data file's id (mic-l1, levski-station...)
    pub place: String, // the harvestable map's place id
    pub name: String,
    /// (ore, bonus %), best first; ores not listed have no bonus
    pub bonuses: Vec<(String, i32)>,
}

/// The data file's refinery id -> the harvestable map's place id.
const PLACES: &[(&str, &str)] = &[
    ("mic-l1", "mic-l1"), ("mic-l2", "mic-l2"), ("mic-l5", "mic-l5"), ("cru-l1", "cru-l1"),
    ("hur-l1", "hur-l1"), ("hur-l2", "hur-l2"), ("arc-l1", "arc-l1"), ("arc-l2", "arc-l2"), ("arc-l4", "arc-l4"),
    ("checkmate-station", "pyr2-l4"), ("orbituary", "orbituary"), ("ruin-station", "ruin-station"),
    ("levski-station", "levski"),
    // gateways: "<system it is in> - <where it leads> Gateway"
    ("stanton-pyro-gateway", "jp-pyro"), ("stanton-nyx-gateway", "jp-nyx"), ("stanton-terra-gateway", "jp-terra"),
    ("pyro-stanton-gateway", "pyro-jp-stanton"), ("pyro-nyx-gateway", "pyro-jp-nyx"),
    ("nyx-pyro-gateway", "nyx-jp-pyro"), ("nyx-stanton-gateway", "nyx-jp-stanton"),
];

/// The refineries from data/sc-refinery-data.json (the one refinery data source).
pub fn all() -> &'static [Refinery] {
    static T: OnceLock<Vec<Refinery>> = OnceLock::new();
    T.get_or_init(|| {
        crate::refinery_calc::data()
            .refineries
            .iter()
            .filter_map(|r| {
                let place = PLACES.iter().find(|(id, _)| *id == r.id)?.1.to_string();
                let mut bonuses: Vec<(String, i32)> = r
                    .yield_bonus_pct
                    .iter()
                    .filter(|(_, v)| **v != 0.0)
                    .map(|(o, v)| (crate::refinery_calc::ore(o).map(|x| x.name.clone()).unwrap_or_else(|| o.clone()), *v as i32))
                    .collect();
                bonuses.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                Some(Refinery { id: r.id.clone(), place, name: r.name.replace("Levski Station", "Levski"), bonuses })
            })
            .collect()
    })
}

pub fn at(place: &str) -> Option<&'static Refinery> {
    all().iter().find(|r| r.place == place)
}

/// Ore names differ a little between the map and the calculator ("Aluminum" / "Aluminium",
/// "Quantainium (Raw)"): compare the first word, with that one spelling folded.
fn ore_key(s: &str) -> String {
    s.split(|c: char| c == ' ' || c == '(').next().unwrap_or("").to_lowercase().replace("aluminum", "aluminium")
}

/// The refinery with the best bonus for an ore (only a positive bonus counts).
pub fn best(ore: &str) -> Option<(&'static str, i32)> {
    let k = ore_key(ore);
    all()
        .iter()
        .filter_map(|r| r.bonuses.iter().find(|(o, _)| ore_key(o) == k).map(|(_, v)| (r.name.as_str(), *v)))
        .filter(|(_, v)| *v > 0)
        // on a tie the first listed station wins (Lagrange stations come before the gateways)
        .fold(None, |acc: Option<(&str, i32)>, x| if acc.map(|a| x.1 > a.1).unwrap_or(true) { Some(x) } else { acc })
}

/// Where the refinery card is for: (refinery, Some(eta seconds) when arriving by quantum,
/// None when you are there).
pub fn here(live: &Value) -> Option<(&'static Refinery, Option<f64>)> {
    let fresh = |s: &str| live.pointer(&format!("/sections/{s}")).filter(|x| !x["stale"].as_bool().unwrap_or(true)).map(|x| &x["data"]);
    let names: Vec<&str> = fresh("actor")
        .and_then(|a| a.pointer("/state/location/hierarchy"))
        .and_then(Value::as_array)
        .map(|h| h.iter().filter_map(|p| p.pointer("/display_name").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    let system = names.first().copied().unwrap_or("");
    // quantum travelling to a refinery (spooling, aligning or in the jump)
    if let Some(q) = fresh("vehicle").and_then(|v| v.pointer("/state/quantum_travel")) {
        let st = q["state"].as_i64().unwrap_or(0);
        if matches!(st, 3 | 4) {
            if let Some(r) = q.pointer("/destination/display_name").and_then(Value::as_str).and_then(|n| find(system, n)) {
                return Some((r, q["eta_seconds"].as_f64()));
            }
        }
    }
    // (the first name is the system itself: never a refinery, and "Stanton" must not match "Stanton Gateway")
    names.iter().skip(1).rev().find_map(|n| find(system, n)).map(|r| (r, None))
}

/// A refinery by a place name the game uses, preferring the place in your system (the gateways
/// share names across systems: "Pyro Gateway" is in Stanton and in Nyx).
fn find(system: &str, name: &str) -> Option<&'static Refinery> {
    let t = crate::resources::get();
    let n = name.trim().to_lowercase();
    let matches = |p: &&crate::resources::Place| {
        let pn = p.name.to_lowercase();
        // short Lagrange names ("MIC-L1") match the map's long ones ("MIC-L1 Shallow Frontier Station")
        pn == n || (n.chars().any(|c| c.is_ascii_digit()) && pn.starts_with(&format!("{n} "))) || (n.ends_with(" station") && pn.ends_with(&n))
    };
    let p = t
        .places
        .iter()
        .filter(|p| at(&p.id).is_some())
        .filter(matches)
        .min_by_key(|p| !p.system.eq_ignore_ascii_case(system))?;
    at(&p.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn table_and_best() {
        assert_eq!(all().len(), 20);
        let mic = at("mic-l1").expect("MIC-L1");
        assert_eq!(mic.bonuses[0], ("Agricium".to_string(), 8));
        assert!(best("Aluminum").is_some(), "map spelling finds the calculator's Aluminium");
        assert_eq!(best("Quartz (Raw)").map(|b| b.1), Some(11));
    }

    #[test]
    fn here_by_location_and_by_quantum() {
        let live = |hier: Vec<&str>, qt: Value| json!({ "sections": {
            "actor": { "stale": false, "data": { "state": { "location": { "hierarchy": hier.iter().map(|n| json!({ "display_name": n })).collect::<Vec<_>>() } } } },
            "vehicle": { "stale": false, "data": { "state": { "quantum_travel": qt } } } } });
        // docked at the Lagrange station (the game's short name)
        let (r, eta) = here(&live(vec!["Stanton", "microTech", "MIC-L1"], json!({ "state": 2 }))).unwrap();
        assert_eq!((r.place.as_str(), eta), ("mic-l1", None));
        // quantum travelling to Pyro Gateway from Nyx: the Nyx one, with the ETA
        let (r, eta) = here(&live(vec!["Nyx", "Glaciem Ring"], json!({ "state": 4, "eta_seconds": 42.0, "destination": { "display_name": "Pyro Gateway" } }))).unwrap();
        assert_eq!((r.place.as_str(), eta), ("nyx-jp-pyro", Some(42.0)));
        // somewhere without a refinery (and the system name never matches a gateway)
        assert!(here(&live(vec!["Stanton", "Crusader", "Daymar"], json!({ "state": 2 }))).is_none());
        // Checkmate: the map calls it "PYR2-L4 Checkmate Station"
        assert_eq!(here(&live(vec!["Pyro", "Pyro II", "Checkmate Station"], json!({ "state": 2 }))).map(|r| r.0.place.as_str()), Some("pyr2-l4"));
    }
}
