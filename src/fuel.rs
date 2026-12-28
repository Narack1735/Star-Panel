//! How far your fuel gets you: quantum fuel per Gm for the ship you're in, from your own recorded
//! jumps in it (the last 20, kept between sessions) once there are 2, and until then from the ship's
//! stock quantum drive and tank in the game data (data/qt.json, tools/gen_qt.py). Telemetry doesn't
//! say which drive is fitted, so after a refit the recorded rate catches up within a few jumps.
//!
//! H2 time left comes from the session's fuel samples (src/session.rs).

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

/// A ship's stock quantum fit.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Stock {
    pub drive: String,
    /// quantum fuel burned per Gm, in SCU
    pub scu_per_gm: f64,
    /// the ship's quantum tank(s), in SCU
    pub tank_scu: f64,
}

#[derive(Deserialize, Default)]
struct StockData {
    ships: BTreeMap<String, Stock>,
}

fn stock_data() -> &'static StockData {
    static D: OnceLock<StockData> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str(crate::datapack::text("qt.json", crate::built_in!("qt.json"))).unwrap_or_default())
}

/// The stock fit for a ship's class name; a class the data names differently ("RSI_Constellation_Andromeda"
/// for "RSI_Constellation_Andromeda_GS") by the shortest record that starts with it.
pub fn stock(class: &str) -> Option<&'static Stock> {
    let ships = &stock_data().ships;
    if class.is_empty() {
        return None;
    }
    if let Some(s) = ships.get(class) {
        return Some(s);
    }
    let low = class.to_lowercase();
    ships.iter().filter(|(k, _)| k.to_lowercase().starts_with(&format!("{low}_"))).min_by_key(|(k, _)| k.len()).map(|(_, s)| s)
}

/// One recorded jump: how far, and how much of the tank it took.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Burn {
    pub distance_m: f64,
    pub qt_used: f64,
}

const KEEP: usize = 20;
/// Jumps shorter than this (100,000 km) say little about the rate.
const MIN_JUMP_M: f64 = 1.0e8;

#[derive(Serialize, Deserialize, Default)]
struct History {
    ships: BTreeMap<String, Vec<Burn>>,
}

fn history_path() -> std::path::PathBuf {
    crate::dirs::config().join("qt-history.json")
}

fn history() -> &'static Mutex<History> {
    static H: OnceLock<Mutex<History>> = OnceLock::new();
    H.get_or_init(|| {
        let h = if std::env::var_os("SC_NETMON_DEMO").is_some() {
            History::default()
        } else {
            std::fs::read_to_string(history_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
        };
        Mutex::new(h)
    })
}

/// Keep a finished jump for its ship (and save, unless `save` is off: demo and test sessions).
pub fn record(class: &str, burn: Burn, save: bool) {
    if class.is_empty() || burn.distance_m < MIN_JUMP_M || burn.qt_used <= 0.0005 {
        return;
    }
    let mut h = history().lock().unwrap();
    let v = h.ships.entry(class.to_string()).or_default();
    v.push(burn);
    if v.len() > KEEP {
        let cut = v.len() - KEEP;
        v.drain(..cut);
    }
    if save {
        if let Ok(t) = serde_json::to_string(&*h) {
            let _ = crate::dirs::save(&history_path(), t);
        }
    }
}

/// Where a rate comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// your last n jumps in this ship
    Recorded(usize),
    /// the ship's stock drive (its name)
    Stock(String),
}

/// Quantum fuel per Gm, as a fraction of a full tank.
#[derive(Clone, Debug, PartialEq)]
pub struct Rate {
    pub per_gm: f64,
    pub source: Source,
    /// the average jump, for "~N jumps" (recorded jumps only)
    pub avg_jump_m: Option<f64>,
}

/// The rate from a ship's recorded jumps (2 or more), else from its stock fit.
pub fn rate_from(burns: &[Burn], stock: Option<&Stock>) -> Option<Rate> {
    if burns.len() >= 2 {
        let gm: f64 = burns.iter().map(|b| b.distance_m / 1.0e9).sum();
        let used: f64 = burns.iter().map(|b| b.qt_used).sum();
        if gm > 0.0 && used > 0.0 {
            return Some(Rate { per_gm: used / gm, source: Source::Recorded(burns.len()), avg_jump_m: Some(gm * 1.0e9 / burns.len() as f64) });
        }
    }
    let s = stock?;
    (s.tank_scu > 0.0 && s.scu_per_gm > 0.0).then(|| Rate { per_gm: s.scu_per_gm / s.tank_scu, source: Source::Stock(s.drive.clone()), avg_jump_m: None })
}

