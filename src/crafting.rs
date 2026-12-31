//! Crafting: what material quality does to a crafted item (the Blueprints view's Craft view).
//!
//! data/crafting.json comes from tools/gen_crafting.py (the game files). How the game uses it,
//! checked in game on 2026-12-10 (docs/craft-test-sheet.md):
//! * a material's quality snaps to its band's value first (Iron 758 counts as 710);
//! * each slot scales its stats along straight lines, one per quality segment (often two:
//!   0-500 ×0.8-×1.0, 501-1000 ×1.0-×1.2); power pips move in whole steps (-1 / 0 / +1);
//! * slots that move the same stat add their effects: total = 1 + Σ(slot modifier − 1);
//! * an input takes material of one quality; refining keeps quality.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Stat {
    pub name: String,
    #[serde(default)]
    pub laser: Option<String>, // its name on mining lasers
    #[serde(default)]
    pub unit: String, // pct, rpm, m, c, mrem, mrems, "" (a plain number)
}

/// A quality spread: normal(mean, sd) cut to min..max.
pub type Dist = [f64; 4];

#[derive(Deserialize)]
pub struct Material {
    pub bands: Vec<[u32; 3]>, // start, end, value it counts as
    #[serde(default)]
    pub dist: Option<Dist>,
    #[serde(default)]
    pub places: Vec<(String, Dist)>, // where the spread differs
    #[serde(default)]
    pub sites: Vec<String>,
}

#[derive(Deserialize)]
pub struct Slot {
    pub name: String,
    pub options: Vec<(String, f64, bool)>, // material, amount (SCU, or a count when true)
    pub mods: Vec<Mod>,
    /// the lowest quality the game accepts here (0: any)
    #[serde(default)]
    pub min: u32,
}

/// One slot's effect on one stat: stat, "mul" (multiplier) or "add" (whole steps added), and
/// its quality segments (quality at start, at end, modifier at start, at end).
#[derive(Deserialize, Debug, Clone)]
pub struct Mod(pub String, pub String, pub Vec<(u32, u32, f64, f64)>);

impl Mod {
    pub fn additive(&self) -> bool {
        self.1 == "add"
    }
    /// the modifier at quality 0 and at quality 1000
    pub fn start(&self) -> f64 {
        self.2.first().map(|s| s.2).unwrap_or(if self.additive() { 0.0 } else { 1.0 })
    }
    pub fn end(&self) -> f64 {
        self.2.last().map(|s| s.3).unwrap_or(if self.additive() { 0.0 } else { 1.0 })
    }
    /// a smaller value is better (recoil, fuel burn ...)
    pub fn lower_better(&self) -> bool {
        self.start() > self.end()
    }
}

#[derive(Deserialize)]
pub struct Recipe {
    #[serde(rename = "type")]
    pub kind: String,
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub base: HashMap<String, f64>,
    /// the item's main stats from its record: (crafted stat id or "", label, value, unit)
    #[serde(default)]
    pub info: Vec<(String, String, serde_json::Value, String)>,
}

/// The item's stats that the Result panel doesn't already show as crafted values.
pub fn other_stats<'a>(r: &'a Recipe, outs: &[Outcome]) -> Vec<&'a (String, String, serde_json::Value, String)> {
    r.info.iter().filter(|(k, ..)| k.is_empty() || !outs.iter().any(|o| &o.stat == k)).collect()
}

#[derive(Deserialize)]
pub struct Data {
    pub stats: HashMap<String, Stat>,
    pub materials: HashMap<String, Material>,
    pub blueprints: HashMap<String, Recipe>,
}

pub fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str(crate::datapack::text("crafting.json", crate::built_in!("crafting.json"))).expect("data/crafting.json"))
}

/// Does this text load as crafting data? (datapack.rs)
pub fn data_ok(t: &str) -> bool {
    serde_json::from_str::<Data>(t).is_ok_and(|d| !d.blueprints.is_empty() && !d.materials.is_empty())
}

pub fn recipe(blueprint_id: &str) -> Option<&'static Recipe> {
    data().blueprints.get(blueprint_id)
}

