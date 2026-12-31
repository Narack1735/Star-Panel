//! The materials you hold (storage.json in the settings folder): the Refinery view adds a job's
//! yield with its quality, the Storage card (storage_ui.rs) what you type in, and the craft view
//! shows it and takes off what a craft uses.
//!
//! Every change reads the file again first, so it can be edited by hand while the window is open.
//! A file that can't be read is never written over.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// The quality of a material that has none (Recycled Material Composite).
pub const NO_QUALITY: u32 = 0;

/// One material at one quality in one place.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Stack {
    pub material: String, // the name recipes use ("Aluminum")
    pub quality: u32,
    pub amount: f64, // SCU, or pieces (see counted)
    /// where it is: a station's name (see places), or what you called it; "" = not set
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
}

pub fn stack(material: &str, quality: u32, amount: f64) -> Stack {
    Stack { material: material.into(), quality, amount, place: String::new() }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Storage {
    #[serde(default)]
    materials: Vec<Stack>,
}

impl Stack {
    pub fn at(self, place: &str) -> Stack {
        Stack { place: place.trim().into(), ..self }
    }

    /// The same line: material, quality and place.
    pub fn same(&self, o: &Stack) -> bool {
        self.material == o.material && self.quality == o.quality && self.place == o.place
    }

    /// "Iron at quality 758", or just the name where there's no quality.
    pub fn name(&self) -> String {
        if self.quality == NO_QUALITY { self.material.clone() } else { format!("{} at quality {}", self.material, self.quality) }
    }
}

/// Less than this is nothing: recipes go down to 0.0078 SCU.
const NOTHING: f64 = 0.000_05;

/// Sums of hundredths drift in floating point: keep six decimals.
fn tidy(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// How much of it there is, wherever it is.
pub fn held(stacks: &[Stack], material: &str, quality: u32) -> f64 {
    stacks.iter().filter(|s| s.material == material && s.quality == quality).map(|s| s.amount).sum()
}

/// Enough, give or take the floating point.
pub fn enough(held: f64, need: f64) -> bool {
    held + NOTHING >= need
}

impl Storage {
    /// One line per material, quality and place, by name, best quality first.
    fn sort(&mut self) {
        let mut out: Vec<Stack> = Vec::new();
        for s in self.materials.drain(..) {
            match out.iter_mut().find(|o| o.same(&s)) {
                Some(o) => o.amount = tidy(o.amount + s.amount),
                None => out.push(Stack { amount: tidy(s.amount), ..s }),
            }
        }
        out.retain(|s| s.amount >= NOTHING);
        out.sort_by(|a, b| a.material.cmp(&b.material).then(b.quality.cmp(&a.quality)).then(a.place.cmp(&b.place)));
        self.materials = out;
    }

    fn add(&mut self, what: &[Stack]) {
        self.materials.extend(what.iter().cloned());
        self.sort();
    }

    /// Takes all of it, or nothing when anything is short, and says where it came from. A line with a
    /// place is taken there; one without from anywhere, unless `exact`: then only from what has no
    /// place set. From anywhere: one place that has enough, if there is one, else the most first.
    fn take(&mut self, what: &[Stack], exact: bool) -> Result<Vec<Stack>, String> {
        let mut left = self.materials.clone();
        let mut out = Vec::new();
        let (here, any): (Vec<&Stack>, Vec<&Stack>) = what.iter().partition(|w| exact || !w.place.is_empty());
        for (w, any) in here.into_iter().map(|w| (w, false)).chain(any.into_iter().map(|w| (w, true))) {
            let mut from: Vec<&mut Stack> = left.iter_mut().filter(|s| if any { s.material == w.material && s.quality == w.quality } else { s.same(w) }).collect();
            if !enough(from.iter().map(|s| s.amount).sum(), w.amount) {
                return Err(format!("Not enough {}{}.", w.name(), if w.place.is_empty() { String::new() } else { format!(" at {}", w.place) }));
            }
            // (the smallest that's enough; then what isn't, the most first)
            from.sort_by(|a, b| {
                let k = |s: &Stack| if enough(s.amount, w.amount) { (0, s.amount) } else { (1, -s.amount) };
                k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal)
            });
            let mut need = w.amount;
            for s in from {
                if need <= 0.0 {
                    break;
                }
                // (the last of it may be a hair short of what's asked)
                let part = if enough(s.amount, need) { need } else { s.amount };
                s.amount -= part;
                need -= part;
                out.push(Stack { amount: part, ..s.clone() });
            }
        }
        self.materials = left;
        self.sort();
        Ok(out)
    }

    /// Moves these lines, each from exactly where it says, to another place.
    fn relocate(&mut self, what: &[Stack], to: &str) -> Result<(), String> {
        let taken = self.take(what, true)?;
        self.add(&taken.into_iter().map(|s| s.at(to)).collect::<Vec<_>>());
        Ok(())
    }

    fn set(&mut self, line: &Stack, amount: f64) {
        self.materials.retain(|s| !s.same(line));
        self.add(&[Stack { amount, ..line.clone() }]);
    }
}

/// A settings file: empty if there's none yet, an error (and left alone) if it can't be read.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(file: &Path) -> Result<T, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(format!("Can't read {}: {e}", file.display())),
    };
    serde_json::from_str(&text).map_err(|e| format!("{} can't be read, so it was left as it is: {e}", file.display()))
}