/// Within half and twice what the stock drive burns (the drives of one size are within a quarter).
fn believable(b: &Burn, s: &Stock) -> bool {
    let x = b.qt_used / (b.distance_m / 1.0e9) / (s.scu_per_gm / s.tank_scu);
    (0.5..=2.0).contains(&x)
}

/// The rate for the ship you're in (its class name).
pub fn rate(class: &str) -> Option<Rate> {
    let mut burns = history().lock().unwrap().ships.get(class).cloned().unwrap_or_default();
    // (up to 1.6.0 a jump cut short was kept with the whole way's distance; no drive is that far off stock)
    if let Some(s) = stock(class).filter(|s| s.tank_scu > 0.0 && s.scu_per_gm > 0.0) {
        burns.retain(|b| believable(b, s));
    }
    rate_from(&burns, stock(class))
}

/// What a jump needs against what's in the tank: (fraction needed, how far the tank gets you in m).
pub fn jump_check(rate: &Rate, distance_m: f64, qt_left: f64) -> (f64, f64) {
    (rate.per_gm * distance_m / 1.0e9, qt_left.max(0.0) / rate.per_gm * 1.0e9)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prospector() -> Stock {
        Stock { drive: "Goliath".into(), scu_per_gm: 0.0058, tank_scu: 0.9 }
    }

    #[test]
    fn stock_until_two_jumps_then_your_own() {
        let s = prospector();
        let r = rate_from(&[], Some(&s)).unwrap();
        assert_eq!(r.source, Source::Stock("Goliath".into()));
        assert!((r.per_gm - 0.0058 / 0.9).abs() < 1e-12);
        let one = [Burn { distance_m: 40.0e9, qt_used: 0.4 }];
        assert_eq!(rate_from(&one, Some(&s)).unwrap().source, Source::Stock("Goliath".into()), "one jump isn't enough");
        let two = [Burn { distance_m: 40.0e9, qt_used: 0.4 }, Burn { distance_m: 20.0e9, qt_used: 0.2 }];
        let r = rate_from(&two, Some(&s)).unwrap();
        assert_eq!(r.source, Source::Recorded(2));
        assert!((r.per_gm - 0.01).abs() < 1e-12, "{}", r.per_gm);
        assert_eq!(r.avg_jump_m, Some(30.0e9));
        assert!(rate_from(&[], None).is_none(), "no stock data and no jumps: nothing");
    }

    #[test]
    fn a_jump_against_the_tank() {
        let r = Rate { per_gm: 0.01, source: Source::Recorded(3), avg_jump_m: None };
        let (need, reach) = jump_check(&r, 41.0e9, 0.26);
        assert!((need - 0.41).abs() < 1e-9);
        assert!((reach - 26.0e9).abs() < 1.0);
    }

    /// Against jumps recorded in the game (fuel used, distance): MISC Hull B 24.5 % for 94.67 Gm, Argo MOLE
    /// 23.1 % for 75.26 Gm (MIC-L3 to MIC-L5), Drake Marauder 18.36 % for 33.46 Gm.
    #[test]
    fn the_stock_rate_is_what_the_game_burns() {
        for (ship, used, gm) in [("MISC_Hull_B", 0.245, 94.67), ("ARGO_MOLE", 0.231, 75.26), ("DRAK_Marauder", 0.1836, 33.46)] {
            let r = rate_from(&[], stock(ship)).unwrap();
            assert!((r.per_gm * gm / used - 1.0).abs() < 0.04, "{ship}: {} for {used}", r.per_gm * gm);
            assert!(believable(&Burn { distance_m: gm * 1.0e9, qt_used: used }, stock(ship).unwrap()));
        }
        // the cut-short jump 1.6.0 kept
        assert!(!believable(&Burn { distance_m: 6.76e9, qt_used: 0.00132 }, stock("ARGO_MOLE").unwrap()));
    }

    #[test]
    fn the_stock_data_has_ships() {
        let p = stock("MISC_Prospector").expect("in qt.json");
        assert!(p.scu_per_gm > 0.0 && p.tank_scu > 0.0);
        assert!(stock("RSI_Constellation_Andromeda").is_some(), "found by the start of its name");
        assert!(stock("").is_none() && stock("NOPE_Nothing").is_none());
        // ships whose quantum slots have other names in the game data
        for ship in ["RSI_Aurora_GS_MR", "MISC_Hull_C", "DRAK_Golem", "DRAK_Cutter_Scout", "ANVL_Paladin"] {
            assert!(stock(ship).is_some_and(|p| p.scu_per_gm > 0.0 && p.tank_scu > 0.0), "{ship}");
        }
    }
}