/// The quality of this material changes nothing here (a magazine, an attachment).
pub fn any_quality(r: &Recipe, mat: &str) -> bool {
    !r.slots.iter().any(|s| !s.mods.is_empty() && s.options.first().is_some_and(|o| o.0 == mat))
}

pub fn material(name: &str) -> Option<&'static Material> {
    data().materials.get(name)
}

impl Material {
    /// The value a quality counts as (its band's value).
    pub fn snap(&self, q: u32) -> u32 {
        self.band(q).map(|b| b[2]).unwrap_or(q)
    }
    pub fn band(&self, q: u32) -> Option<[u32; 3]> {
        self.bands.iter().copied().find(|b| (b[0]..=b[1]).contains(&q.min(1000)))
    }
}

/// What quality q counts as for a material (no bands: as typed).
pub fn counts_as(mat: &str, q: u32) -> u32 {
    material(mat).map(|m| m.snap(q)).unwrap_or(q.min(1000))
}

/// One slot's modifier for one stat at an (already snapped) quality: a multiplier, or for an
/// additive stat the whole steps it adds.
pub fn modifier(m: &Mod, q: u32) -> f64 {
    let segs = &m.2;
    let Some(first) = segs.first() else { return if m.additive() { 0.0 } else { 1.0 } };
    // the segment holding q; below the first or between segments, the nearest end below
    let seg = segs.iter().find(|s| (s.0..=s.1).contains(&q)).or_else(|| segs.iter().rev().find(|s| s.1 < q)).unwrap_or(first);
    let (q0, q1, a, b) = *seg;
    let v = if q1 <= q0 || q <= q0 {
        a
    } else if q >= q1 {
        b
    } else {
        a + (b - a) * (q as f64 - q0 as f64) / (q1 as f64 - q0 as f64)
    };
    if m.additive() { v.round() } else { v }
}

/// A stat of the finished item.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub stat: String,
    pub name: String,
    pub unit: String,
    pub factor: f64,         // the stat is multiplied by this
    pub worst: f64,          // factor with the worst material in every slot that moves it
    pub best: f64,           // ... and the best
    pub lower_better: bool,  // a smaller value is better (recoil, fuel burn ...)
    pub base: Option<f64>,   // the standard item's value, where the game shows a number
    /// whole steps added (power pips) instead of a multiplier: factor, worst and best are then
    /// the steps added, 0 = standard
    pub additive: bool,
}

impl Outcome {
    /// The change as the game shows it: + is better.
    pub fn shown_pct(&self) -> f64 {
        let p = (self.factor - 1.0) * 100.0;
        if self.lower_better { -p } else { p }
    }
    pub fn value(&self) -> Option<f64> {
        self.at(self.factor)
    }
    /// the stat's value for a factor (or, additive, a number of steps)
    pub fn at(&self, f: f64) -> Option<f64> {
        self.base.map(|b| if self.additive { b + f } else { b * f })
    }
    /// factor of the standard item
    pub fn standard(&self) -> f64 {
        if self.additive { 0.0 } else { 1.0 }
    }
    /// The change as text, + = better: "+2.15 %", or "+1" for whole steps.
    pub fn change_text(&self) -> String {
        if self.additive {
            let d = if self.lower_better { -self.factor } else { self.factor };
            format!("{:+}", d as i64)
        } else {
            format!("{:+.2} %", self.shown_pct())
        }
    }
    /// at least as good as the standard item
    pub fn not_worse(&self) -> bool {
        if self.additive {
            (if self.lower_better { -self.factor } else { self.factor }) >= 0.0
        } else {
            self.shown_pct() >= 0.0
        }
    }
}