fn read(file: &Path) -> Result<Storage, String> {
    let mut s: Storage = read_json(file)?;
    s.sort();
    Ok(s)
}

/// Read the file, change it, write it.
fn change_file(file: &Path, f: impl FnOnce(&mut Storage) -> Result<(), String>) -> Result<Storage, String> {
    let mut s = read(file)?;
    f(&mut s)?;
    let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    crate::dirs::save(file, text).map_err(|e| format!("Can't save {}: {e}", file.display()))?;
    Ok(s)
}

// ---------------------------------------------------------------- the one both views share

pub fn file() -> PathBuf {
    crate::dirs::config().join("storage.json")
}

/// SC_NETMON_DEMO, and tests: made-up amounts, and the real file is never touched.
fn demo() -> bool {
    cfg!(test) || std::env::var_os("SC_NETMON_DEMO").is_some()
}

static NOW: Mutex<Option<Storage>> = Mutex::new(None);

fn first() -> Storage {
    if demo() {
        let mut s = Storage::default();
        s.add(&[stack("Aluminum", 742, 0.31), stack("Aluminum", 610, 1.2), stack("Hephaestanite", 688, 0.05), stack("Iron", 521, 0.4).at("MIC-L1"), stack("Quartz", 1000, 112.48).at("MIC-L1"), stack("Beradom", 640, 70.0), stack("Beradom", 912, 12.0), stack("Recycled Material Composite", NO_QUALITY, 0.5)]);
        return s;
    }
    read(&file()).unwrap_or_else(|e| {
        eprintln!("storage: {e}");
        Storage::default()
    })
}

/// What you hold, by name, best quality first.
pub fn stacks() -> Vec<Stack> {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    now.get_or_insert_with(first).materials.clone()
}

fn change(f: impl FnOnce(&mut Storage) -> Result<(), String>) -> Result<(), String> {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if demo() {
        return f(now.get_or_insert_with(first));
    }
    *now = Some(change_file(&file(), f)?);
    Ok(())
}

pub fn add(what: &[Stack]) -> Result<(), String> {
    change(|s| {
        s.add(what);
        Ok(())
    })
}

/// Takes it all or nothing; what it gives back says where each part was.
pub fn take(what: &[Stack]) -> Result<Vec<Stack>, String> {
    let mut out = Vec::new();
    change(|s| {
        out = s.take(what, false)?;
        Ok(())
    })?;
    Ok(out)
}

/// Move lines (or part of them) from where they are to another place.
pub fn relocate(what: &[Stack], to: &str) -> Result<(), String> {
    change(|s| s.relocate(what, to))
}

/// Correct a line's amount by hand; 0 removes it.
pub fn set(line: &Stack, amount: f64) -> Result<(), String> {
    change(|s| {
        s.set(line, amount);
        Ok(())
    })
}

/// Takes it all from one place ("" = what has no place set), or nothing.
pub fn take_at(what: &[Stack], place: &str) -> Result<Vec<Stack>, String> {
    let what: Vec<Stack> = what.iter().map(|w| w.clone().at(place)).collect();
    let mut out = Vec::new();
    change(|s| {
        out = s.take(&what, true)?;
        Ok(())
    })?;
    Ok(out)
}

// ---------------------------------------------------------------- places

/// Where a refinery job's ore is: its station, by the name `places` has for it; "" when it isn't known.
pub fn station_place(station: &str) -> &str {
    if station == "Refinery" { "" } else { station }
}

/// The cities and stations you can keep things in, by system. One with a refinery has the name the
/// refinery jobs give it ("MIC-L1"), so it's the same place.
pub fn places() -> &'static [(String, Vec<String>)] {
    static ALL: std::sync::OnceLock<Vec<(String, Vec<String>)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<(String, Vec<String>)> = Vec::new();
        for kind in ["city", "station", "lagrange", "jump"] {
            for p in crate::resources::get().places.iter().filter(|p| p.kind == kind) {
                let name = match crate::refinery::at(&p.id) {
                    Some(r) => r.name.clone(),
                    None if kind == "jump" => format!("{} - {}", p.system, p.name),
                    None => p.name.clone(),
                };
                match out.iter_mut().find(|o| o.0 == p.system) {
                    Some(o) => o.1.push(name),
                    None => out.push((p.system.clone(), vec![name])),
                }
            }
        }
        out
    })
}

