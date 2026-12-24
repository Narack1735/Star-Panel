//! How long you take to land after a quantum jump: from the jump ending to the landed flag, your
//! last 20 landings kept between sessions. The Contract card's on-time check allows that much
//! (the middle one of your landings, so one slow approach doesn't skew it); until there are 3,
//! a fixed 3 minutes.

use std::sync::{Mutex, OnceLock};

/// Until there are enough landings of your own.
pub const DEFAULT_SECS: f64 = 180.0;
const KEEP: usize = 20;
const NEED: usize = 3;
/// A landing more than 20 minutes after the jump wasn't the jump's approach.
pub const MAX_SECS: f64 = 20.0 * 60.0;

fn path() -> std::path::PathBuf {
    crate::dirs::config().join("landing-history.json")
}

fn history() -> &'static Mutex<Vec<f64>> {
    static H: OnceLock<Mutex<Vec<f64>>> = OnceLock::new();
    H.get_or_init(|| {
        let v = if std::env::var_os("SC_NETMON_DEMO").is_some() {
            Vec::new()
        } else {
            std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
        };
        Mutex::new(v)
    })
}

/// Keep one landing (seconds from the jump ending to touching down); saved unless `save` is off.
pub fn record(secs: f64, save: bool) {
    if !(20.0..=MAX_SECS).contains(&secs) {
        return; // too quick to be a landing after a jump, or too long to be the approach
    }
    let mut h = history().lock().unwrap();
    h.push(secs);
    if h.len() > KEEP {
        let cut = h.len() - KEEP;
        h.drain(..cut);
    }
    if save {
        if let Ok(t) = serde_json::to_string(&*h) {
            let _ = crate::dirs::save(&path(), t);
        }
    }
}

/// The allowance from a list of landings: (seconds, how many landings it's from; 0 = the default).
pub fn allowance_from(landings: &[f64]) -> (f64, usize) {
    if landings.len() < NEED {
        return (DEFAULT_SECS, 0);
    }
    let mut v = landings.to_vec();
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    let median = if v.len() % 2 == 0 { (v[mid - 1] + v[mid]) / 2.0 } else { v[mid] };
    (median, v.len())
}

/// The time allowed to land after a jump: (seconds, how many of your landings it's from).
pub fn allowance() -> (f64, usize) {
    if cfg!(test) {
        return allowance_from(&[]); // tests don't depend on whose PC this is
    }
    allowance_from(&history().lock().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_until_three_landings_then_the_middle_one() {
        assert_eq!(allowance_from(&[]), (DEFAULT_SECS, 0));
        assert_eq!(allowance_from(&[100.0, 300.0]), (DEFAULT_SECS, 0));
        assert_eq!(allowance_from(&[100.0, 900.0, 240.0]), (240.0, 3), "one slow approach doesn't skew it");
        assert_eq!(allowance_from(&[100.0, 200.0, 300.0, 400.0]), (250.0, 4));
    }
}