/// The finished item's stats for the qualities in each slot (one per slot, as typed).
pub fn outcomes(r: &Recipe, qualities: &[u32]) -> Vec<Outcome> {
    let d = data();
    let mut by: BTreeMap<String, Outcome> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for (i, s) in r.slots.iter().enumerate() {
        let mat = s.options.first().map(|o| o.0.as_str()).unwrap_or("");
        let q = counts_as(mat, qualities.get(i).copied().unwrap_or(500));
        // the worst and best a material can count as
        let (qw, qb) = material(mat).map(|m| (m.snap(0), m.snap(1000))).unwrap_or((0, 1000));
        for m in &s.mods {
            let st = d.stats.get(&m.0);
            let name = match st {
                Some(st) if r.kind == "WeaponMining" => st.laser.clone().unwrap_or_else(|| st.name.clone()),
                Some(st) => st.name.clone(),
                None => m.0.clone(),
            };
            let e = by.entry(m.0.clone()).or_insert_with(|| {
                order.push(m.0.clone());
                Outcome {
                    stat: m.0.clone(),
                    name,
                    unit: st.map(|s| s.unit.clone()).unwrap_or_default(),
                    factor: if m.additive() { 0.0 } else { 1.0 },
                    worst: if m.additive() { 0.0 } else { 1.0 },
                    best: if m.additive() { 0.0 } else { 1.0 },
                    lower_better: m.lower_better(),
                    base: r.base.get(&m.0).copied(),
                    additive: m.additive(),
                }
            });
            // slots add their effects (a multiplier adds its change from 1, whole steps add as they are)
            let zero = if m.additive() { 0.0 } else { 1.0 };
            e.factor += modifier(m, q) - zero;
            let (w, b) = (modifier(m, qw) - zero, modifier(m, qb) - zero);
            e.worst += if e.lower_better { w.max(b) } else { w.min(b) };
            e.best += if e.lower_better { w.min(b) } else { w.max(b) };
        }
    }
    order.into_iter().filter_map(|k| by.remove(&k)).collect()
}

/// The slots that move a stat (for the "put your best material here" hint).
pub fn slots_moving(r: &Recipe, stat: &str) -> Vec<usize> {
    r.slots.iter().enumerate().filter(|(_, s)| s.mods.iter().any(|m| m.0 == stat)).map(|(i, _)| i).collect()
}

// ---------------------------------------------------------------- chances

fn erf(x: f64) -> f64 {
    // Abramowitz & Stegun 7.1.26 (error < 1.5e-7)
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    s * y
}

fn cdf(x: f64, mean: f64, sd: f64) -> f64 {
    0.5 * (1.0 + erf((x - mean) / (sd * std::f64::consts::SQRT_2)))
}

/// The chance a rock (or plant, or gem) is at least quality q, for a spread.
pub fn chance_at_least(d: &Dist, q: u32) -> f64 {
    let [lo, hi, mean, sd] = *d;
    let q = q as f64;
    if q <= lo {
        return 1.0;
    }
    if q > hi || sd <= 0.0 {
        return 0.0;
    }
    let c = |x: f64| cdf(x, mean, sd);
    let all = c(hi) - c(lo);
    if all <= 0.0 { 0.0 } else { ((c(hi) - c(q)) / all).clamp(0.0, 1.0) }
}

/// Chances of finding material that counts as much as quality q (the start of q's band), by
/// where the spread differs: ("Pyro", 0.33), ("Elsewhere", 0.31) ... An empty list: no data.
pub fn chances(mat: &str, q: u32) -> Vec<(String, f64)> {
    let Some(m) = material(mat) else { return Vec::new() };
    let start = m.band(q).map(|b| b[0]).unwrap_or(q);
    let mut out: Vec<(String, f64)> = m.places.iter().map(|(p, d)| (p.clone(), chance_at_least(d, start))).collect();
    if let Some(d) = &m.dist {
        out.push((if m.places.is_empty() { "Anywhere".into() } else { "Elsewhere".into() }, chance_at_least(d, start)));
    }
    out
}

// ---------------------------------------------------------------- where to get it

/// How a material is gathered, from the harvestable map's categories.
pub fn method(mat: &str) -> &'static str {
    let t = crate::resources::get();
    let k = key(mat);
    let cats: Vec<&str> = t.entries.iter().filter(|e| key(&e.item) == k).map(|e| e.category.as_str()).collect();
    if cats.contains(&"ship") {
        "ship mining, then refine"
    } else if cats.contains(&"vehicle") && cats.contains(&"hand") {
        "hand or vehicle mining"
    } else if cats.contains(&"hand") {
        "hand mining"
    } else if cats.contains(&"vehicle") {
        "ground vehicle mining"
    } else if cats.contains(&"plants") {
        "harvesting"
    } else if cats.contains(&"salvage") {
        "salvage"
    } else if material(mat).map(|m| !m.sites.is_empty()).unwrap_or(false) {
        "mining"
    } else {
        "shop / loot"
    }
}

