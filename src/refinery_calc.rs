//! Refinery calculator engine: a direct port of the handoff's `sc-refinery-engine.mjs`.
//!
//!   time  = timeFactor × ( Σ ore.cormackSecPerSCU × scu  +  2.5 × inertScu )      (floor)
//!   yield = scu × topYield% × [0.70, 0.85, 1.00][tier] × (1 + bonus%)            (floor 0.01)
//!   cost  = ore.cormackCostPerSCU × costFactor × scu × (usage < 100 % ? 0.5 : 1)  (floor)
//!
//! Data: data/sc-refinery-data.json (methods, ores, refineries with explicit-zero bonuses),
//! built into the program. Pure functions; exact values are kept until display.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

const EPS: f64 = 1e-9; // guards floor() against binary floating-point error (4.35 × 100 = 434.999…)

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    #[serde(rename = "inertSecPerSCU")]
    pub inert_sec_per_scu: f64,
    pub yield_tier_factor: Vec<f64>,
    pub low_usage_cost_factor: f64,
    pub usage_threshold_pct: f64,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Method {
    pub id: String,
    pub name: String,
    pub time_factor: f64,
    pub cost_factor: f64,
    pub yield_tier: usize,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Ore {
    pub id: String,
    pub name: String,
    #[serde(rename = "cormackSecPerSCU")]
    pub cormack_sec_per_scu: f64,
    pub top_yield_pct: f64,
    #[serde(rename = "cormackCostPerSCU")]
    pub cormack_cost_per_scu: f64,
    #[serde(rename = "cormackCostPerSCUMin")]
    #[allow(dead_code)] // the cost interval: used by the in-game observation test
    pub cormack_cost_per_scu_min: f64,
    #[serde(rename = "cormackCostPerSCUMax")]
    #[allow(dead_code)]
    pub cormack_cost_per_scu_max: f64,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Refinery {
    pub id: String,
    pub name: String,
    pub yield_bonus_pct: HashMap<String, f64>,
    #[serde(default)]
    pub observed_but_not_listed_in_game: HashMap<String, f64>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    pub game_data_date: String,
    pub rules: Rules,
    pub methods: Vec<Method>,
    pub ores: Vec<Ore>,
    pub refineries: Vec<Refinery>,
}

pub fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str(crate::datapack::text("sc-refinery-data.json", crate::built_in!("sc-refinery-data.json"))).expect("sc-refinery-data.json"))
}

/// Does this text load as refinery data? (datapack.rs)
pub fn data_ok(t: &str) -> bool {
    serde_json::from_str::<Data>(t).is_ok_and(|d| !d.refineries.is_empty() && !d.methods.is_empty() && !d.ores.is_empty())
}

pub fn method(id: &str) -> Option<&'static Method> {
    data().methods.iter().find(|m| m.id == id)
}
pub fn ore(id: &str) -> Option<&'static Ore> {
    data().ores.iter().find(|o| o.id == id)
}
pub fn refinery(id: &str) -> Option<&'static Refinery> {
    data().refineries.iter().find(|r| r.id == id)
}

/// Round down to `decimals`, the way the game displays values.
pub fn floor_to(v: f64, decimals: i32) -> f64 {
    let k = 10f64.powi(decimals);
    (v * k + EPS).floor() / k
}

/// Seconds as the game shows them: whole seconds, or whole minutes from 1 h.
pub fn display_seconds(s: f64) -> u64 {
    let s = (s + EPS).floor().max(0.0) as u64;
    if s >= 3600 { s - s % 60 } else { s }
}

pub fn format_duration(seconds: f64) -> String {
    let s = display_seconds(seconds);
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {sec:02}s")
    } else {
        format!("{sec}s")
    }
}

