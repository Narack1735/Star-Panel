//! What your storage can make, and the craft list (craft_list.json in the settings folder): the
//! blueprints you want, how many of each, and what that still takes. The Blueprints view shows both.
//!
//! One craft takes a material at one quality, so two small piles of different quality aren't one
//! big one. Everything is crafted in one place: what's elsewhere has to be brought there.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::crafting::{self as cr, Recipe};
use crate::storage::{self as st, Stack};

/// What one craft takes of a material, all its slots together.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub material: String,
    pub amount: f64,
    pub min: u32, // the lowest quality that will do
}

/// A recipe's materials. `quality`: the lowest you want where it changes the item (0: any).
pub fn needs(r: &Recipe, quality: u32) -> Vec<Need> {
    let mut out: Vec<Need> = Vec::new();
    for s in &r.slots {
        let Some((mat, amount, _)) = s.options.first() else { continue };
        let min = match st::qualities(mat) {
            None => st::NO_QUALITY,
            Some(_) if cr::any_quality(r, mat) => s.min,
            Some(_) => s.min.max(quality),
        };
        match out.iter_mut().find(|n| &n.material == mat) {
            Some(n) => (n.amount, n.min) = (n.amount + amount, n.min.max(min)),
            None => out.push(Need { material: mat.clone(), amount: *amount, min }),
        }
    }
    out
}

fn times(needs: &[Need], n: u32) -> Vec<Need> {
    needs.iter().map(|x| Need { amount: x.amount * n as f64, ..x.clone() }).collect()
}

/// Where something can be crafted, and what has to be brought there first (nothing: it's all there).
#[derive(Clone, Debug, PartialEq)]
pub struct Can {
    pub place: String,
    pub bring: Vec<Stack>, // place: where it is now
}

/// The qualities of a material that will do, lowest first, with how much there is of each everywhere.
fn piles(stacks: &[Stack], n: &Need) -> Vec<(u32, f64)> {
    let mut out: std::collections::BTreeMap<u32, f64> = Default::default();
    for s in stacks.iter().filter(|s| s.material == n.material && s.quality >= n.min) {
        *out.entry(s.quality).or_default() += s.amount;
    }
    out.into_iter().collect()
}

fn at(stacks: &[Stack], n: &Need, q: u32, place: &str) -> f64 {
    stacks.iter().filter(|s| s.material == n.material && s.quality == q && s.place == place).map(|s| s.amount).sum()
}

/// Where these can be crafted with the least to bring; `last` if it's as good. None: too little.
pub fn can(needs: &[Need], stacks: &[Stack], last: &str) -> Option<Can> {
    if needs.is_empty() || needs.iter().any(|n| !piles(stacks, n).iter().any(|p| st::enough(p.1, n.amount))) {
        return None;
    }
    let places: std::collections::BTreeSet<&str> = stacks.iter().filter(|s| needs.iter().any(|n| n.material == s.material)).map(|s| s.place.as_str()).collect();
    let mut best: Option<((usize, bool), Can)> = None;
    for place in places {
        let mut bring = Vec::new();
        for n in needs {
            // the quality there's most of here already: the least to bring
            let (q, here) = piles(stacks, n).into_iter().filter(|p| st::enough(p.1, n.amount)).map(|(q, _)| (q, at(stacks, n, q, place))).fold((0, -1.0), |a, b| if b.1 > a.1 { b } else { a });
            let mut left = n.amount - here;
            if st::enough(here, n.amount) {
                continue;
            }
            let mut other: Vec<&Stack> = stacks.iter().filter(|s| s.material == n.material && s.quality == q && s.place != place).collect();
            // (the smallest that's enough; then the most first: as few places to go to as can be)
            other.sort_by(|a, b| {
                let k = |s: &Stack| if st::enough(s.amount, left) { (0, s.amount) } else { (1, -s.amount) };
                k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal)
            });
            for s in other {
                if st::enough(0.0, left) {
                    break;
                }
                let part = s.amount.min(left);
                left -= part;
                bring.push(Stack { amount: part, ..s.clone() });
            }
        }
        // nothing can be brought to a place that isn't set
        if place.is_empty() && !bring.is_empty() {
            continue;
        }
        let rank = (bring.len(), place != last);
        if best.as_ref().is_none_or(|b| rank < b.0) {
            best = Some((rank, Can { place: place.into(), bring }));
        }
    }
    best.map(|b| b.1)
}