/// Names differ a little between the recipe and the map ("Aluminum" / "Aluminium",
/// "Carinite (Pure)", "Saldynium (Ore)").
fn key(s: &str) -> String {
    s.split(" (").next().unwrap_or("").trim().to_lowercase().replace("aluminium", "aluminum")
}

/// The richest places on the map: (place, share as the map shows it), best first. A place's first
/// entry counts, which on Nyx I is the planet-wide share and not the share on one ground type.
pub fn places(mat: &str, n: usize) -> Vec<(String, String)> {
    let t = crate::resources::get();
    let k = key(mat);
    let mut rows: Vec<(String, String, f64)> = Vec::new();
    for e in t.entries.iter().filter(|e| key(&e.item) == k) {
        let users: Vec<&crate::resources::Place> = t.places.iter().filter(|p| p.list == e.list).collect();
        let Some(first) = users.first() else { continue };
        let label = if users.len() > 2 {
            format!("{} +{} more ({})", first.name, users.len() - 1, first.system)
        } else {
            users.iter().map(|p| format!("{} ({})", p.name, p.system)).collect::<Vec<_>>().join(", ")
        };
        let share = e.value.split('%').next().and_then(|v| v.trim().trim_start_matches('≈').parse::<f64>().ok()).unwrap_or(0.0);
        let shown = if e.value.is_empty() { "listed".to_string() } else { e.value.split(" · ").next().unwrap_or("").to_string() };
        if !rows.iter().any(|r| r.0 == label) {
            rows.push((label, shown, share));
        }
    }
    rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(String, String)> = rows.into_iter().take(n).map(|r| (r.0, r.1)).collect();
    // a short map list is topped up with the cave and site presets that hold it (Sadaryx: Nyx I
    // and the Rockcracker sites); with no map list at all, any place the index names
    if let Some(m) = material(mat) {
        let empty = out.is_empty();
        for s in m.sites.iter().filter(|s| empty || s.ends_with(" sites")) {
            if out.len() >= n {
                break;
            }
            out.push((s.clone(), String::new()));
        }
    }
    out
}

