//! The window's panels, arranged by you: for each situation (in a ship, in a turret, in a ground
//! vehicle, on foot) a list of columns, each 1 or 2 wide, each a list of panels top to bottom, and
//! the panels you've hidden. Saved in the config folder as layout.json with the interface scale.
//!
//! Today's arrangement is the default: nothing changes until you press Arrange. A panel the saved
//! layout doesn't know of (added in a later version) goes where the default puts it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The situations, as the window tells them apart: (id, name).
pub const SITUATIONS: &[(&str, &str)] = &[("ship", "In a ship"), ("turret", "In a turret"), ("ride", "Ground vehicle or suit"), ("foot", "On foot")];

/// Every panel: (id, name in Arrange mode).
pub const PANELS: &[(&str, &str)] = &[
    ("body", "Body"),
    ("location", "Location"),
    ("contract", "Contract"),
    ("session", "Session"),
    ("operator", "Operator mode"),
    ("ship", "Ship"),
    ("turret", "Turret"),
    ("ride", "Vehicle"),
    ("shields", "Shields and hull"),
    ("power", "Power"),
    ("warnings", "Warning lights"),
    ("fuel", "Fuel"),
    ("environment", "Environment"),
    ("flight", "Flight"),
    ("quantum", "Quantum"),
    ("assists", "Flight assists and light amp"),
    ("weapons", "Weapons"),
    ("turret_weapons", "Turret weapons"),
    ("jobs", "Refinery jobs"),
    ("resources", "Mining or salvage"),
    ("perf", "Server and performance"),
];

pub fn panel_name(id: &str) -> &'static str {
    PANELS.iter().find(|(p, _)| *p == id).map(|(_, n)| *n).unwrap_or("Panel")
}

/// One column: 1 or 2 wide, its panels top to bottom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    #[serde(default)]
    pub wide: bool,
    pub panels: Vec<String>,
}

/// A situation's arrangement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    pub columns: Vec<Column>,
    #[serde(default)]
    pub hidden: Vec<String>,
}

/// Where a panel is, or goes: (column, position in it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    In(usize, usize),
    Hidden,
}

fn col(wide: bool, panels: &[&str]) -> Column {
    Column { wide, panels: panels.iter().map(|s| s.to_string()).collect() }
}

/// Today's arrangement (Star-Panel 1.2): character | the vehicle in the middle, 2 wide | flight.
pub fn default_for(situation: &str) -> Arrangement {
    let columns = match situation {
        "turret" => vec![
            col(false, &["body", "location", "contract", "session"]),
            col(true, &["operator", "turret", "turret_weapons", "shields", "warnings"]),
            col(false, &["jobs", "resources", "flight", "quantum", "assists", "perf"]),
        ],
        "ride" => vec![
            col(false, &["body", "contract", "session"]),
            col(true, &["operator", "ride", "weapons", "environment"]),
            col(false, &["location", "jobs", "resources", "perf"]),
        ],
        "foot" => vec![
            col(false, &["session", "location", "environment", "weapons"]),
            col(true, &["body"]),
            col(false, &["jobs", "contract", "resources", "perf"]),
        ],
        _ => vec![
            col(false, &["body", "location", "contract", "session"]),
            col(true, &["operator", "ship", "shields", "power", "warnings", "fuel", "environment"]),
            col(false, &["jobs", "resources", "flight", "quantum", "assists", "weapons", "perf"]),
        ],
    };
    Arrangement { columns, hidden: Vec::new() }
}

impl Arrangement {
    fn all(&self) -> impl Iterator<Item = &String> {
        self.columns.iter().flat_map(|c| c.panels.iter()).chain(self.hidden.iter())
    }

    /// Sorted out after loading: no unknown or doubled panels, no empty layout, and every panel
    /// the default has for this situation is somewhere (new ones go where the default puts them).
    pub fn tidy(mut self, situation: &str) -> Self {
        let mut seen = std::collections::HashSet::new();
        for c in &mut self.columns {
            c.panels.retain(|p| PANELS.iter().any(|(k, _)| k == p) && seen.insert(p.clone()));
        }
        self.hidden.retain(|p| PANELS.iter().any(|(k, _)| k == p) && seen.insert(p.clone()));
        if self.columns.is_empty() {
            return default_for(situation);
        }
        let def = default_for(situation);
        for (ci, c) in def.columns.iter().enumerate() {
            for (pi, p) in c.panels.iter().enumerate() {
                if !self.all().any(|x| x == p) {
                    let ci = ci.min(self.columns.len() - 1);
                    let at = pi.min(self.columns[ci].panels.len());
                    self.columns[ci].panels.insert(at, p.clone());
                }
            }
        }
        self
    }