impl Can {
    pub fn ready(&self) -> bool {
        self.bring.is_empty()
    }

    /// "Ready at Lorville" / "At Lorville, if you bring 0.4 SCU of Iron from HUR-L3"
    pub fn text(&self) -> String {
        if self.ready() {
            return if self.place.is_empty() { "Ready, no location set".into() } else { format!("Ready at {}", self.place) };
        }
        let mut from: Vec<(&str, Vec<String>)> = Vec::new();
        for b in &self.bring {
            let what = format!("{} of {}", st::amount_text(&b.material, b.amount), b.material);
            match from.iter_mut().find(|f| f.0 == b.place) {
                Some(f) => f.1.push(what),
                None => from.push((&b.place, vec![what])),
            }
        }
        let parts: Vec<String> = from.into_iter().map(|(p, w)| format!("{} {}", w.join(" and "), if p.is_empty() { "(no location set)".into() } else { format!("from {p}") })).collect();
        format!("At {}, if you bring {}", self.place, parts.join(", and "))
    }
}

/// The one material that keeps something from being crafted.
#[derive(Clone, Debug, PartialEq)]
pub struct Almost {
    pub need: Need,
    /// the most you have at one quality that will do: that quality, and what's still to get at it
    pub more: Option<(u32, f64)>,
}

/// What's missing if it's exactly one material; None if it's nothing, or more than one.
pub fn almost(needs: &[Need], stacks: &[Stack]) -> Option<Almost> {
    let mut short = needs.iter().filter(|n| !piles(stacks, n).iter().any(|p| st::enough(p.1, n.amount)));
    let n = short.next()?;
    if short.next().is_some() {
        return None;
    }
    let top = piles(stacks, n).into_iter().filter(|p| !st::enough(0.0, p.1)).max_by(|a, b| a.1.total_cmp(&b.1));
    Some(Almost { need: Need { amount: tidy(n.amount), ..n.clone() }, more: top.map(|(q, v)| (q, tidy(n.amount - v))) })
}

/// ", quality 800 or better"; nothing if any will do.
pub fn from_quality(material: &str, min: u32) -> String {
    match st::qualities(material) {
        Some(r) if min > *r.start() => format!(", quality {min} or better"),
        _ => String::new(),
    }
}

impl Almost {
    /// "Needs 0.2 SCU of Iron, quality 800 or better" / "Needs 0.05 SCU more Iron of quality 900, or 0.2 SCU of another"
    pub fn text(&self) -> String {
        let n = &self.need;
        let amount = |v: f64| st::amount_text(&n.material, v);
        let from = from_quality(&n.material, n.min);
        match self.more {
            None => format!("Needs {} of {}{from}", amount(n.amount), n.material),
            Some((st::NO_QUALITY, v)) => format!("Needs {} more of {}", amount(v), n.material),
            Some((q, v)) => format!("Needs {} more of {} at quality {q}, or {} at another{from}", amount(v), n.material, amount(n.amount)),
        }
    }
}

// ---------------------------------------------------------------- the list

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String, // kept in case a patch drops the blueprint
    pub count: u32,
    /// the lowest quality wanted where quality changes the item; 0: any
    #[serde(default)]
    pub quality: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct List {
    #[serde(default)]
    pub items: Vec<Entry>,
}

pub const MOST: u32 = 999;

