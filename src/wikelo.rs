//! Wikelo's trades (data/wikelo.json, from tools/gen_wikelo.py) and your checklists for them
//! (wikelo.json in the settings folder). Each tracked trade keeps its own count of every item, so
//! nothing is counted for two trades. Materials can come out of Storage (storage.rs): the trade
//! remembers which qualities, and gives them back if you lower the count or stop tracking.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::storage::{self as st, Stack};

#[derive(Deserialize, Clone)]
pub struct Trade {
    pub id: String,
    pub group: String,
    pub name: String,  // what you get
    pub title: String, // what the contract is called in game
    #[serde(default)]
    pub says: String, // Wikelo's own words for it (the contract's description)
    pub needs: Vec<Need>,
    pub gives: Vec<(String, u32)>,
}

/// item, amount, "scu" or "pcs"
#[derive(Deserialize, Clone)]
pub struct Need(pub String, pub f64, pub String);

impl Need {
    pub fn scu(&self) -> bool {
        self.2 == "scu"
    }
}

#[derive(Deserialize)]
struct Data {
    trades: Vec<Trade>,
}

/// Every trade, in menu order (by group, then name).
pub fn trades() -> &'static [Trade] {
    static D: OnceLock<Data> = OnceLock::new();
    &D.get_or_init(|| serde_json::from_str(crate::datapack::text("wikelo.json", crate::built_in!("wikelo.json"))).expect("data/wikelo.json")).trades
}

pub fn trade(id: &str) -> Option<&'static Trade> {
    trades().iter().find(|t| t.id == id)
}

/// Does this text load as Wikelo's trades? (datapack.rs)
pub fn data_ok(t: &str) -> bool {
    serde_json::from_str::<Data>(t).is_ok_and(|d| !d.trades.is_empty() && d.trades.iter().all(|t| !t.needs.is_empty()))
}

// ---------------------------------------------------------------- the checklists