/// The refineries with the best yield bonus for an ore: (refinery, %), best first.
pub fn refineries(mat: &str, n: usize) -> Vec<(&'static str, i32)> {
    let k = key(mat);
    let mut v: Vec<(&'static str, i32)> = crate::refinery::all()
        .iter()
        .filter_map(|r| r.bonuses.iter().find(|(o, _)| key(o) == k).map(|(_, b)| (r.name.as_str(), *b)))
        .filter(|(_, b)| *b > 0)
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(n);
    v
}

// ---------------------------------------------------------------- the qualities you typed

fn store_path() -> PathBuf {
    crate::dirs::config().join("crafting.json")
}

/// Last quality typed per material (so Iron 758 is still there next time).
pub fn load_qualities() -> HashMap<String, u32> {
    std::fs::read_to_string(store_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_qualities(q: &HashMap<String, u32>) {
    if let Ok(t) = serde_json::to_string_pretty(q) {
        let _ = crate::dirs::save(&store_path(), t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_name(name: &str) -> &'static Recipe {
        let b = crate::blueprints::catalog().iter().find(|b| b.name == name).unwrap_or_else(|| panic!("{name} in the catalog"));
        recipe(&b.id).unwrap_or_else(|| panic!("{name} has a recipe"))
    }

    #[test]
    fn nyx_one_uses_its_planet_wide_share() {
        let nyx = places("Copper", 50).into_iter().find(|p| p.0.starts_with("Nyx I (")).expect("Nyx I has copper");
        assert!(nyx.1.starts_with('≈'), "{nyx:?}");
    }

    #[test]
    fn quality_snaps_to_its_band() {
        let iron = material("Iron").unwrap();
        assert_eq!(iron.snap(758), 710);
        assert_eq!(iron.snap(700), 710);
        assert_eq!(iron.snap(799), 710);
        assert_eq!(iron.snap(907), 907);
        assert_eq!(iron.snap(1000), 1000);
        assert_eq!(counts_as("Nothing such", 640), 640);
    }

    #[test]
    fn p4ar_fire_rate_matches_the_game() {
        // in game, 2026-12-10: Barrel Iron 758 -> 850.82 rpm, Iron 907 -> 889.12 rpm
        let r = by_name("P4-AR Rifle");
        let barrel = r.slots.iter().position(|s| s.options[0].0 == "Iron").unwrap();
        for (q, rpm) in [(758, 850.82), (907, 889.12)] {
            let mut qs = vec![500; r.slots.len()];
            qs[barrel] = q;
            let fr = outcomes(r, &qs).into_iter().find(|o| o.stat == "weapon_firerate").unwrap();
            assert_eq!(fr.base, Some(810.0));
            assert!((fr.value().unwrap() - rpm).abs() < 0.005, "{q}: {:?}", fr.value());
        }
    }

    #[test]
    fn two_slots_on_one_stat_add() {
        // in game, 2026-12-10, Pulverizer LMG recoil handling: Lindinium 729 + Hephaestanite 572
        // -> +12.04 %, + Hephaestanite 758 -> +19.48 %
        let r = by_name("Pulverizer LMG");
        let frame = r.slots.iter().position(|s| s.options[0].0 == "Lindinium").unwrap();
        let stock = r.slots.iter().position(|s| s.options[0].0 == "Hephaestanite").unwrap();
        for (h, want) in [(572, 12.04), (758, 19.48)] {
            let mut qs = vec![500; r.slots.len()];
            qs[frame] = 729;
            qs[stock] = h;
            let o = outcomes(r, &qs).into_iter().find(|o| o.stat == "weapon_recoil_handling").unwrap();
            assert!(o.lower_better);
            assert!((o.shown_pct() - want).abs() < 0.005, "{h}: {}", o.shown_pct());
        }
    }

    #[test]
    fn klein_s1_laser_power() {
        let r = by_name("Klein-S1 Mining Laser");
        assert_eq!(r.kind, "WeaponMining");
        let o = outcomes(r, &[647, 618, 762]);
        let lp = o.iter().find(|o| o.stat == "weapon_damage").unwrap();
        assert_eq!(lp.name, "Laser Power");
        assert_eq!(lp.base, Some(3120.0));
        // Sadaryx 618 counts as 688 (+7.52 %), Copper 762 as 742 (+9.68 %): they add
        assert!((lp.factor - (1.0 + 0.0752 + 0.0968)).abs() < 1e-9);
        let hp = o.iter().find(|o| o.stat == "health_maxhealth").unwrap();
        assert_eq!(hp.base, Some(8000.0));
        // worst / best use the worst and best a material can count as
        // the lowest band counts as 258 (Sadaryx) / 359 (Copper), the top as 1000
        assert!((lp.worst - (1.0 + (0.8 + 0.4 * 0.258 - 1.0) + (0.8 + 0.4 * 0.359 - 1.0))).abs() < 1e-9, "{}", lp.worst);
        assert!((lp.best - 1.4).abs() < 1e-9);
    }

    #[test]
    fn segments_and_whole_steps() {
        // Endurance power plant (game record): Shell integrity 0-500 ×0.8-×1.0 and 501-1000
        // ×1.0-×1.2; Voltage Regulator and Stator Cores add -1 / 0 / +1 power pips
        let r = by_name("Endurance");
        let shell = r.slots.iter().position(|s| s.options[0].0 == "Borase").unwrap();
        let mut qs = vec![500; r.slots.len()];
        qs[shell] = 836; // counts as 892: on the upper segment
        let outs = outcomes(r, &qs);
        let hp = outs.iter().find(|o| o.stat == "health_maxhealth").unwrap();
        let want = 270.0 * (1.0 + 0.2 * (892.0 - 501.0) / (1000.0 - 501.0));
        assert!((hp.value().unwrap() - want).abs() < 1e-6, "{:?}", hp.value());
        assert!(hp.shown_pct() > 15.0);
        assert!((hp.best - 1.2).abs() < 1e-9 && hp.worst < 1.0);
        // pips: quality 500 in both = standard; both at 900+ = +2; both under 400 = -2
        let pips = |q: u32| {
            let mut qs = vec![500; r.slots.len()];
            for (i, s) in r.slots.iter().enumerate() {
                if s.mods.iter().any(|m| m.additive()) {
                    qs[i] = q;
                }
            }
            outcomes(r, &qs).into_iter().find(|o| o.stat == "itemresource_powergeneration").unwrap()
        };
        let p = pips(500);
        assert!(p.additive && p.factor == 0.0 && p.value() == Some(15.0) && p.change_text() == "+0");
        let p = pips(1000);
        assert_eq!(p.value(), Some(17.0));
        assert_eq!(p.change_text(), "+2");
        assert_eq!((p.worst, p.best), (-2.0, 2.0));
        let p = pips(100);
        assert!(p.value().unwrap() < 15.0 && !p.not_worse());
    }

    #[test]
    fn full_item_stats() {
        let r = by_name("Klein-S1 Mining Laser");
        let outs = outcomes(r, &[500, 500, 500]);
        let other = other_stats(r, &outs);
        let get = |l: &str| other.iter().find(|x| x.1 == l).map(|x| x.2.as_f64().unwrap());
        assert_eq!(get("Extraction power"), Some(2220.0));
        assert_eq!(get("Optimal range"), Some(45.0));
        assert_eq!(get("Laser power"), None, "already shown as a crafted value");
        let p4 = by_name("P4-AR Rifle");
        let o = other_stats(p4, &outcomes(p4, &[500, 500, 500]));
        assert!(o.iter().any(|x| x.1.starts_with("Damage per round") && x.2.as_f64() == Some(12.0)), "{o:?}");
        assert!(o.iter().any(|x| x.1 == "Magazine" && x.2.as_f64() == Some(40.0)));
        assert!(!o.iter().any(|x| x.1 == "Fire rate"), "fire rate is a crafted stat on the P4-AR");
    }

    #[test]
    fn chances_follow_the_spread() {
        // common ship ore: 501..1000, mean 500, sd 143 (Pyro 149)
        let c = chances("Iron", 700);
        let pyro = c.iter().find(|x| x.0 == "Pyro").unwrap().1;
        let rest = c.iter().find(|x| x.0 == "Elsewhere").unwrap().1;
        assert!(pyro > rest && rest > 0.15 && rest < 0.17, "{c:?}");
        assert_eq!(chances("Iron", 400)[0].1, 1.0, "below the minimum: every rock");
        assert!(chance_at_least(&[501.0, 1000.0, 500.0, 143.0], 1001) == 0.0);
        // a quality counts from the start of its band: 758 -> chance of 700+
        assert_eq!(chances("Iron", 758), chances("Iron", 700));
    }

    #[test]
    fn every_quality_slot_material_is_known() {
        let d = data();
        for (id, r) in &d.blueprints {
            for s in r.slots.iter().filter(|s| !s.mods.is_empty()) {
                let m = &s.options[0].0;
                assert!(d.materials.contains_key(m) || m == "Recycled Material Composite", "{id}: {m}");
                for md in &s.mods {
                    assert!(d.stats.contains_key(&md.0), "{id}: stat {}", md.0);
                }
            }
        }
    }

    #[test]
    fn where_to_get_it() {
        assert_eq!(method("Iron"), "ship mining, then refine");
        assert_eq!(method("Hadanite"), "hand mining");
        let p = places("Iron", 3);
        assert_eq!(p.len(), 3);
        assert!(p[0].0.starts_with("Adir"), "{p:?}");
        assert_eq!(refineries("Copper", 2)[0], ("MIC-L5", 9));
        // Sadaryx: on Nyx I's surface since PTU 5.0.204 (the map), and at the Rockcracker sites
        let sad = places("Sadaryx", 3);
        assert!(sad[0].0.starts_with("Nyx I"), "{sad:?}");
        assert!(sad.iter().any(|x| x.0.starts_with("Rockcracker")), "{sad:?}");
        assert_eq!(method("Sadaryx"), "hand mining");
    }
}