impl List {
    pub fn count(&self, id: &str) -> u32 {
        self.items.iter().find(|e| e.id == id).map_or(0, |e| e.count)
    }

    pub fn add(&mut self, id: &str, name: &str, n: u32) {
        match self.items.iter_mut().find(|e| e.id == id) {
            Some(e) => e.count = (e.count + n).min(MOST),
            None => self.items.push(Entry { id: id.into(), name: name.into(), count: n.clamp(1, MOST), quality: 0 }),
        }
    }

    /// n of these are made: off the list, and the entry with them when that's all. What was there and
    /// where, for `put_back`.
    pub fn made(&mut self, id: &str, n: u32) -> Option<(usize, Entry)> {
        let i = self.items.iter().position(|e| e.id == id)?;
        let was = self.items[i].clone();
        if was.count <= n {
            self.items.remove(i);
        } else {
            self.items[i].count -= n;
        }
        Some((i, was))
    }

    pub fn put_back(&mut self, (i, was): (usize, Entry)) {
        match self.items.iter_mut().find(|e| e.id == was.id) {
            Some(e) => *e = was,
            None => self.items.insert(i.min(self.items.len()), was),
        }
    }
}

/// The list and the file it's kept in. A file that can't be read is never written over.
pub struct Book {
    pub list: List,
    file: Option<PathBuf>, // None: demo or a test, nothing is saved
}

impl Book {
    pub fn open() -> Book {
        if std::env::var_os("SC_NETMON_DEMO").is_some() || cfg!(test) {
            return Book { list: List::default(), file: None };
        }
        Book::at(&crate::dirs::config().join("craft_list.json"))
    }

    fn at(file: &Path) -> Book {
        let list = st::read_json(file).unwrap_or_else(|e| {
            eprintln!("craft list: {e}");
            List::default()
        });
        Book { list, file: Some(file.into()) }
    }

    /// Read the file again, change it, write it.
    pub fn change<R>(&mut self, f: impl FnOnce(&mut List) -> R) -> Result<R, String> {
        let mut l: List = match &self.file {
            Some(p) => st::read_json(p)?,
            None => self.list.clone(),
        };
        let r = f(&mut l);
        if let Some(p) = &self.file {
            let text = serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?;
            crate::dirs::save(p, text).map_err(|e| format!("Can't save {}: {e}", p.display()))?;
        }
        self.list = l;
        Ok(r)
    }
}

// ---------------------------------------------------------------- what it takes

/// One entry of the list: where it can be made with what the ones above it leave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub ready: u32,           // how many can be made in one place now
    pub can: Option<Can>,     // for that many; or for all of them (else one) once something is brought
    pub short: Vec<String>,   // materials there's too little of for all of them
}

/// One material, everything on the list together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Total {
    pub material: String,
    pub need: f64,
    pub wikelo: f64, // the part of it that's for Wikelo's trades
    pub held: f64,   // in storage, of a quality that will do for something here
    pub low: f64,    // in storage, but of too low a quality for all of it
    pub short: f64,  // the least to get
    /// qualities it has to match for `short` to be enough, and what to get if it doesn't
    pub top_up: Vec<u32>,
    pub fresh: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub rows: Vec<Row>,
    pub totals: Vec<Total>,
}

