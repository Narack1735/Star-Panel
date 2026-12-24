//! What the tracked contract pays: the game's telemetry sends its title and giver but no
//! rewards, so the title is matched against the game data (data/contracts.json: every releasable
//! contract's pay and reputation; data/missions.json: the ones that reward blueprints).
//!
//! Titles in the data carry runtime tokens ("Neutralize UEE Threat: [TARGET NAME]"), which match
//! any text. Tags players add to titles ("[BP]", "[BP]*") are dropped first: they aren't the
//! game's, and they aren't trusted to say anything about blueprints.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;

use crate::blueprints::{self as bp, RepGain};

#[derive(Deserialize, Clone)]
pub struct Contract {
    pub title: String,
    pub contractor: String,
    pub reward_min: Option<i64>,
    pub reward_max: Option<i64>,
    /// pays by the hauling route (worked out by the game when offered)
    pub route: bool,
    #[serde(default)]
    pub reputation: Vec<RepGain>,
}

#[derive(Deserialize)]
struct Data {
    contracts: Vec<Contract>,
}

pub fn contracts() -> &'static [Contract] {
    static D: OnceLock<Vec<Contract>> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str::<Data>(crate::datapack::text("contracts.json", crate::built_in!("contracts.json"))).map(|d| d.contracts).unwrap_or_default())
}

/// What a tracked contract is known to give.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rewards {
    /// lowest and highest aUEC (one number when they're the same)
    pub pay: Option<(i64, i64)>,
    pub route: bool,
    /// faction, lowest, highest
    pub reputation: Vec<(String, i64, i64)>,
    /// blueprint pools ("folder/pool") and their chance, best chance kept
    pub pools: Vec<(String, f64)>,
    /// the blueprint missions it matched (indexes into blueprints::missions())
    pub missions: Vec<usize>,
}

