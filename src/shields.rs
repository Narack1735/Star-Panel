//! Shield faces: which face index the game sends is front, back, left ... is not documented,
//! so this keeps a face map per face count (in the config folder as shield-faces.json), with
//! defaults, a way to change it from the window, and the level of a named face.

use std::sync::Mutex;
use std::time::SystemTime;

use serde_json::{json, Value};

pub const NAMES: [&str; 6] = ["front", "back", "left", "right", "top", "bottom"];

pub fn label(name: &str) -> &'static str {
    match name {
        "front" => "Front",
        "back" => "Rear",
        "left" => "Left",
        "right" => "Right",
        "top" => "Top",
        "bottom" => "Bottom",
        _ => "?",
    }
}

pub fn short(name: &str) -> &'static str {
    match name {
        "front" => "F",
        "back" => "R",
        "left" => "L",
        "right" => "Rt",
        "top" => "T",
        "bottom" => "B",
        _ => "?",
    }
}

/// The guess before you've checked in game.
pub fn defaults(count: usize) -> Vec<String> {
    let order: &[&str] = match count {
        1 => &["front"],
        2 => &["front", "back"],
        4 => &["front", "back", "left", "right"],
        _ => &NAMES,
    };
    (0..count).map(|i| order.get(i).copied().unwrap_or("front").to_string()).collect()
}

fn file() -> std::path::PathBuf {
    crate::dirs::config().join("shield-faces.json")
}

static CACHE: Mutex<Option<(Option<SystemTime>, Value)>> = Mutex::new(None);

fn saved() -> Value {
    let f = file();
    let mtime = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
    let mut c = CACHE.lock().unwrap();
    if let Some((t, v)) = c.as_ref() {
        if *t == mtime {
            return v.clone();
        }
    }
    let v = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}));
    *c = Some((mtime, v.clone()));
    v
}

/// Face names for a ship with `count` faces, index by index.
pub fn map(count: usize) -> Vec<String> {
    let v = saved();
    match v.get(count.to_string()).and_then(Value::as_array) {
        Some(a) if a.len() == count => a.iter().map(|x| x.as_str().unwrap_or("front").to_string()).collect(),
        _ => defaults(count),
    }
}

/// Has the face map for this many faces been set by you (checked against a hit from a known side)?
pub fn confirmed(count: usize) -> bool {
    saved().get(count.to_string()).and_then(Value::as_array).is_some_and(|a| a.len() == count)
}

/// Change one face's name and save.
pub fn set(count: usize, index: usize, name: &str) {
    let mut m = map(count);
    if index < m.len() {
        m[index] = name.to_string();
    }
    let mut v = saved();
    v[count.to_string()] = json!(m);
    let _ = crate::dirs::save(&file(), v.to_string());
}

/// 0..1 from a fraction or a percentage.
fn unit(x: f64) -> f64 {
    if x > 1.5 { (x / 100.0).clamp(0.0, 1.0) } else { x.clamp(0.0, 1.0) }
}

/// Face levels (0..1) from a vehicle state.
pub fn faces(vs: &Value) -> Vec<f64> {
    vs.pointer("/shields/faces").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).map(unit).collect()).unwrap_or_default()
}

/// The level of a named face (the lowest, if the map gives the name to several faces).
pub fn level(vs: &Value, name: &str) -> Option<f64> {
    let f = faces(vs);
    let m = map(f.len());
    f.iter().zip(m.iter()).filter(|(_, n)| n.as_str() == name).map(|(x, _)| *x).reduce(f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_and_levels() {
        assert_eq!(defaults(4), vec!["front", "back", "left", "right"]);
        assert_eq!(defaults(6)[5], "bottom");
        let v = json!({ "shields": { "faces": [0.9, 0.15, 0.8, 0.8] } });
        assert_eq!(faces(&v).len(), 4);
        // with the default map (no saved file in a fresh config this is the guess)
        let m = map(4);
        let back_idx = m.iter().position(|n| n == "back").unwrap();
        assert!((level(&v, "back").unwrap() - faces(&v)[back_idx]).abs() < 1e-9);
        assert_eq!(label("back"), "Rear");
    }
}