    pub fn find(&self, panel: &str) -> Option<Spot> {
        for (ci, c) in self.columns.iter().enumerate() {
            if let Some(pi) = c.panels.iter().position(|p| p == panel) {
                return Some(Spot::In(ci, pi));
            }
        }
        self.hidden.iter().any(|p| p == panel).then_some(Spot::Hidden)
    }

    /// Move a panel: into a column at a position (counted before it's taken out), or to Hidden.
    pub fn move_panel(&mut self, panel: &str, to: Spot) {
        let Some(from) = self.find(panel) else { return };
        let to = match (from, to) {
            // taken out above the place it goes to: that place moves up one
            (Spot::In(fc, fp), Spot::In(tc, tp)) if fc == tc && fp < tp => Spot::In(tc, tp - 1),
            _ => to,
        };
        match from {
            Spot::In(c, p) => {
                self.columns[c].panels.remove(p);
            }
            Spot::Hidden => self.hidden.retain(|x| x != panel),
        }
        match to {
            Spot::In(c, p) => {
                let c = c.min(self.columns.len().saturating_sub(1));
                if let Some(col) = self.columns.get_mut(c) {
                    let p = p.min(col.panels.len());
                    col.panels.insert(p, panel.to_string());
                }
            }
            Spot::Hidden => self.hidden.push(panel.to_string()),
        }
    }

    /// Add an empty 1-wide column on the right.
    pub fn add_column(&mut self) {
        if self.columns.len() < MAX_COLUMNS {
            self.columns.push(Column { wide: false, panels: Vec::new() });
        }
    }

    /// Take a column away; its panels go to the column on its left (or right, for the first).
    pub fn remove_column(&mut self, c: usize) {
        if self.columns.len() <= 1 || c >= self.columns.len() {
            return;
        }
        let gone = self.columns.remove(c);
        let to = c.saturating_sub(1).min(self.columns.len() - 1);
        self.columns[to].panels.extend(gone.panels);
    }
}

pub const MAX_COLUMNS: usize = 8;
pub const SCALES: (f32, f32) = (0.75, 2.0);

/// Everything saved: each situation's arrangement and the interface scale.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layouts {
    #[serde(default)]
    pub situations: BTreeMap<String, Arrangement>,
    #[serde(default)]
    pub scale: Option<f32>,
}

fn file() -> std::path::PathBuf {
    crate::dirs::config().join("layout.json")
}

impl Layouts {
    pub fn load() -> Self {
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = crate::dirs::save(&file(), b);
        }
    }

    /// The arrangement in use for a situation: yours, else today's.
    pub fn get(&self, situation: &str) -> Arrangement {
        match self.situations.get(situation) {
            Some(a) => a.clone().tidy(situation),
            None => default_for(situation),
        }
    }

    pub fn set(&mut self, situation: &str, a: Arrangement) {
        if a == default_for(situation) {
            self.situations.remove(situation); // back to the default: it follows later versions
        } else {
            self.situations.insert(situation.to_string(), a);
        }
        self.save();
    }

    pub fn scale(&self) -> f32 {
        self.scale.unwrap_or(1.0).clamp(SCALES.0, SCALES.1)
    }
}

