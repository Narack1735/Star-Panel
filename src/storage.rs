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

/// One material at one quality.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Stack {
    pub material: String, // the name recipes use ("Aluminum")
    pub quality: u32,
    pub amount: f64, // SCU, or pieces (see counted)
}

pub fn stack(material: &str, quality: u32, amount: f64) -> Stack {
    Stack { material: material.into(), quality, amount }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Storage {
    #[serde(default)]
    materials: Vec<Stack>,
}

impl Stack {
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

pub fn held(stacks: &[Stack], material: &str, quality: u32) -> f64 {
    stacks.iter().filter(|s| s.material == material && s.quality == quality).map(|s| s.amount).sum()
}

/// Enough, give or take the floating point.
pub fn enough(held: f64, need: f64) -> bool {
    held + NOTHING >= need
}

impl Storage {
    /// One line per material and quality, by name, best quality first.
    fn sort(&mut self) {
        let mut out: Vec<Stack> = Vec::new();
        for s in self.materials.drain(..) {
            match out.iter_mut().find(|o| o.material == s.material && o.quality == s.quality) {
                Some(o) => o.amount = tidy(o.amount + s.amount),
                None => out.push(Stack { amount: tidy(s.amount), ..s }),
            }
        }
        out.retain(|s| s.amount >= NOTHING);
        out.sort_by(|a, b| a.material.cmp(&b.material).then(b.quality.cmp(&a.quality)));
        self.materials = out;
    }

    fn add(&mut self, what: &[Stack]) {
        self.materials.extend(what.iter().cloned());
        self.sort();
    }

    /// Takes all of it, or nothing when anything is short.
    fn take(&mut self, what: &[Stack]) -> Result<(), String> {
        for w in what {
            let need: f64 = what.iter().filter(|x| x.material == w.material && x.quality == w.quality).map(|x| x.amount).sum();
            if !enough(held(&self.materials, &w.material, w.quality), need) {
                return Err(format!("Not enough {}.", w.name()));
            }
        }
        for w in what {
            if let Some(s) = self.materials.iter_mut().find(|s| s.material == w.material && s.quality == w.quality) {
                s.amount -= w.amount;
            }
        }
        self.sort();
        Ok(())
    }

    fn set(&mut self, material: &str, quality: u32, amount: f64) {
        self.materials.retain(|s| !(s.material == material && s.quality == quality));
        self.add(&[stack(material, quality, amount)]);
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
        s.add(&[stack("Aluminum", 742, 0.31), stack("Aluminum", 610, 1.2), stack("Hephaestanite", 688, 0.05), stack("Iron", 521, 0.4), stack("Quartz", 1000, 112.48), stack("Beradom", 640, 70.0), stack("Beradom", 912, 12.0), stack("Recycled Material Composite", NO_QUALITY, 0.5)]);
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

pub fn take(what: &[Stack]) -> Result<(), String> {
    change(|s| s.take(what))
}

/// Correct an amount by hand; 0 removes the line.
pub fn set(material: &str, quality: u32, amount: f64) -> Result<(), String> {
    change(|s| {
        s.set(material, quality, amount);
        Ok(())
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
        assert!(s.take(&[stack("Iron", 758, 0.5), stack("Gold", 300, 0.06)]).is_err());
        // two slots of one material count together; another quality doesn't help out
        assert!(s.take(&[stack("Iron", 758, 0.6), stack("Iron", 758, 0.6)]).is_err());
        assert!(s.take(&[stack("Iron", 757, 0.1)]).is_err());
        assert_eq!(s, before);
        // the last of it goes, and giving it back is an undo
        let used = [stack("Iron", 758, 0.3), stack("Gold", 300, 0.05)];
        s.take(&used).unwrap();
        assert_eq!(s.materials, [stack("Iron", 758, 0.7)]);
        s.add(&used);
        assert_eq!(s, before);
    }

    #[test]
    fn ten_crafts_of_a_tenth_leave_nothing() {
        let mut s = Storage::default();
        s.add(&[stack("Tin", 500, 1.0)]);
        for _ in 0..10 {
            s.take(&[stack("Tin", 500, 0.1)]).unwrap();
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
        let s = change_file(&f, |s| s.take(&[stack("Iron", 758, 1.0)])).unwrap();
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