fn tidy(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// Takes this much of one quality, from `place` first.
fn use_up(left: &mut [Stack], material: &str, q: u32, mut amount: f64, place: &str) {
    for here in [true, false] {
        for s in left.iter_mut().filter(|s| s.material == material && s.quality == q && (s.place == place) == here) {
            let part = s.amount.min(amount);
            s.amount = tidy(s.amount - part);
            amount -= part;
        }
    }
}

/// Goes down the list: each entry gets its materials before the ones under it, the lowest quality that
/// will do, so the best is kept. Then Wikelo's trades (`wanted`: material, amount), which take any.
pub fn plan(list: &List, wanted: &[(String, f64)], stacks: &[Stack]) -> Plan {
    let mut left: Vec<Stack> = stacks.to_vec();
    let mut out = Plan::default();
    let mut lowest: std::collections::HashMap<String, u32> = Default::default();
    // (material, amount, lowest quality) of each craft nothing is left for
    let mut open: Vec<Need> = Vec::new();
    fn total<'a>(t: &'a mut Vec<Total>, m: &str) -> &'a mut Total {
        let i = t.iter().position(|t| t.material == m).unwrap_or_else(|| {
            t.push(Total { material: m.into(), ..Default::default() });
            t.len() - 1
        });
        &mut t[i]
    }
    for e in &list.items {
        let needs = cr::recipe(&e.id).map(|r| needs(r, e.quality)).unwrap_or_default();
        let mut row = Row::default();
        // how many can be made in one place now
        let (mut lo, mut hi) = (0, e.count);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if can(&times(&needs, mid), &left, "").is_some_and(|c| c.ready()) { lo = mid } else { hi = mid - 1 }
        }
        row.ready = lo;
        row.can = if lo > 0 { can(&times(&needs, lo), &left, "") } else { can(&times(&needs, e.count), &left, "").or_else(|| can(&needs, &left, "")) };
        let place = row.can.as_ref().map(|c| c.place.clone()).unwrap_or_default();
        for n in &needs {
            total(&mut out.totals, &n.material).need += n.amount * e.count as f64;
            lowest.entry(n.material.clone()).and_modify(|q| *q = n.min.min(*q)).or_insert(n.min);
            for k in 0..e.count {
                let fit: Vec<u32> = piles(&left, n).into_iter().filter(|p| st::enough(p.1, n.amount)).map(|p| p.0).collect();
                let Some(q) = fit.iter().copied().find(|q| st::enough(at(&left, n, *q, &place), n.amount)).or(fit.first().copied()) else {
                    row.short.push(n.material.clone());
                    open.extend((k..e.count).map(|_| n.clone()));
                    break;
                };
                use_up(&mut left, &n.material, q, n.amount, &place);
            }
        }
        out.rows.push(row);
    }
    // what's left over still helps: the rest of a craft's material has to be the same quality
    for n in &open {
        let top = piles(&left, n).into_iter().filter(|p| !st::enough(0.0, p.1)).max_by(|a, b| a.1.total_cmp(&b.1));
        let t = total(&mut out.totals, &n.material);
        t.fresh += n.amount;
        t.short += n.amount - top.map_or(0.0, |p| p.1);
        if let Some((q, v)) = top {
            if q != st::NO_QUALITY && !t.top_up.contains(&q) {
                t.top_up.push(q);
            }
            use_up(&mut left, &n.material, q, v, "");
        }
    }
    for (m, v) in wanted {
        lowest.insert(m.clone(), 0);
        let mut need = *v;
        let mut mine: Vec<&mut Stack> = left.iter_mut().filter(|s| &s.material == m).collect();
        mine.sort_by_key(|s| s.quality);
        for s in mine {
            let part = s.amount.min(need);
            s.amount = tidy(s.amount - part);
            need -= part;
        }
        let t = total(&mut out.totals, m);
        t.need += v;
        t.wikelo += v;
        t.short += need;
        t.fresh += need;
    }
    for t in &mut out.totals {
        for s in stacks.iter().filter(|s| s.material == t.material) {
            *if s.quality >= lowest[&t.material] { &mut t.held } else { &mut t.low } += s.amount;
        }
        for v in [&mut t.need, &mut t.wikelo, &mut t.held, &mut t.low, &mut t.short, &mut t.fresh] {
            *v = tidy(*v);
        }
        if st::enough(0.0, t.short) {
            t.short = 0.0;
        }
        t.top_up.sort();
    }
    // what's short first, then by name
    out.totals.sort_by(|a, b| (a.short == 0.0).cmp(&(b.short == 0.0)).then(a.material.cmp(&b.material)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELUGE: &str = "69b3ab1d-034c-4432-b8fb-099f19a3680d"; // 0.2 Iron, 0.1 Copper, both 800+, quality changes nothing

    fn s(m: &str, q: u32, v: f64, p: &str) -> Stack {
        st::stack(m, q, v).at(p)
    }

    fn deluge() -> Vec<Need> {
        needs(cr::recipe(DELUGE).unwrap(), 0)
    }

    #[test]
    fn where_it_can_be_made_and_what_to_bring() {
        let n = deluge();
        assert_eq!(n.iter().map(|n| (n.material.as_str(), n.min)).collect::<Vec<_>>(), [("Iron", 800), ("Copper", 800)]);
        let text = |stacks: &[Stack]| can(&n, stacks, "").map(|c| c.text());
        assert_eq!(text(&[s("Iron", 900, 1.0, "Lorville"), s("Copper", 800, 1.0, "Lorville")]).unwrap(), "Ready at Lorville");
        assert_eq!(text(&[s("Iron", 900, 1.0, ""), s("Copper", 800, 1.0, "")]).unwrap(), "Ready, no location set");
        // a pile that's too low, or two halves of different quality, don't count
        assert_eq!(text(&[s("Iron", 799, 1.0, "Lorville"), s("Copper", 800, 1.0, "Lorville")]), None);
        assert_eq!(text(&[s("Iron", 810, 0.1, "Lorville"), s("Iron", 820, 0.1, "Lorville"), s("Copper", 800, 1.0, "Lorville")]), None);
        // the same quality in two places does, once it's brought
        assert_eq!(text(&[s("Iron", 810, 0.15, "Lorville"), s("Iron", 810, 0.1, "HUR-L3"), s("Copper", 800, 1.0, "Lorville")]).unwrap(), "At Lorville, if you bring 0.05 SCU of Iron from HUR-L3");
        // nothing is ever brought to "no location"
        assert_eq!(text(&[s("Iron", 810, 1.0, ""), s("Copper", 800, 1.0, "Lorville")]).unwrap(), "At Lorville, if you bring 0.2 SCU of Iron (no location set)");
        // two as good: the last one used
        let two = [s("Iron", 900, 1.0, "Lorville"), s("Copper", 800, 1.0, "Lorville"), s("Iron", 900, 1.0, "Orison"), s("Copper", 800, 1.0, "Orison")];
        assert_eq!(can(&n, &two, "Orison").unwrap().place, "Orison");
    }

    #[test]
    fn almost_there_is_exactly_one_material_short() {
        let n = deluge();
        let text = |stacks: &[Stack]| almost(&n, stacks).map(|a| a.text());
        let copper = s("Copper", 800, 1.0, "Lorville");
        assert_eq!(text(&[]), None, "two short");
        assert_eq!(text(&[s("Iron", 900, 1.0, ""), copper.clone()]), None, "nothing short");
        assert_eq!(text(&[copper.clone()]).unwrap(), "Needs 0.2 SCU of Iron, quality 800 or better");
        // too low a quality is no help
        assert_eq!(text(&[copper.clone(), s("Iron", 700, 5.0, "")]).unwrap(), "Needs 0.2 SCU of Iron, quality 800 or better");
        // the biggest pile is topped up, wherever its parts are
        let some = [copper, s("Iron", 950, 0.1, "Orison"), s("Iron", 900, 0.08, "Orison"), s("Iron", 900, 0.07, "Lorville")];
        assert_eq!(text(&some).unwrap(), "Needs 0.05 SCU more of Iron at quality 900, or 0.2 SCU at another, quality 800 or better");
    }

    #[test]
    fn the_list_adds_up_what_is_short() {
        let mut l = List::default();
        l.add(DELUGE, "Deluge", 3);
        let find = |p: &Plan, m: &str| p.totals.iter().find(|t| t.material == m).unwrap().clone();
        // 0.6 Iron needed: 0.5 at one quality makes two, and 0.1 is left towards the third
        let p = plan(&l, &[], &[s("Iron", 900, 0.5, "Lorville"), s("Iron", 700, 9.0, "Lorville"), s("Copper", 800, 1.0, "Lorville")]);
        let i = find(&p, "Iron");
        assert_eq!((i.need, i.held, i.low, i.short, i.top_up.clone(), i.fresh), (0.6, 0.5, 9.0, 0.1, vec![900], 0.2));
        assert_eq!(find(&p, "Copper").short, 0.0);
        assert_eq!((p.rows[0].ready, p.rows[0].short.clone()), (2, vec!["Iron".to_string()]));
        assert_eq!(p.totals[0].material, "Iron", "what's short comes first");
        // nothing at all
        let i = find(&plan(&l, &[], &[]), "Iron");
        assert_eq!((i.short, i.fresh, i.top_up.len()), (0.6, 0.6, 0));
    }

    #[test]
    fn one_pile_is_never_promised_twice() {
        let mut l = List::default();
        l.add(DELUGE, "Deluge", 1);
        l.items.push(Entry { id: DELUGE.into(), name: "Another".into(), count: 1, quality: 0 });
        let stacks = [s("Iron", 900, 0.3, "Lorville"), s("Copper", 800, 1.0, "Lorville")];
        let p = plan(&l, &[("Iron".into(), 0.5)], &stacks);
        assert_eq!(p.rows.iter().map(|r| r.ready).collect::<Vec<_>>(), [1, 0], "the first gets it");
        // 0.4 for the crafts and 0.5 for Wikelo, 0.3 there
        let i = p.totals.iter().find(|t| t.material == "Iron").unwrap();
        assert_eq!((i.need, i.wikelo, i.short), (0.9, 0.5, 0.6));
        // Wikelo takes any quality
        let p = plan(&List::default(), &[("Iron".into(), 0.5)], &[s("Iron", 300, 0.3, ""), s("Iron", 900, 0.3, "")]);
        assert_eq!((p.totals[0].short, p.totals[0].held), (0.0, 0.6));
    }

    #[test]
    fn a_wanted_quality_only_counts_where_it_changes_the_item() {
        let b = crate::blueprints::catalog().iter().find(|b| b.name == "P4-AR Rifle").unwrap();
        assert!(needs(cr::recipe(&b.id).unwrap(), 700).iter().any(|n| n.min == 700));
        assert!(needs(cr::recipe(DELUGE).unwrap(), 900).iter().all(|n| n.min == 800));
    }

    #[test]
    fn made_ones_come_off_and_go_back_where_they_were() {
        let mut l = List::default();
        l.add("a", "A", 1);
        l.add("b", "B", 3);
        l.add("b", "B", 1);
        let was = l.clone();
        let a = l.made("a", 1).unwrap();
        assert_eq!((l.count("a"), l.count("b")), (0, 4));
        l.put_back(a);
        assert_eq!(l, was);
        let b = l.made("b", 3).unwrap();
        assert_eq!(l.count("b"), 1);
        l.put_back(b);
        assert_eq!(l, was);
        assert!(l.made("c", 1).is_none());
    }

    #[test]
    fn the_file_is_kept_and_a_broken_one_too() {
        let f = std::env::temp_dir().join(format!("star-panel-craft-list-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&f);
        Book::at(&f).change(|l| l.add(DELUGE, "Deluge", 2)).unwrap();
        assert_eq!(Book::at(&f).list.count(DELUGE), 2);
        std::fs::write(&f, "{broken").unwrap();
        assert!(Book::at(&f).change(|l| l.add(DELUGE, "Deluge", 2)).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{broken");
        let _ = std::fs::remove_file(&f);
    }
}