/// Yield bonus (%) for an ore at a refinery; 0 when either is unknown or none is chosen.
pub fn bonus_pct(refinery_id: Option<&str>, ore_id: &str) -> f64 {
    refinery_id.and_then(refinery).and_then(|r| r.yield_bonus_pct.get(ore_id)).copied().unwrap_or(0.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub ore: String,
    pub scu: f64,
}

/// Exact job time in seconds (unknown ores / methods count as 0: the UI only offers known ids).
pub fn time_seconds(batches: &[Batch], method_id: &str, inert_scu: f64) -> f64 {
    let Some(m) = method(method_id) else { return 0.0 };
    let mut per_cormack = data().rules.inert_sec_per_scu * inert_scu;
    for b in batches {
        per_cormack += ore(&b.ore).map(|o| o.cormack_sec_per_scu).unwrap_or(0.0) * b.scu;
    }
    m.time_factor * per_cormack
}

/// Exact refined output in SCU for one ore.
pub fn yield_scu(ore_id: &str, scu: f64, method_id: &str, bonus: f64) -> f64 {
    let (Some(m), Some(o)) = (method(method_id), ore(ore_id)) else { return 0.0 };
    scu * (o.top_yield_pct / 100.0) * data().rules.yield_tier_factor[m.yield_tier] * (1.0 + bonus / 100.0)
}

/// Exact cost in aUEC for one ore; `usage` None = full price.
pub fn cost(ore_id: &str, scu: f64, method_id: &str, usage: Option<f64>) -> f64 {
    let (Some(m), Some(o)) = (method(method_id), ore(ore_id)) else { return 0.0 };
    let r = &data().rules;
    let f = match usage {
        Some(u) if u < r.usage_threshold_pct => r.low_usage_cost_factor,
        _ => 1.0,
    };
    o.cormack_cost_per_scu * m.cost_factor * scu * f
}

#[derive(Clone, Debug)]
pub struct Line {
    pub ore: String,
    pub scu: f64,
    pub bonus: f64,
    pub yield_scu: f64, // floored to 0.01
    pub cost: f64,      // exact
    pub seconds: f64,   // this ore's own refine time (exact)
}

#[derive(Clone, Debug)]
pub struct Quote {
    pub method: &'static Method,
    pub seconds_exact: f64,
    pub seconds: u64,
    pub duration: String,
    pub cost: u64,      // summed, floored once
    pub yield_scu: f64, // sum of floored lines, floored
    pub lines: Vec<Line>,
    pub idle_seconds: f64, // what the inert / idle material adds (exact)
}

pub struct Job<'a> {
    pub batches: &'a [Batch],
    pub inert_scu: f64,
    pub refinery: Option<&'a str>,
    pub usage: Option<f64>,
}

/// A full quote for one job on one method, rounded the way the game shows it.
pub fn quote(job: &Job, method_id: &str) -> Option<Quote> {
    let m = method(method_id)?;
    let lines: Vec<Line> = job
        .batches
        .iter()
        .map(|b| {
            let bonus = bonus_pct(job.refinery, &b.ore);
            Line {
                ore: b.ore.clone(),
                scu: b.scu,
                bonus,
                yield_scu: floor_to(yield_scu(&b.ore, b.scu, method_id, bonus), 2),
                cost: cost(&b.ore, b.scu, method_id, job.usage),
                seconds: time_seconds(std::slice::from_ref(b), method_id, 0.0),
            }
        })
        .collect();
    let s = time_seconds(job.batches, method_id, job.inert_scu);
    Some(Quote {
        method: m,
        seconds_exact: s,
        seconds: display_seconds(s),
        duration: format_duration(s),
        cost: (lines.iter().map(|l| l.cost).sum::<f64>() + EPS).floor().max(0.0) as u64,
        yield_scu: floor_to(lines.iter().map(|l| l.yield_scu).sum(), 2),
        idle_seconds: m.time_factor * data().rules.inert_sec_per_scu * job.inert_scu,
        lines,
    })
}