/// A title as compared: lower case, spaces collapsed, and what isn't the game's taken out:
/// a language pack's markup ("<EM3>DIRECT</EM3>" keeps "direct") and its notes after a tag
/// ("<EM4>[100 Rep]", "<EM4>[BP]"), and "[BP]" / "[BP]*" however it got there.
pub fn clean_title(t: &str) -> String {
    let s = t.to_lowercase();
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let em = tail.find('>').filter(|&c| {
            let inner = tail[1..c].trim_start_matches('/');
            inner.len() > 2 && inner.starts_with("em") && inner[2..].bytes().all(|b| b.is_ascii_digit())
        });
        let Some(c) = em else {
            out.push('<');
            rest = &tail[1..];
            continue;
        };
        let opening = !tail[1..].starts_with('/');
        rest = &tail[c + 1..];
        let after = rest.trim_start();
        if opening && after.starts_with('[') {
            if let Some(e) = after.find(']') {
                rest = after[e + 1..].strip_prefix('*').unwrap_or(&after[e + 1..]);
            }
        }
        out.push(' ');
    }
    out.push_str(rest);
    let s = out.replace("[bp]*", " ").replace("[bp]", " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A title as the game shows it: a language pack's markup ("<EM4>", "</EM3>") taken out, its
/// text kept.
pub fn shown_title(t: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let em = tail.find('>').filter(|&c| {
            let inner = tail[1..c].trim_start_matches('/');
            inner.len() > 2 && inner[..2].eq_ignore_ascii_case("em") && inner[2..].bytes().all(|b| b.is_ascii_digit())
        });
        match em {
            Some(c) => {
                out.push(' ');
                rest = &tail[c + 1..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a live title fits a data title.
struct Fit {
    /// fixed characters matched: more is a closer match
    fixed: usize,
    /// what each [TOKEN] stood for: ("rank", "senior")
    caps: Vec<(String, String)>,
}

/// Does a live title fit a data title, whose [TOKENS] stand for any text (at least one
/// character)? Both already cleaned.
fn fits(template: &str, title: &str) -> Option<Fit> {
    // fixed pieces between the tokens, and the tokens' names
    let (mut lits, mut names): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    let mut rest = template;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']') else { break };
        lits.push(&rest[..open]);
        names.push(&rest[open + 1..open + close]);
        rest = &rest[open + close + 1..];
    }
    lits.push(rest);
    let fixed: usize = lits.iter().map(|l| l.len()).sum();
    if lits.iter().all(|l| l.trim().is_empty()) {
        return None; // "[TITLE]": all tokens, fits anything
    }
    if lits.len() == 1 {
        return (template == title).then_some(Fit { fixed, caps: Vec::new() });
    }
    let (first, last) = (lits[0], lits[lits.len() - 1]);
    if !title.starts_with(first) || !title.ends_with(last) || title.len() < fixed + lits.len() - 1 {
        return None;
    }
    let mut caps = Vec::new();
    let mut pos = first.len();
    for (k, mid) in lits[1..lits.len() - 1].iter().enumerate() {
        // a token takes at least one character before the next fixed piece
        let from = title.char_indices().map(|(k, _)| k).find(|&k| k > pos)?;
        let at = title[from..].find(mid)? + from;
        caps.push((names[k].to_string(), title[pos..at].trim().to_string()));
        pos = at + mid.len();
    }
    let end = title.len() - last.len();
    if end <= pos {
        return None;
    }
    caps.push((names[names.len() - 1].to_string(), title[pos..end].trim().to_string()));
    Some(Fit { fixed, caps })
}

/// Does the game's giver name stand for this contractor? ("Covalex" in the data is "Covalex
/// Independent Contractors" in the game, and the other way round.)
fn same_giver(contractor: &str, giver: &str) -> bool {
    let (c, g) = (contractor.trim().to_lowercase(), giver.trim().to_lowercase());
    !c.is_empty() && !g.is_empty() && !c.starts_with('~') && (c == g || g.starts_with(&c) || c.starts_with(&g))
}

/// The entries a (cleaned) title fits best: the giver's own if any, then the closest fit (most
/// fixed characters); several when they're equally good. `ok` can turn a fit down.
fn best<T>(items: &[T], title: &str, giver: &str, part: impl Fn(&T) -> (&str, &str), ok: impl Fn(&T, &Fit) -> bool) -> Vec<usize> {
    let fit: Vec<(usize, usize, bool)> = items
        .iter()
        .enumerate()
        .filter_map(|(k, x)| {
            let (ti, co) = part(x);
            fits(&clean_title(ti), title).filter(|f| ok(x, f)).map(|f| (k, f.fixed, same_giver(co, giver)))
        })
        .collect();
    let own = fit.iter().any(|f| f.2);
    let fit: Vec<_> = fit.into_iter().filter(|f| f.2 || !own).collect();
    let top = fit.iter().map(|f| f.1).max();
    fit.into_iter().filter(|f| Some(f.1) == top).map(|f| f.0).collect()
}

/// A mission split by rank ("Master (Covalex)") is the one only when the title's [RANK] is that
/// rank: Covalex hauls give a blueprint at Master, not at every rank.
fn rank_is(m: &bp::Mission, rank: &str) -> bool {
    m.ranks.first().is_none_or(|want| want.split(" (").next().unwrap_or("").trim().eq_ignore_ascii_case(rank))
}

fn rank_ok(m: &bp::Mission, f: &Fit) -> bool {
    f.caps.iter().find(|c| c.0 == "rank").is_none_or(|c| rank_is(m, &c.1))
}

/// A language pack's own hauling title: "Experienced | DIRECT Large Haul | Baijini Point > Everus
/// Harbor" for the game's "[RANK] Rank - Direct [GRADE] Cargo Haul". The giver says whose.
fn pack_haul(title: &str, giver: &str) -> Option<(Vec<usize>, Vec<usize>)> {
    let parts: Vec<&str> = title.split(" | ").collect();
    let (rank, what) = (parts.first()?.trim(), parts.get(1)?.trim());
    if !what.ends_with(" haul") || rank.contains(' ') {
        return None;
    }
    let direct = what.starts_with("direct ");
    let like = |t: &str, co: &str| {
        let t = clean_title(t);
        t.contains("[rank]") && t.contains("[grade]") && t.contains("direct") == direct && same_giver(co, giver)
    };
    let cs: Vec<usize> = contracts().iter().enumerate().filter(|(_, c)| like(&c.title, &c.contractor)).map(|(k, _)| k).collect();
    let ms: Vec<usize> = bp::missions().iter().enumerate().filter(|(_, m)| like(&m.title, &m.contractor) && rank_is(m, rank)).map(|(k, _)| k).collect();
    (!cs.is_empty()).then_some((cs, ms))
}

fn widen(r: &mut Option<(i64, i64)>, lo: Option<i64>, hi: Option<i64>) {
    if let (Some(lo), Some(hi)) = (lo, hi) {
        *r = Some(r.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
    }
}

fn widen_rep(v: &mut Vec<(String, i64, i64)>, g: &RepGain) {
    match v.iter_mut().find(|r| r.0 == g.faction) {
        Some(r) => (r.1, r.2) = (r.1.min(g.min), r.2.max(g.max)),
        None => v.push((g.faction.clone(), g.min, g.max)),
    }
}

/// Which contracts and blueprint missions a title stands for: the whole title, then the part
/// before " | " (packs add the route), then a pack's hauling title.
fn matches(title: &str, giver: &str) -> Option<(Vec<usize>, Vec<usize>)> {
    let t = clean_title(title);
    let mut tries = vec![t.clone()];
    if let Some((head, _)) = t.split_once(" | ") {
        tries.push(head.trim().to_string());
    }
    for x in &tries {
        let cs = best(contracts(), x, giver, |c| (&c.title, &c.contractor), |_, _| true);
        let ms = best(bp::missions(), x, giver, |m| (&m.title, &m.contractor), rank_ok);
        if !cs.is_empty() || !ms.is_empty() {
            return Some((cs, ms));
        }
    }
    pack_haul(&t, giver)
}

fn look_up(title: &str, giver: &str) -> Option<Rewards> {
    let (cs, ms) = matches(title, giver)?;
    let mut r = Rewards::default();
    for &k in &cs {
        let c = &contracts()[k];
        widen(&mut r.pay, c.reward_min, c.reward_max);
        r.route |= c.route;
        c.reputation.iter().for_each(|g| widen_rep(&mut r.reputation, g));
    }
    for &k in &ms {
        let m = &bp::missions()[k];
        if cs.is_empty() {
            widen(&mut r.pay, m.reward_min, m.reward_max);
            r.route |= m.route;
            m.reputation.iter().for_each(|g| widen_rep(&mut r.reputation, g));
        }
        for p in &m.pools {
            match r.pools.iter_mut().find(|q| q.0 == p.pool) {
                Some(q) => q.1 = q.1.max(p.chance),
                None => r.pools.push((p.pool.clone(), p.chance)),
            }
        }
    }
    r.missions = ms;
    Some(r)
}

/// The tracked contract's rewards (None: not in the game data, such as some event contracts).
/// Kept per title, so the card doesn't search every frame.
pub fn rewards(title: &str, giver: &str) -> Option<Rewards> {
    static SEEN: OnceLock<Mutex<HashMap<(String, String), Option<Rewards>>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(Default::default).lock().unwrap();
    seen.entry((title.to_string(), giver.to_string())).or_insert_with(|| look_up(title, giver)).clone()
}

/// "1 of 10, always" / "1 of 10, 40 %": what one pool gives.
pub fn pool_text(pool: &str, chance: f64) -> String {
    let n = bp::pool_members(pool).len();
    let odds = if chance >= 0.999 { "always".to_string() } else { format!("{:.0} %", chance * 100.0) };
    format!("1 of {n}, {odds}")
}

/// Every blueprint the pools can give, each once, in pool order.
pub fn pool_blueprints(pools: &[(String, f64)]) -> Vec<&'static bp::Bp> {
    let mut seen = std::collections::HashSet::new();
    pools.iter().flat_map(|(p, _)| bp::pool_members(p)).filter(|b| seen.insert(b.id.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_tags_are_dropped_from_titles() {
        assert_eq!(clean_title("[BP]* Neutralize  UEE Threat: Agnolo Canton"), "neutralize uee threat: agnolo canton");
        assert_eq!(clean_title("Courier Run [BP]"), "courier run");
        assert_eq!(clean_title("Courier Run [bp]*"), "courier run");
        // a language pack's markup and notes
        assert_eq!(clean_title("Defend InterSec Operative <EM4>[100 Rep]"), "defend intersec operative");
        assert_eq!(clean_title("Junior | <EM3>DIRECT</EM3> Medium Haul | Port Tressler > NB Int. Spaceport <EM4>[BP]"), "junior | direct medium haul | port tressler > nb int. spaceport");
        assert_eq!(clean_title("A <b> B"), "a <b> b");
        assert_eq!(shown_title("Junior | <EM3>DIRECT</EM3> Medium Haul <EM4>[BP]"), "Junior | DIRECT Medium Haul [BP]");
    }

    #[test]
    fn tokens_match_any_text() {
        let t = clean_title("Neutralize UEE Threat: [TARGET NAME]");
        assert!(fits(&t, "neutralize uee threat: agnolo canton").is_some());
        assert!(fits(&t, "neutralize uee threat: ").is_none(), "a token needs some text");
        assert!(fits(&t, "neutralize vanduul target").is_none());
        let t = clean_title("RSI Disc. Month: Refuel Request ([SHIP])");
        assert!(fits(&t, "rsi disc. month: refuel request (cutlass black)").is_some());
        assert!(fits(&t, "rsi disc. month: urgent refuel request (cutlass black)").is_none());
        let t = clean_title("Claim #[CLAIM NUMBER]: [SHIP] Salvage Rights");
        assert!(fits(&t, "claim #4471: hull a salvage rights").is_some());
        assert!(fits(&t, "claim #4471: salvage rights").is_none());
        assert_eq!(fits("courier run", "courier run").map(|f| f.fixed), Some(11));
        assert!(fits("[title]", "anything at all").is_none());
    }

    #[test]
    fn a_blueprint_mission_gets_its_pay_reputation_and_pool() {
        let r = rewards("Neutralize UEE Threat: Agnolo Canton", "InterSec Defense Solutions").expect("in the data");
        assert_eq!(r.pay, Some((126_750, 126_750)));
        assert_eq!(r.reputation, vec![("InterSec Defense Solutions".to_string(), 150, 150)]);
        assert!(!r.pools.is_empty() && !r.missions.is_empty());
        assert!(!pool_blueprints(&r.pools).is_empty());
        // a [BP] someone typed changes nothing
        assert_eq!(rewards("[BP] Neutralize UEE Threat: Agnolo Canton", "InterSec Defense Solutions"), Some(r));
    }

    #[test]
    fn an_event_contract_without_blueprints_still_has_its_pay() {
        let r = rewards("RSI Disc. Month: Procure Refined Iron", "Shubin Interstellar").expect("in the data");
        assert_eq!(r.pay, Some((85_500, 85_500)));
        assert!(r.pools.is_empty() && r.missions.is_empty());
        let haul = rewards("RSI Disc. Month: Ling Small Haul", "Ling Family Hauling").expect("in the data");
        assert!(haul.route && haul.pay.is_none());
    }

    #[test]
    fn a_pack_haul_title_finds_the_route_pay_and_no_blueprint_below_master() {
        let t = "Experienced | <EM3>DIRECT</EM3> Large Haul | Baijini Point > Everus Harbor <EM4>[BP]";
        let r = rewards(t, "Covalex Independent Contractors").expect("a Covalex haul");
        assert!(r.route);
        assert!(r.pools.is_empty(), "the [BP] is the pack's: Covalex gives one at Master only");
        let m = rewards("Master | <EM3>DIRECT</EM3> Bulk Haul | Levski > Baijini Point <EM4>[BP]", "Covalex Independent Contractors").unwrap();
        assert!(!m.pools.is_empty());
        // the game's own wording, by rank too
        assert!(rewards("Senior Rank - Direct Large Cargo Haul", "Covalex Independent Contractors").unwrap().pools.is_empty());
        assert!(!rewards("Master Rank - Direct Large Cargo Haul", "Covalex Independent Contractors").unwrap().pools.is_empty());
        // a route the pack added after " | "
        assert!(rewards("Cargo Hauling Opportunity with Ling Hauling | HDMS-Thedus > Canard View <EM4>[100 Rep]", "Ling Family Hauling").is_some());
    }

    #[test]
    fn the_giver_settles_a_title_two_contractors_use() {
        let shared: Vec<&Contract> = contracts().iter().filter(|c| c.title.contains("[SHIP] Needs Assistance")).collect();
        let givers: std::collections::BTreeSet<&str> = shared.iter().map(|c| c.contractor.as_str()).collect();
        if let Some(g) = givers.iter().next().filter(|_| givers.len() > 1) {
            let one = shared.iter().find(|c| c.contractor == *g).unwrap();
            let title = one.title.replace("[SHIP]", "Cutlass Black");
            let r = rewards(&title, g).unwrap();
            assert_eq!(r.pay, one.reward_min.zip(one.reward_max));
        }
        assert!(rewards("Something nobody wrote", "Nobody").is_none());
    }
}