/// Column widths for the space there is: 1-wide columns keep `narrow`, 2-wide ones share the
/// rest (at least `narrow` each, as the centre column always did). Returns the widths and whether
/// they need more room than there is (then the window scrolls sideways).
pub fn widths(columns: &[Column], room: f32, narrow: f32, gap: f32) -> (Vec<f32>, bool) {
    let n = columns.len().max(1) as f32;
    let wide = columns.iter().filter(|c| c.wide).count() as f32;
    let fixed = columns.iter().filter(|c| !c.wide).count() as f32 * narrow + gap * (n - 1.0);
    let each = if wide > 0.0 { ((room - fixed) / wide).max(narrow) } else { narrow };
    let w: Vec<f32> = columns.iter().map(|c| if c.wide { each } else { narrow }).collect();
    let total = w.iter().sum::<f32>() + gap * (n - 1.0);
    (w, total > room + 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_whole() {
        for (s, _) in SITUATIONS {
            let a = default_for(s);
            assert_eq!(a.clone().tidy(s), a, "{s}: the default is already tidy");
            for p in a.all() {
                assert!(PANELS.iter().any(|(k, _)| k == p), "{s}: {p}");
            }
            assert!(a.columns.iter().any(|c| c.wide), "{s}: today's centre column is 2 wide");
        }
    }

    #[test]
    fn moving_panels() {
        let mut a = default_for("ship");
        // Quantum to the top of the first column
        a.move_panel("quantum", Spot::In(0, 0));
        assert_eq!(a.columns[0].panels[0], "quantum");
        assert!(!a.columns[2].panels.contains(&"quantum".to_string()));
        // down within one column: lands where it was dropped
        a.move_panel("quantum", Spot::In(0, 3)); // between contract (2) and session (3)
        assert_eq!(a.columns[0].panels, ["body", "location", "quantum", "contract", "session"].map(String::from));
        // hidden and back
        a.move_panel("assists", Spot::Hidden);
        assert_eq!(a.find("assists"), Some(Spot::Hidden));
        a.move_panel("assists", Spot::In(1, 0));
        assert_eq!(a.find("assists"), Some(Spot::In(1, 0)));
        assert!(a.hidden.is_empty());
    }

    #[test]
    fn columns_come_and_go_without_losing_panels() {
        let mut a = default_for("ship");
        let count = |a: &Arrangement| a.all().count();
        let n = count(&a);
        a.add_column();
        assert_eq!(a.columns.len(), 4);
        a.move_panel("perf", Spot::In(3, 0));
        a.remove_column(3);
        assert_eq!(count(&a), n);
        assert_eq!(a.find("perf"), Some(Spot::In(2, 6)), "back to the column on the left");
        a.remove_column(0);
        assert_eq!(a.columns.len(), 2);
        assert_eq!(count(&a), n);
        for _ in 0..20 {
            a.add_column();
        }
        assert_eq!(a.columns.len(), MAX_COLUMNS);
    }

    #[test]
    fn a_saved_layout_is_tidied() {
        // unknown and doubled panels go; one the default has and the save lacks comes back
        let saved = Arrangement { columns: vec![col(false, &["body", "nonsense", "body"]), col(true, &["ship"])], hidden: vec!["perf".into()] };
        let a = saved.tidy("ship");
        assert_eq!(a.columns[0].panels.iter().filter(|p| *p == "body").count(), 1);
        assert!(a.find("nonsense").is_none());
        assert_eq!(a.find("perf"), Some(Spot::Hidden), "hidden stays hidden");
        for p in default_for("ship").all() {
            assert!(a.find(p).is_some(), "{p} came back");
        }
        assert_eq!(Arrangement { columns: vec![], hidden: vec![] }.tidy("foot"), default_for("foot"));
    }

    #[test]
    fn widths_follow_the_window() {
        let three = default_for("ship").columns;
        // today's window: the centre takes what's left
        let (w, over) = widths(&three, 1244.0, 330.0, 8.0);
        assert_eq!(w, vec![330.0, 568.0, 330.0]);
        assert!(!over);
        // 1080p, five slots: narrow | wide | narrow | narrow
        let five = vec![col(false, &[]), col(true, &[]), col(false, &[]), col(false, &[])];
        let (w, _) = widths(&five, 1884.0, 330.0, 8.0);
        assert_eq!(w[1], 1884.0 - 3.0 * 330.0 - 24.0);
        // too narrow a window: wide columns keep a column's width, and it scrolls
        let (w, over) = widths(&three, 800.0, 330.0, 8.0);
        assert_eq!(w[1], 330.0);
        assert!(over);
    }

    #[test]
    fn saved_and_read_back() {
        let mut l = Layouts::default();
        let mut a = default_for("foot");
        a.move_panel("perf", Spot::Hidden);
        l.situations.insert("foot".into(), a.clone());
        l.scale = Some(1.25);
        let back: Layouts = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
        assert_eq!(back.get("foot"), a);
        assert_eq!(back.get("ship"), default_for("ship"));
        assert_eq!(back.scale(), 1.25);
        assert_eq!(Layouts { scale: Some(9.0), ..Default::default() }.scale(), SCALES.1);
    }
}