/// The same job on all nine methods (data order).
pub fn quote_all(job: &Job) -> Vec<Quote> {
    data().methods.iter().filter_map(|m| quote(job, &m.id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Every recorded in-game observation (1,331), with the reference runner's pass rule: the
    /// game value lies between the result for the typed SCU and for SCU + 0.01 (cost: within
    /// the ore's cost interval).
    #[test]
    fn replays_all_in_game_observations() {
        let v: Value = serde_json::from_str(include_str!("../tests/data/sc-refinery-test-vectors.json")).unwrap();
        let vectors = v["vectors"].as_array().unwrap();
        let step = 0.01;
        let (mut pass, mut fails) = (0, Vec::new());
        for x in vectors {
            let kind = x["kind"].as_str().unwrap();
            let m = x["method"].as_str().unwrap();
            let obs = x["observed"].as_f64().unwrap();
            let (lo, hi) = match kind {
                "time" => {
                    let b: Vec<Batch> = x["batches"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|b| Batch { ore: b["ore"].as_str().unwrap().into(), scu: b["scu"].as_f64().unwrap() })
                        .collect();
                    let inert = x["inertScu"].as_f64().unwrap_or(0.0);
                    let parts = x["inertParts"].as_f64().unwrap_or(0.0);
                    let b2: Vec<Batch> = b.iter().map(|b| Batch { ore: b.ore.clone(), scu: b.scu + step }).collect();
                    (display_seconds(time_seconds(&b, m, inert)) as f64, display_seconds(time_seconds(&b2, m, inert + step * parts)) as f64)
                }
                "yield" => {
                    let (o, scu, bonus) = (x["ore"].as_str().unwrap(), x["scu"].as_f64().unwrap(), x["bonusPct"].as_f64().unwrap_or(0.0));
                    (floor_to(yield_scu(o, scu, m, bonus), 2), floor_to(yield_scu(o, scu + step, m, bonus), 2))
                }
                _ => {
                    let (o, scu, usage) = (x["ore"].as_str().unwrap(), x["scu"].as_f64().unwrap(), x["usagePct"].as_f64());
                    let ore = ore(o).unwrap();
                    let bound = |s: f64, per: f64| (cost(o, s, m, usage) / ore.cormack_cost_per_scu * per).floor();
                    (bound(scu, ore.cormack_cost_per_scu_min), bound(scu + step, ore.cormack_cost_per_scu_max))
                }
            };
            if obs >= lo - 1e-9 && obs <= hi + 1e-9 {
                pass += 1;
            } else {
                fails.push(format!("{kind} {m} {x} -> [{lo}, {hi}]"));
            }
        }
        assert!(fails.is_empty(), "{} of {} failed:\n{}", fails.len(), vectors.len(), fails.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
        assert_eq!(pass, 1331);
    }

    /// The handoff's worked examples (section 6).
    #[test]
    fn worked_examples() {
        let b = |o: &str, s: f64| Batch { ore: o.into(), scu: s };
        // Titanium 14.80 SCU, Cormack, CRU-L1 (−1 %), usage 1,118 %: 2m 28s · 4.61 SCU · 242 aUEC
        let t = [b("titanium", 14.8)];
        let q = quote(&Job { batches: &t, inert_scu: 0.0, refinery: Some("cru-l1"), usage: Some(1118.0) }, "cormack").unwrap();
        assert_eq!((q.duration.as_str(), q.yield_scu, q.cost), ("2m 28s", 4.61, 242));
        // Silicon 16.85 + Taranite 10.98, Ferron: 2h 24m
        let st = [b("silicon", 16.85), b("taranite", 10.98)];
        assert_eq!(format_duration(time_seconds(&st, "ferron", 0.0)), "2h 24m");
        // Iron 14.91 with 15.79 idle, Dinyx: 2h 21m
        assert_eq!(format_duration(time_seconds(&[b("iron", 14.91)], "dinyx", 15.79)), "2h 21m");
        // Raw Ice 12.96, Cormack, Levski (+10 %): 3.49 SCU
        assert_eq!(floor_to(yield_scu("raw-ice", 12.96, "cormack", bonus_pct(Some("levski-station"), "raw-ice")), 2), 3.49);
        // Construction Salvage 16, Cormack, Levski (+8 %): 1.81; Rubble 22 (+9 %): 5.03
        assert_eq!(floor_to(yield_scu("construction-salvage", 16.0, "cormack", bonus_pct(Some("levski-station"), "construction-salvage")), 2), 1.81);
        assert_eq!(floor_to(yield_scu("construction-rubble", 22.0, "cormack", bonus_pct(Some("levski-station"), "construction-rubble")), 2), 5.03);
        // floor_to keeps 4.35 at 4.35
        assert_eq!(floor_to(4.35, 2), 4.35);
    }
}