/// What you have of one item, for one trade.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Line {
    pub item: String,
    pub have: f64,
    /// the part of it that came out of Storage
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stored: Vec<Stack>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Tracked {
    pub key: u32,
    pub trade: String, // contract id
    pub name: String,  // kept in case a patch drops the trade
    #[serde(default)]
    pub lines: Vec<Line>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Lists {
    #[serde(default)]
    pub tracked: Vec<Tracked>,
}

fn sum(s: &[Stack]) -> f64 {
    s.iter().map(|s| s.amount).sum()
}

fn tidy(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

impl Tracked {
    pub fn have(&self, item: &str) -> f64 {
        self.lines.iter().find(|l| l.item == item).map(|l| l.have).unwrap_or(0.0)
    }

    pub fn complete(&self, n: &Need) -> bool {
        st::enough(self.have(&n.0), n.1)
    }

    /// Items complete, of how many.
    pub fn progress(&self) -> (usize, usize) {
        let needs = trade(&self.trade).map(|t| t.needs.as_slice()).unwrap_or_default();
        (needs.iter().filter(|n| self.complete(n)).count(), needs.len())
    }

    pub fn ready(&self) -> bool {
        let (done, all) = self.progress();
        all > 0 && done == all
    }

    fn line(&mut self, item: &str) -> &mut Line {
        let at = self.lines.iter().position(|l| l.item == item).unwrap_or_else(|| {
            self.lines.push(Line { item: item.into(), have: 0.0, stored: Vec::new() });
            self.lines.len() - 1
        });
        &mut self.lines[at]
    }

    /// Set a count. What you counted by hand goes first when it's lowered; the rest is what goes
    /// back to Storage.
    fn set(&mut self, n: &Need, v: f64) -> Vec<Stack> {
        let l = self.line(&n.0);
        l.have = tidy(v.clamp(0.0, n.1));
        let mut back = Vec::new();
        let mut over = sum(&l.stored) - l.have;
        while over > 1e-6 {
            let Some(s) = l.stored.last_mut() else { break };
            let part = s.amount.min(over);
            back.push(Stack { amount: tidy(part), ..s.clone() });
            over -= part;
            s.amount = tidy(s.amount - part);
            if s.amount <= 0.0 {
                l.stored.pop();
            }
        }
        back
    }

    /// What Storage can add to an item: the lowest qualities first, since Wikelo takes any.
    pub fn from_storage(&self, n: &Need, stacks: &[Stack]) -> Vec<Stack> {
        let mut missing = n.1 - self.have(&n.0);
        if st::counted(&n.0) == n.scu() {
            return Vec::new(); // measured another way there
        }
        let mut mine: Vec<&Stack> = stacks.iter().filter(|s| s.material == n.0).collect();
        mine.sort_by_key(|s| s.quality);
        let mut out = Vec::new();
        for s in mine {
            if missing <= 1e-6 {
                break;
            }
            let part = s.amount.min(missing);
            missing -= part;
            out.push(Stack { amount: tidy(part), ..s.clone() });
        }
        out
    }

    fn put(&mut self, n: &Need, what: &[Stack]) {
        let l = self.line(&n.0);
        l.have = tidy(l.have + sum(what));
        l.stored.extend_from_slice(what);
    }

    fn all_stored(&self) -> Vec<Stack> {
        self.lines.iter().flat_map(|l| l.stored.clone()).collect()
    }
}

impl Lists {
    fn get(&mut self, key: u32) -> Result<&mut Tracked, String> {
        self.tracked.iter_mut().find(|t| t.key == key).ok_or_else(|| "That trade isn't tracked any more.".into())
    }

    fn track(&mut self, t: &Trade) -> u32 {
        let key = self.tracked.iter().map(|t| t.key).max().unwrap_or(0) + 1;
        self.tracked.push(Tracked { key, trade: t.id.clone(), name: t.name.clone(), lines: Vec::new() });
        key
    }

    /// The name, numbered when a trade is tracked more than once.
    pub fn name(&self, t: &Tracked) -> String {
        let name = trade(&t.trade).map(|t| t.name.as_str()).unwrap_or(&t.name);
        let same: Vec<u32> = self.tracked.iter().filter(|x| x.trade == t.trade).map(|x| x.key).collect();
        match same.iter().position(|k| *k == t.key) {
            Some(i) if same.len() > 1 => format!("{name} #{}", i + 1),
            _ => name.to_string(),
        }
    }

    /// Everything still missing, all trades together: item, have, need, in SCU.
    pub fn missing(&self) -> Vec<(String, f64, f64, bool)> {
        let mut out: std::collections::BTreeMap<(String, bool), (f64, f64)> = Default::default();
        for t in &self.tracked {
            for n in trade(&t.trade).map(|t| t.needs.as_slice()).unwrap_or_default() {
                let e = out.entry((n.0.clone(), n.scu())).or_default();
                e.0 += t.have(&n.0).min(n.1);
                e.1 += n.1;
            }
        }
        out.into_iter().filter(|(_, (h, n))| !st::enough(*h, *n)).map(|((i, scu), (h, n))| (i, tidy(h), tidy(n), scu)).collect()
    }
}

/// The checklists and the file they're kept in. Nothing is written over a file that can't be read.
pub struct Book {
    pub lists: Lists,
    file: Option<PathBuf>, // None: demo or a test, nothing is saved
}

impl Book {
    pub fn open() -> Book {
        if std::env::var_os("SC_NETMON_DEMO").is_some() || cfg!(test) {
            return Book { lists: Lists::default(), file: None };
        }
        Book::at(&crate::dirs::config().join("wikelo.json"))
    }

    fn at(file: &Path) -> Book {
        let lists = st::read_json(file).unwrap_or_else(|e| {
            eprintln!("wikelo: {e}");
            Lists::default()
        });
        Book { lists, file: Some(file.into()) }
    }

    /// Read the file again, change it, write it.
    fn change<R>(&mut self, f: impl FnOnce(&mut Lists) -> Result<R, String>) -> Result<R, String> {
        let mut l: Lists = match &self.file {
            Some(p) => st::read_json(p)?,
            None => self.lists.clone(),
        };
        let r = f(&mut l)?;
        if let Some(p) = &self.file {
            let text = serde_json::to_string_pretty(&l).map_err(|e| e.to_string())?;
            crate::dirs::save(p, text).map_err(|e| format!("Can't save {}: {e}", p.display()))?;
        }
        self.lists = l;
        Ok(r)
    }

    pub fn track(&mut self, t: &Trade) -> Result<u32, String> {
        self.change(|l| Ok(l.track(t)))
    }

    /// Change the lists and hand what comes off them to Storage. Storage first: if the lists then
    /// can't be saved it's taken out again, so nothing is lost or counted twice.
    fn giving_back(&mut self, f: impl FnOnce(&mut Lists) -> Result<Vec<Stack>, String>) -> Result<(), String> {
        let mut given = Vec::new();
        let r = self.change(|l| {
            let back = f(l)?;
            if !back.is_empty() {
                st::add(&back)?;
                given = back;
            }
            Ok(())
        });
        if r.is_err() && !given.is_empty() {
            let _ = st::take(&given);
        }
        r
    }

    pub fn set(&mut self, key: u32, n: &Need, v: f64) -> Result<(), String> {
        self.giving_back(|l| Ok(l.get(key)?.set(n, v)))
    }

    /// Move what Storage has of an item to this trade.
    pub fn use_stored(&mut self, key: u32, n: &Need) -> Result<(), String> {
        let what = self.lists.get(key)?.from_storage(n, &st::stacks());
        if what.is_empty() {
            return Ok(());
        }
        let what = st::take(&what)?;
        self.change(|l| {
            l.get(key)?.put(n, &what);
            Ok(())
        })
        .inspect_err(|_| {
            let _ = st::add(&what);
        })
    }

    /// Stop tracking: what came out of Storage goes back.
    pub fn stop(&mut self, key: u32) -> Result<(), String> {
        self.giving_back(|l| {
            let back = l.get(key)?.all_stored();
            l.tracked.retain(|t| t.key != key);
            Ok(back)
        })
    }

    /// Handed in: its items are gone.
    pub fn turn_in(&mut self, key: u32) -> Result<(), String> {
        self.change(|l| {
            if !l.get(key)?.ready() {
                return Err("Some items are still missing.".into());
            }
            l.tracked.retain(|t| t.key != key);
            Ok(())
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn named(name: &str) -> &'static Trade {
        trades().iter().find(|t| t.name == name).unwrap_or_else(|| panic!("no trade {name}"))
    }

    #[test]
    fn the_trades_are_whole() {
        assert!(trades().len() > 60);
        let ids: std::collections::HashSet<&str> = trades().iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids.len(), trades().len());
        for t in trades() {
            assert!(!t.needs.is_empty() && !t.name.contains("UNINIT") && !t.title.contains("UNINIT"), "{}", t.name);
            for n in &t.needs {
                assert!(n.1 > 0.0 && n.0 != "?" && (n.scu() || (n.2 == "pcs" && n.1.fract() == 0.0)), "{} in {}", n.0, t.name);
                // what Storage also holds is measured the same way in both
                assert!(!st::materials().iter().any(|m| m.0 == n.0 && m.1 == n.scu()), "{}", n.0);
            }
        }
        let g = named("Mirai Guardian Wikelo War Special");
        assert_eq!(g.needs.iter().find(|n| n.0 == "Wikelo Favor").unwrap().1, 20.0);
        // written in both the contract and its template: counted once
        let b = named("Polaris Bit");
        assert_eq!((b.needs.len(), b.needs[0].1, b.needs[0].scu()), (1, 24.0, true));
    }

    #[test]
    fn each_trade_counts_its_own() {
        let mut b = Book { lists: Lists::default(), file: None };
        let t = named("Aopoa Nox Wikelo Special"); // 4 favors
        let (one, two) = (b.track(t).unwrap(), b.track(t).unwrap());
        assert_eq!(b.lists.tracked.iter().map(|t| b.lists.name(t)).collect::<Vec<_>>(), ["Aopoa Nox Wikelo Special #1", "Aopoa Nox Wikelo Special #2"]);
        b.set(one, &t.needs[0], 9.0).unwrap(); // no more than it needs
        assert_eq!(b.lists.tracked.iter().map(|x| x.have("Wikelo Favor")).collect::<Vec<_>>(), [4.0, 0.0]);
        assert_eq!(b.lists.missing(), [("Wikelo Favor".to_string(), 4.0, 8.0, false)]);
        // only a complete one can be handed in, and the other keeps its own count
        assert!(b.turn_in(two).is_err());
        b.set(two, &t.needs[0], 1.0).unwrap();
        b.turn_in(one).unwrap();
        assert_eq!(b.lists.missing(), [("Wikelo Favor".to_string(), 1.0, 4.0, false)]);
        assert_eq!(b.lists.tracked.len(), 1);
    }

    #[test]
    fn storage_gives_and_gets_back_the_same_qualities() {
        // 3 Carinite (Pure) for the F8C; other tests don't use that material
        let t = named("Anvil F8C Lightning Wikelo Sneak Special");
        let n = t.needs.iter().find(|n| n.0 == "Carinite (Pure)").unwrap();
        let held = || [300, 900].map(|q| st::held(&st::stacks(), "Carinite (Pure)", q));
        st::add(&[st::stack("Carinite (Pure)", 900, 2.0), st::stack("Carinite (Pure)", 300, 1.0)]).unwrap();
        let mut b = Book { lists: Lists::default(), file: None };
        let (one, two) = (b.track(t).unwrap(), b.track(t).unwrap());
        b.set(one, n, 1.0).unwrap(); // one counted by hand
        b.use_stored(one, n).unwrap(); // the lowest quality goes first
        assert_eq!((b.lists.tracked[0].have(&n.0), held()), (3.0, [0.0, 1.0]));
        b.use_stored(two, n).unwrap();
        assert_eq!((b.lists.tracked[1].have(&n.0), held()), (1.0, [0.0, 0.0]));
        // lowering: the hand-counted one first, then back to Storage
        b.set(one, n, 2.0).unwrap();
        assert_eq!(held(), [0.0, 0.0]);
        b.set(one, n, 1.0).unwrap();
        assert_eq!(held(), [0.0, 1.0]);
        b.stop(one).unwrap();
        b.stop(two).unwrap();
        assert_eq!(held(), [1.0, 2.0]);
        st::take(&[st::stack("Carinite (Pure)", 900, 2.0), st::stack("Carinite (Pure)", 300, 1.0)]).unwrap();
    }

    #[test]
    fn the_file_is_kept_and_a_broken_one_too() {
        let dir = std::env::temp_dir().join(format!("sp-wikelo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = dir.join("wikelo.json");
        let mut b = Book::at(&f);
        let t = named("Aopoa Nox Wikelo Special");
        let key = b.track(t).unwrap();
        b.set(key, &t.needs[0], 3.0).unwrap();
        assert_eq!(Book::at(&f).lists, b.lists);
        std::fs::write(&f, "{ not json").unwrap();
        assert!(b.set(key, &t.needs[0], 4.0).is_err());
        assert_eq!(b.lists.tracked[0].have("Wikelo Favor"), 3.0);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_counted_twice_when_the_list_cannot_be_saved() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sp-wikelo-ro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut b = Book::at(&dir.join("wikelo.json"));
        let t = named("Monde Crimson Camo set"); // 10 Sadaryx, which no other test uses
        let n = t.needs.iter().find(|n| n.0 == "Sadaryx").unwrap();
        let held = || st::held(&st::stacks(), "Sadaryx", 400);
        st::add(&[st::stack("Sadaryx", 400, 12.0)]).unwrap();
        let key = b.track(t).unwrap();
        b.use_stored(key, n).unwrap();
        assert_eq!((b.lists.tracked[0].have("Sadaryx"), held()), (10.0, 2.0));
        let lock = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
        lock(0o555);
        if std::fs::write(dir.join("probe"), "").is_err() {
            assert!(b.stop(key).is_err());
            assert_eq!((b.lists.tracked[0].have("Sadaryx"), held()), (10.0, 2.0));
        }
        lock(0o755);
        b.stop(key).unwrap();
        assert_eq!(held(), 12.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