// ---------------------------------------------------------------- names

/// What a refinery ore is called in recipes; None for the construction scraps, which no recipe uses.
pub fn material_of(ore_id: &str) -> Option<String> {
    match ore_id {
        "aluminium" => Some("Aluminum".into()),
        "raw-ice" => Some("Pressurized Ice".into()),
        id if id.starts_with("construction-") => None,
        id => crate::refinery_calc::ore(id).map(|o| o.name.clone()),
    }
}

/// Every material a recipe uses, by name, and whether it's counted in pieces (gems, plants,
/// animal parts) rather than measured in SCU.
pub fn materials() -> &'static [(String, bool)] {
    static ALL: std::sync::OnceLock<Vec<(String, bool)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let used: std::collections::BTreeMap<&String, bool> = crate::crafting::data().blueprints.values().flat_map(|r| &r.slots).flat_map(|s| &s.options).map(|o| (&o.0, o.2)).collect();
        used.into_iter().map(|(m, c)| (m.clone(), c)).collect()
    })
}

/// What a material is (data/materials.json, tools/gen_materials.py): the Storage page's cards.
#[derive(serde::Deserialize, Default, Debug)]
pub struct MaterialInfo {
    pub kind: String, // "Metal", "Mineral", "Organic"...
    #[serde(default)]
    pub text: Option<String>, // the game's description
    pub picture: String,      // its box picture in data/storage/
}

pub fn material_info(material: &str) -> Option<&'static MaterialInfo> {
    #[derive(serde::Deserialize)]
    struct File {
        materials: std::collections::HashMap<String, MaterialInfo>,
    }
    static I: std::sync::OnceLock<std::collections::HashMap<String, MaterialInfo>> = std::sync::OnceLock::new();
    I.get_or_init(|| serde_json::from_str::<File>(crate::datapack::text("materials.json", crate::built_in!("materials.json"))).map(|f| f.materials).unwrap_or_default())
        .get(material)
}

pub fn counted(material: &str) -> bool {
    materials().iter().any(|m| m.0 == material && m.1)
}

/// "1.5 SCU" / "58 pieces"
pub fn amount_text(material: &str, v: f64) -> String {
    if counted(material) {
        return format!("{v:.0} {}", if v == 1.0 { "piece" } else { "pieces" });
    }
    format!("{} SCU", (v * 1e4).round() / 1e4)
}

/// The qualities a material can have; None if it has none. Mined ones start at 200 (the game's
/// spread starts at 201 or 501), animal parts at 1.
pub fn qualities(material: &str) -> Option<std::ops::RangeInclusive<u32>> {
    let m = crate::crafting::material(material)?;
    let low = m.dist.as_ref().is_some_and(|d| d[0] < 200.0);
    Some(if low { 1..=1000 } else { 200..=1000 })
}

/// A typed quality, checked.
pub fn quality_of(material: &str, typed: &str) -> Result<u32, String> {
    let Some(range) = qualities(material) else { return Ok(NO_QUALITY) };
    typed.trim().parse().ok().filter(|q| range.contains(q)).ok_or(format!("Enter a quality from {} to {} for {material}.", range.start(), range.end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_quality_is_one_line_and_others_stay_apart() {
        let mut s = Storage::default();
        s.add(&[stack("Iron", 521, 0.1), stack("Iron", 758, 1.94), stack("Iron", 521, 0.2), stack("Gold", 300, 999.99)]);
        assert_eq!(s.materials, [stack("Gold", 300, 999.99), stack("Iron", 758, 1.94), stack("Iron", 521, 0.3)]);
    }

    #[test]
    fn takes_all_or_nothing() {
        let mut s = Storage::default();
        s.add(&[stack("Iron", 758, 1.0), stack("Gold", 300, 0.05)]);
        let before = s.clone();
        assert!(s.take(&[stack("Iron", 758, 0.5), stack("Gold", 300, 0.06)], false).is_err());
        // two slots of one material count together; another quality doesn't help out
        assert!(s.take(&[stack("Iron", 758, 0.6), stack("Iron", 758, 0.6)], false).is_err());
        assert!(s.take(&[stack("Iron", 757, 0.1)], false).is_err());
        assert_eq!(s, before);
        // the last of it goes, and giving it back is an undo
        let used = [stack("Iron", 758, 0.3), stack("Gold", 300, 0.05)];
        s.take(&used, false).unwrap();
        assert_eq!(s.materials, [stack("Iron", 758, 0.7)]);
        s.add(&used);
        assert_eq!(s, before);
    }

    #[test]
    fn the_same_ore_in_two_places_stays_apart_and_moves() {
        let iron = |v: f64, p: &str| stack("Iron", 758, v).at(p);
        let mut s = Storage::default();
        s.add(&[iron(1.0, "MIC-L1"), iron(3.0, "Lorville"), iron(0.5, ""), iron(1.0, "MIC-L1")]);
        assert_eq!(s.materials, [iron(0.5, ""), iron(3.0, "Lorville"), iron(2.0, "MIC-L1")]);
        assert_eq!(held(&s.materials, "Iron", 758), 5.5);
        // part of a line, onto what's there already
        s.relocate(&[iron(0.5, "MIC-L1")], "Lorville").unwrap();
        assert_eq!(s.materials, [iron(0.5, ""), iron(3.5, "Lorville"), iron(1.5, "MIC-L1")]);
        // and back is an undo; what has no place set moves only itself
        s.relocate(&[iron(0.5, "Lorville")], "MIC-L1").unwrap();
        assert!(s.relocate(&[iron(0.6, "")], "Orison").is_err());
        s.relocate(&[iron(0.5, "")], "Orison").unwrap();
        assert_eq!(s.materials, [iron(3.0, "Lorville"), iron(2.0, "MIC-L1"), iron(0.5, "Orison")]);
        // all or nothing
        let before = s.clone();
        assert!(s.relocate(&[iron(1.0, "Lorville"), iron(9.0, "MIC-L1")], "Orison").is_err());
        assert_eq!(s, before);
        // a craft takes it anywhere: from one place that has enough, else from several; undone, it's as it was
        assert_eq!(s.take(&[iron(1.8, "")], false).unwrap(), [iron(1.8, "MIC-L1")]);
        s = before.clone();
        let took = s.take(&[iron(5.2, "")], false).unwrap();
        assert_eq!(took.iter().map(|t| t.place.as_str()).collect::<Vec<_>>(), ["Lorville", "MIC-L1", "Orison"]);
        s.add(&took);
        assert_eq!(s, before);
        assert!(s.take(&[iron(2.5, "MIC-L1")], false).is_err(), "a place given is only that place");
    }

    #[test]
    fn storage_from_before_places_still_loads() {
        let old = r#"{"materials":[{"material":"Iron","quality":758,"amount":5}]}"#;
        let s: Storage = serde_json::from_str(old).unwrap();
        assert_eq!(s.materials, [stack("Iron", 758, 5.0)]);
        assert!(!serde_json::to_string(&s).unwrap().contains("place"));
    }

    #[test]
    fn a_jobs_station_is_one_of_the_places() {
        let all: Vec<&String> = places().iter().flat_map(|p| &p.1).collect();
        for r in crate::refinery::all() {
            assert!(all.contains(&&r.name), "{}", r.name);
        }
        for n in ["Lorville", "Levski", "Everus Harbor", "Stanton - Pyro Gateway"] {
            assert_eq!(all.iter().filter(|x| x.as_str() == n).count(), 1, "{n}");
        }
        let one: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(one.len(), all.len(), "each once");
    }

    #[test]
    fn ten_crafts_of_a_tenth_leave_nothing() {
        let mut s = Storage::default();
        s.add(&[stack("Tin", 500, 1.0)]);
        for _ in 0..10 {
            s.take(&[stack("Tin", 500, 0.1)], false).unwrap();
        }
        assert!(s.materials.is_empty());
    }

    #[test]
    fn the_file_is_read_again_and_a_broken_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("sp-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = dir.join("storage.json");
        change_file(&f, |s| Ok(s.add(&[stack("Iron", 758, 1.94)]))).unwrap();
        // edited by hand meanwhile
        std::fs::write(&f, r#"{"materials":[{"material":"Iron","quality":758,"amount":5}]}"#).unwrap();
        let s = change_file(&f, |s| s.take(&[stack("Iron", 758, 1.0)], false).map(|_| ())).unwrap();
        assert_eq!(s.materials, [stack("Iron", 758, 4.0)]);
        assert_eq!(read(&f).unwrap(), s);
        std::fs::write(&f, "{ not json").unwrap();
        assert!(change_file(&f, |s| Ok(s.add(&[stack("Iron", 758, 1.0)]))).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_ore_has_its_recipe_name() {
        // all but the construction scraps name a material that some recipe uses
        let used: std::collections::HashSet<&str> = crate::crafting::data().blueprints.values().flat_map(|r| r.slots.iter().flat_map(|s| s.options.iter().map(|o| o.0.as_str()))).collect();
        for o in &crate::refinery_calc::data().ores {
            match material_of(&o.id) {
                Some(m) => assert!(used.contains(m.as_str()), "{m}"),
                None => assert!(o.id.starts_with("construction-"), "{}", o.id),
            }
        }
        assert!(counted("Hadanite") && !counted("Aluminum"));
        assert_eq!((qualities("Hadanite"), qualities("Yormandi Eye"), qualities("WiDoW")), (Some(200..=1000), Some(1..=1000), None));
    }
}
