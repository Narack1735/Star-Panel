//! The Refinery view (top-bar "Refinery" pill): plan a refining job with the handoff's engine
//! (refinery_calc.rs), compare the nine methods, see the breakdown and the best stations, and
//! start countdowns. Also the Jobs card shown in the
//! live window while jobs are running.
//!
//! "Read a screenshot" fills it in from a picture of the terminal (terminal_read.rs): what was read is
//! shown first, to check and correct, and nothing is used until the user says so.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::*;
use crate::refinery_calc as rc;
use crate::storage as st;
use crate::terminal_read as tr;

// ---------------------------------------------------------------- state

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RunningJob {
    pub station: String, // display name
    pub ready_at: u64,   // unix seconds
    #[serde(default)]
    pub announced: bool,
    /// what comes out, to put into storage once it's ready
    #[serde(default)]
    yields: Vec<YieldLine>,
}

/// Construction Pieces, Rubble or Salvage (game files: all three have refinedVersion
/// ConstructionMaterials, which no recipe uses).
fn scrap(ore: &str) -> bool {
    ore.starts_with("construction-")
}

/// One ore of a job, on the Yield to storage card.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct YieldLine {
    ore: String, // data id
    scu: f64,
    quality: String, // as typed
    pick: bool,
    stored: bool,
}

impl YieldLine {
    fn of(q: &rc::Quote) -> Vec<YieldLine> {
        let mut out: Vec<YieldLine> = Vec::new();
        for l in q.lines.iter().filter(|l| l.yield_scu > 0.0) {
            // pieces, rubble and salvage all come out as Construction Materials: one line
            if let Some(o) = out.iter_mut().find(|o| scrap(&o.ore) && scrap(&l.ore)) {
                o.scu += l.yield_scu;
                continue;
            }
            out.push(YieldLine { ore: l.ore.clone(), scu: l.yield_scu, quality: String::new(), pick: true, stored: false });
        }
        out
    }

    /// What comes out of the refinery, not what went in ("Pressurized Ice" for Raw Ice).
    fn name(&self) -> String {
        if scrap(&self.ore) { "Construction Materials".into() } else { st::material_of(&self.ore).unwrap_or_else(|| ore_name(&self.ore)) }
    }

    /// Can go into storage (recipes use it) and hasn't yet.
    fn open(&self) -> bool {
        !self.stored && st::material_of(&self.ore).is_some()
    }
}

/// Give a job's yield the qualities read from the terminal: each line's by its ore and what went in.
fn fill_qualities(yields: &mut [YieldLine], lines: &[rc::Line], read: &mut Vec<(String, f64, u32)>) {
    let ores = lines.iter().filter(|l| l.yield_scu > 0.0 && !scrap(&l.ore));
    for (y, l) in yields.iter_mut().filter(|y| !scrap(&y.ore)).zip(ores) {
        if let Some(k) = read.iter().position(|(o, scu, _)| *o == l.ore && (scu - l.scu).abs() < 0.005) {
            y.quality = read.remove(k).2.to_string();
        }
    }
    read.clear();
}

/// What an order read from the terminal gives.
fn read_yields(r: &tr::Reading) -> Vec<YieldLine> {
    let mut yields: Vec<YieldLine> = Vec::new();
    for x in &r.rows {
        let (Some(ore), Some(y)) = (&x.ore, x.yields.filter(|y| *y > 0)) else { continue };
        let scu = y as f64 / 100.0;
        match yields.iter_mut().find(|o| scrap(&o.ore) && scrap(ore)) {
            Some(o) => o.scu += scu,
            None => yields.push(YieldLine { ore: ore.clone(), scu, quality: x.quality.map(|q| q.to_string()).unwrap_or_default(), pick: true, stored: false }),
        }
    }
    yields
}

/// The job lines a finished order's lines are, in the order's sequence; None if it's another order. The
/// list may have been read in another sequence, and the calculator can be a little off. `part`: some of
/// the order's lines were out of view, so the job may have more.
fn same_order(job: &[YieldLine], read: &[YieldLine], part: bool) -> Option<Vec<usize>> {
    if read.is_empty() || job.len() < read.len() || job.len() > read.len() && !part {
        return None;
    }
    let mut free: Vec<usize> = (0..job.len()).collect();
    read.iter()
        .map(|r| {
            let fits = |j: &YieldLine| (j.ore == r.ore || scrap(&j.ore) && scrap(&r.ore)) && (j.scu - r.scu).abs() < (r.scu * 0.03).max(0.025) && (j.quality.is_empty() || r.quality.is_empty() || j.quality == r.quality);
            // (the nearest amount: two lines of one ore can be alike)
            let k = (0..free.len()).filter(|&k| fits(&job[free[k]])).min_by(|&a, &b| (job[free[a]].scu - r.scu).abs().total_cmp(&(job[free[b]].scu - r.scu).abs()))?;
            Some(free.remove(k))
        })
        .collect()
}

fn kind_name(k: tr::Kind) -> &'static str {
    match k {
        tr::Kind::Setup => "Setup",
        tr::Kind::Processing => "Processing",
        tr::Kind::Completed => "Completed",
    }
}

/// Nothing's missing that's needed before a reading can be used.
fn usable(r: &tr::Reading) -> bool {
    let (setup, completed) = (r.kind == tr::Kind::Setup, r.kind == tr::Kind::Completed);
    let whole = r.rows.iter().filter(|x| !x.inert && x.refine).all(|x| x.ore.is_some() && if setup { x.amount.is_some() } else { x.yields.is_some() && (!completed || x.quality.is_some()) });
    whole && if setup { !r.batches().is_empty() } else { completed || r.seconds.is_some() }
}

/// What a finished job's buttons do.
#[derive(Clone, Copy)]
enum Act {
    Collect,
    Discard,
}

/// A job that was collected or discarded, for Undo.
struct Gone {
    job: RunningJob,
    stored: Vec<st::Stack>, // what went into storage
    at: u64,
    read: Option<u64>, // saved from this reading
}

/// How long the live window shows what was just collected (the Refinery page keeps it).
const SHOW_GONE: u64 = 60;

impl RunningJob {
    /// The ores that go into storage when it's collected.
    fn saving(&self) -> usize {
        self.yields.iter().filter(|l| l.open() && l.pick).count()
    }
}

/// The ticked ores as storage lines at the job's station, or what's wrong.
fn to_store(lines: &[YieldLine], station: &str) -> Result<Vec<st::Stack>, String> {
    let picked: Vec<&YieldLine> = lines.iter().filter(|l| l.open() && l.pick).collect();
    if picked.is_empty() {
        return Err("Tick at least one ore.".into());
    }
    let mut out = Vec::new();
    for l in picked {
        let Some(m) = st::material_of(&l.ore) else { continue };
        out.push(st::stack(&m, st::quality_of(&m, &l.quality)?, l.scu).at(st::station_place(station)));
    }
    Ok(out)
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
struct SavedJob {
    station: Option<String>, // data id; None = automatic
    batches: Vec<(String, f64)>,
    inert: String,
    usage: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Saved {
    #[serde(default)]
    last: SavedJob,
    #[serde(default)]
    jobs: Vec<RunningJob>,
    #[serde(default = "yes")]
    live_prices: bool,
    #[serde(default = "cormack")]
    method: String,
}
fn yes() -> bool {
    true
}
fn cormack() -> String {
    "cormack".into()
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Time,
    Cost,
    Yield,
    Profit,
}

#[derive(Default)]
struct PriceState {
    live: HashMap<String, f64>, // ore id -> aUEC per SCU (UEX)
    fetched_at: Option<u64>,
    busy: bool,
}

pub struct RefineryUi {
    pub open: bool,
    station: Option<String>, // data id chosen by hand (None + auto = follow the game)
    station_auto: bool,
    method: String,
    batches: Vec<rc::Batch>,
    add_ore: String,
    add_scu: String,
    inert: String,
    usage: String,
    sort: Sort,
    show_all_stations: bool,
    pub jobs: Vec<RunningJob>,
    live_prices: bool,
    prices: Arc<Mutex<PriceState>>,
    saved: Option<String>, // last written file text (write only on change)
    no_save: bool,         // demo mode: never touch the real settings
    store_note: Option<(String, Color32)>, // what the last Collected, Discard or Undo did
    gone: Vec<Gone>, // the last one last
    asking: Option<(String, u64)>, // the job (station, ready_at) Collected needs a quality for
    storage: storage_ui::StorageUi,
    /// reading a screenshot of the terminal: the work, what came out (to check), and the file window
    reader: &'static tr::Job,
    read: Option<tr::Orders>,
    reads: u64, // how many times something was read
    read_note: Option<(String, Color32)>,
    choosing: Option<Arc<Mutex<Option<Vec<std::path::PathBuf>>>>>,
    /// the qualities of a job filled in from a screenshot: (ore, SCU in, quality), for its yield
    qualities: Vec<(String, f64, u32)>,
}

fn file() -> std::path::PathBuf {
    crate::dirs::config().join("refinery.json")
}

impl RefineryUi {
    pub fn load() -> Self {
        let s: Saved = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Saved {
            last: SavedJob::default(),
            jobs: Vec::new(),
            live_prices: true,
            method: cormack(),
        });
        let now = crate::now_secs();
        let mut jobs = s.jobs;
        for j in jobs.iter_mut() {
            if j.ready_at <= now {
                j.announced = true; // finished while the app was closed: "ready", no callout
            }
        }
        let mut ui = RefineryUi {
            open: false,
            station: s.last.station.clone(),
            station_auto: s.last.station.is_none(),
            method: if rc::method(&s.method).is_some() { s.method } else { cormack() },
            batches: s.last.batches.iter().filter(|(o, v)| rc::ore(o).is_some() && *v > 0.0).map(|(o, v)| rc::Batch { ore: o.clone(), scu: *v }).collect(),
            add_ore: rc::data().ores.iter().map(|o| o.id.clone()).min_by_key(|id| rc::ore(id).map(|o| o.name.clone())).unwrap_or_default(),
            add_scu: "10".into(),
            inert: s.last.inert,
            usage: s.last.usage,
            sort: Sort::Time,
            show_all_stations: false,
            jobs,
            live_prices: s.live_prices,
            prices: Arc::new(Mutex::new(PriceState::default())),
            saved: None,
            no_save: false,
            store_note: None,
            gone: Vec::new(),
            asking: None,
            storage: Default::default(),
            reader: tr::job(),
            read: None,
            reads: 0,
            read_note: None,
            choosing: None,
            qualities: Vec::new(),
        };
        // SC_NETMON_READ=<file>[;<file>...] (screenshots): as if these pictures had been dropped here
        if let Ok(f) = std::env::var("SC_NETMON_READ") {
            ui.open = true;
            ui.no_save = true;
            if f != "none" {
                ui.reader.start(f.split(';').map(Into::into).collect(), None);
            }
        }
        // SC_NETMON_DEMO=refinery: open the view with the mock-up's job, saving nothing
        if std::env::var("SC_NETMON_DEMO").map(|v| v == "refinery").unwrap_or(false) {
            ui.no_save = true;
            ui.open = true;
            ui.station_auto = true;
            ui.batches = vec![rc::Batch { ore: "quartz".into(), scu: 12.4 }, rc::Batch { ore: "iron".into(), scu: 6.1 }, rc::Batch { ore: "laranite".into(), scu: 4.2 }];
            ui.inert = "1.20".into();
            ui.usage = "80".into();
            ui.method = cormack();
            let now = crate::now_secs();
            let line = |ore: &str, scu: f64, quality: &str, pick: bool| YieldLine { ore: ore.into(), scu, quality: quality.into(), pick, stored: false };
            ui.jobs = vec![
                RunningJob { station: "MIC-L1".into(), ready_at: now - 60, announced: true, yields: vec![line("quartz", 999.99, "1000", true), line("iron", 1.94, "758", true), line("hephaestanite", 21.29, "", false)] },
                RunningJob { station: "ARC-L1".into(), ready_at: now + 4320, announced: false, yields: vec![line("aluminium", 4.33, "", true), line("construction-rubble", 3.1, "", true)] },
            ];
            // SC_NETMON_REFINERY_VIEW=0: the same jobs, with the live window showing (Jobs card)
            // (=collected, =asked: after pressing Collected, with all its qualities or without)
            let view = std::env::var("SC_NETMON_REFINERY_VIEW").unwrap_or_default();
            ui.open = !matches!(view.as_str(), "0" | "collected" | "asked");
            if matches!(view.as_str(), "collected" | "asked") {
                ui.jobs[0].yields[2].pick = view == "asked";
                ui.act(0, Act::Collect);
            }
        }
        ui
    }

    fn save(&mut self) {
        if self.no_save {
            return;
        }
        let s = Saved {
            last: SavedJob {
                station: if self.station_auto { None } else { self.station.clone() },
                batches: self.batches.iter().map(|b| (b.ore.clone(), b.scu)).collect(),
                inert: self.inert.clone(),
                usage: self.usage.clone(),
            },
            jobs: self.jobs.clone(),
            live_prices: self.live_prices,
            method: self.method.clone(),
        };
        let Ok(text) = serde_json::to_string_pretty(&s) else { return };
        if self.saved.as_deref() != Some(text.as_str()) {
            let _ = crate::dirs::save(&file(), &text);
            self.saved = Some(text);
        }
    }

    /// A finished job's button. Collected puts its ticked ores into storage and clears it; without a
    /// quality it needs, nothing is saved and the job stays.
    fn act(&mut self, k: usize, act: Act) {
        self.asking = None;
        let stored = match act {
            Act::Collect if self.jobs[k].saving() > 0 => match to_store(&self.jobs[k].yields, &self.jobs[k].station).and_then(|s| st::add(&s).map(|_| s)) {
                Ok(s) => s,
                Err(e) => {
                    self.asking = Some((self.jobs[k].station.clone(), self.jobs[k].ready_at));
                    self.store_note = Some((e, BAD));
                    return;
                }
            },
            _ => Vec::new(),
        };
        let job = self.jobs.remove(k);
        let n = stored.len();
        self.store_note = Some(match act {
            Act::Collect if n > 0 => (format!("{}: {n} {} saved to Storage.", job.station, ores(n)), OK),
            Act::Collect => (format!("{} cleared.", job.station), DIM),
            Act::Discard => (format!("{} discarded, nothing saved.", job.station), DIM),
        });
        self.gone.push(Gone { job, stored, at: crate::now_secs(), read: None });
        if self.gone.len() > 20 {
            self.gone.remove(0);
        }
    }

    /// Bring the last collected or discarded job back, and take what it saved out of storage again.
    fn undo(&mut self) {
        let Some(g) = self.gone.pop() else { return };
        if !g.stored.is_empty() {
            if let Err(e) = st::take(&g.stored) {
                self.store_note = Some((format!("Can't undo, some of it has been used or moved. {e}"), BAD));
                self.gone.push(g);
                return;
            }
        }
        self.store_note = Some((format!("{} is back.", g.job.station), DIM));
        self.jobs.push(g.job);
        self.jobs.sort_by_key(|j| j.ready_at);
    }

    /// What the last button did, with Undo.
    fn note_line(&mut self, ui: &mut Ui) {
        let Some((t, c)) = self.store_note.clone() else { return };
        ui.horizontal_wrapped(|ui| {
            ui.add(Label::new(RichText::new(t).size(12.0).color(c)).wrap());
            let Some(g) = self.gone.last().filter(|_| self.asking.is_none()) else { return };
            if ui.small_button("Undo").on_hover_text(format!("Bring the last job from {} back, and take what it saved out of Storage", g.job.station)).clicked() {
                self.undo();
            }
        });
    }

    /// Jobs that just finished (for the voice callout); marks them announced.
    pub fn newly_finished(&mut self) -> usize {
        let now = crate::now_secs();
        let mut n = 0;
        for j in self.jobs.iter_mut().filter(|j| !j.announced && j.ready_at <= now) {
            j.announced = true;
            n += 1;
        }
        if n > 0 {
            self.save();
        }
        n
    }
}

// ---------------------------------------------------------------- prices

fn snapshot() -> &'static (HashMap<String, f64>, HashMap<String, String>, String) {
    static S: std::sync::OnceLock<(HashMap<String, f64>, HashMap<String, String>, String)> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let v: Value = serde_json::from_str(crate::datapack::text("sc-refinery-prices.json", crate::built_in!("sc-refinery-prices.json"))).unwrap_or(Value::Null);
        let prices = v["prices"].as_object().map(|m| m.iter().filter_map(|(k, x)| x["sell"].as_f64().filter(|p| *p > 0.0).map(|p| (k.clone(), p))).collect()).unwrap_or_default();
        let names = v["uexNameByOre"].as_object().map(|m| m.iter().filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default();
        (prices, names, v["snapshotDate"].as_str().unwrap_or("").to_string())
    })
}

fn uex_name(ore_id: &str) -> String {
    let n = snapshot().1.get(ore_id).cloned().unwrap_or_else(|| rc::ore(ore_id).map(|o| o.name.clone()).unwrap_or_default());
    n.to_lowercase().replace("aluminium", "aluminum") // UEX's spelling
}

fn cache_file() -> std::path::PathBuf {
    crate::dirs::cache().join("uex-prices.json")
}

/// UEX Corp's public commodity averages (no account or token). Fetched at most once an hour;
/// cached on disk; any failure leaves the snapshot in use.
fn fetch_live(state: Arc<Mutex<PriceState>>) {
    std::thread::spawn(move || {
        let now = crate::now_secs();
        let cached: Option<(u64, Value)> = std::fs::read_to_string(cache_file())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| Some((v["fetched_at"].as_u64()?, v["data"].clone())));
        let (at, data) = match cached {
            Some((at, d)) if now.saturating_sub(at) < 3600 => (at, d),
            _ => match ureq::get("https://api.uexcorp.uk/2.0/commodities").timeout(std::time::Duration::from_secs(15)).call() {
                Ok(r) => match r.into_json::<Value>() {
                    Ok(v) if v["data"].is_array() => {
                        let _ = crate::dirs::save_cache(&cache_file(), serde_json::to_string(&json_obj(now, &v["data"])).unwrap_or_default());
                        (now, v["data"].clone())
                    }
                    _ => return done(&state),
                },
                Err(_) => return done(&state),
            },
        };
        let by_name: HashMap<String, f64> = data
            .as_array()
            .map(|a| a.iter().filter_map(|c| Some((c["name"].as_str()?.to_lowercase(), c["price_sell"].as_f64().filter(|p| *p > 0.0)?))).collect())
            .unwrap_or_default();
        let live: HashMap<String, f64> = rc::data().ores.iter().filter_map(|o| by_name.get(&uex_name(&o.id)).map(|p| (o.id.clone(), *p))).collect();
        if let Ok(mut s) = state.lock() {
            s.live = live;
            s.fetched_at = Some(at);
            s.busy = false;
        }
    });
    fn done(state: &Arc<Mutex<PriceState>>) {
        if let Ok(mut s) = state.lock() {
            s.busy = false;
        }
    }
    fn json_obj(at: u64, data: &Value) -> Value {
        serde_json::json!({ "fetched_at": at, "data": data })
    }
}

impl RefineryUi {
    /// Sell price per SCU and whether it's live.
    fn price(&self, ore_id: &str) -> (f64, bool) {
        if self.live_prices {
            if let Some(p) = self.prices.lock().ok().and_then(|s| s.live.get(ore_id).copied()) {
                return (p, true);
            }
        }
        (snapshot().0.get(ore_id).copied().unwrap_or(0.0), false)
    }

    fn refresh_prices(&self) {
        if !self.live_prices {
            return;
        }
        let stale = self.prices.lock().map(|s| !s.busy && s.fetched_at.map(|t| crate::now_secs().saturating_sub(t) >= 3600).unwrap_or(true)).unwrap_or(false);
        if stale {
            if let Ok(mut s) = self.prices.lock() {
                s.busy = true;
            }
            fetch_live(Arc::clone(&self.prices));
        }
    }
}

// ---------------------------------------------------------------- figures

fn num(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

fn money(v: f64) -> String {
    let n = v.round() as i64;
    let s = n.abs().to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("−{out}") } else { out }
}

fn ore_name(id: &str) -> String {
    rc::ore(id).map(|o| o.name.clone()).unwrap_or_else(|| id.to_string())
}

fn station_name(id: &str) -> String {
    rc::refinery(id).map(|r| r.name.replace("Levski Station", "Levski")).unwrap_or_else(|| id.to_string())
}

fn short_station(name: &str) -> String {
    name.replace(" Station", "").replace("Stanton - ", "").replace("Pyro - ", "Pyro: ").replace("Nyx - ", "Nyx: ").replace(" Gateway", " GW")
}

struct Figures {
    quotes: Vec<rc::Quote>,
    revenue: HashMap<String, f64>, // method id -> revenue
}

impl RefineryUi {
    fn job(&self) -> (Option<String>, Option<f64>, f64) {
        (self.station.clone(), num(&self.usage), num(&self.inert).unwrap_or(0.0))
    }

    fn revenue_of(&self, q: &rc::Quote) -> f64 {
        q.lines.iter().map(|l| l.yield_scu * self.price(&l.ore).0).sum::<f64>().floor()
    }

    fn figures(&self) -> Figures {
        let (station, usage, inert) = self.job();
        let job = rc::Job { batches: &self.batches, inert_scu: inert, refinery: station.as_deref(), usage };
        let quotes = rc::quote_all(&job);
        let revenue = quotes.iter().map(|q| (q.method.id.clone(), self.revenue_of(q))).collect();
        Figures { quotes, revenue }
    }
}

// ---------------------------------------------------------------- the view

impl RefineryUi {
    pub fn view(&mut self, ui: &mut Ui, live: &Value, full: Vec2, gap: f32) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
        self.refresh_prices();
        // the station follows the game (here, or the quantum destination) unless picked by hand
        let here = crate::refinery::here(live);
        if self.station_auto {
            self.station = here.map(|(r, _)| r.id.clone());
        }
        let here_tag = |id: &str| match here {
            Some((r, None)) if r.id == id => " (here)",
            Some((r, Some(_))) if r.id == id => " (arriving)",
            _ => "",
        };
        let left = 330.0;
        let right = 330.0;
        let mid = (full.x - left - right - 2.0 * gap).max(360.0);
        let fig = self.figures();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            column(ui, "ref-left", left, full.y, |ui| {
                self.read_card(ui);
                self.setup_card(ui, live, &here_tag);
                self.yield_card(ui);
                self.storage.card(ui, None);
            });
            column(ui, "ref-mid", mid, full.y, |ui| {
                self.results_card(ui, &fig);
                self.compare_card(ui, &fig);
                self.breakdown_card(ui, &fig);
            });
            column(ui, "ref-right", right, full.y, |ui| {
                self.station_card(ui, &here_tag);
                self.best_card(ui);
            });
        });
        self.save();
    }

    /// Read these pictures; with `more`, they add to what's being checked (a long list, scrolled).
    fn read_files(&mut self, files: Vec<std::path::PathBuf>, more: bool) {
        self.read_note = None;
        self.reader.start(files, if more { self.read.clone() } else { None });
    }

    /// Take a picture of the game's window and read it; `more` as above.
    fn read_window(&mut self, more: bool) {
        self.read_note = None;
        self.reader.start_window(if more { self.read.clone() } else { None });
    }

    /// The job setup as the screenshot has it.
    fn use_setup(&mut self, r: &tr::Reading) {
        self.batches = r.batches();
        self.qualities = r.rows.iter().filter(|x| x.refine).filter_map(|x| Some((x.ore.clone()?, x.amount? as f64 / 100.0, x.quality?))).collect();
        self.inert = if r.idle() > 0.0 { format!("{:.2}", r.idle()) } else { String::new() };
        if let Some(m) = &r.method {
            self.method = m.clone();
        }
        if let Some(u) = r.usage {
            self.usage = u.to_string();
        }
        if r.station.is_some() && r.station != self.station {
            self.station = r.station.clone();
            self.station_auto = false;
        }
    }

    /// A countdown for an order the refinery is working on. True if it was already here (its time is
    /// put right, and what's been saved of it stays saved).
    fn use_processing(&mut self, r: &tr::Reading) -> bool {
        let Some(secs) = r.seconds else { return false };
        let yields = read_yields(r);
        let station = r.station.as_deref().or(self.station.as_deref()).map(station_name).unwrap_or_else(|| "Refinery".into());
        let ready_at = r.taken + secs;
        let announced = ready_at <= crate::now_secs();
        // the same order: what comes out is the same to a cSCU, wherever its countdown came from
        let same = |j: &RunningJob| j.station == station && j.yields.len() == yields.len() && j.yields.iter().zip(&yields).all(|(a, b)| a.ore == b.ore && (a.scu - b.scu).abs() < 0.015 && (a.quality.is_empty() || b.quality.is_empty() || a.quality == b.quality)) && j.ready_at.abs_diff(ready_at) < 1800;
        let known = self.jobs.iter().position(same);
        match known {
            Some(k) => {
                (self.jobs[k].ready_at, self.jobs[k].announced) = (ready_at, announced);
                for (a, b) in self.jobs[k].yields.iter_mut().zip(yields).filter(|(a, _)| a.quality.is_empty()) {
                    a.quality = b.quality;
                }
            }
            None => self.jobs.push(RunningJob { station, ready_at, announced, yields }),
        }
        self.jobs.sort_by_key(|j| j.ready_at);
        known.is_some()
    }

    /// A finished order, collected: what the terminal says came out goes into storage. If its countdown is
    /// here, that job is the one collected, so it isn't saved twice.
    fn use_completed(&mut self, r: &tr::Reading) -> (String, Color32) {
        let read = read_yields(r);
        let station = r.station.as_deref().or(self.station.as_deref()).map(station_name).unwrap_or_else(|| "Refinery".into());
        // (saved before with lines out of view, it's still the same order)
        // (two just alike in one reading are two orders)
        if self.gone.iter().any(|g| !g.stored.is_empty() && g.read != Some(self.reads) && g.job.station == station && (same_order(&g.job.yields, &read, r.short()).is_some() || same_order(&read, &g.job.yields, true).is_some())) {
            return ("This order has just been saved to Storage: it isn't saved again. If lines were missing, press Undo first.".into(), WARN);
        }
        let now = crate::now_secs();
        // (of several that could be it, the nearest in amount)
        let sum = |l: &[YieldLine]| l.iter().map(|l| l.scu).sum::<f64>();
        let off = |k: usize| (sum(&self.jobs[k].yields) - sum(&read)).abs();
        let known = self.jobs.iter().enumerate().filter(|(_, j)| j.station == station && j.ready_at < now + 1800).filter_map(|(k, j)| Some((k, same_order(&j.yields, &read, r.short())?))).min_by(|a, b| off(a.0).total_cmp(&off(b.0)));
        let k = match known {
            Some((k, lines)) => {
                let j = &mut self.jobs[k];
                (j.ready_at, j.announced) = (j.ready_at.min(now), true);
                for (at, y) in lines.into_iter().zip(read) {
                    let l = &mut j.yields[at];
                    if l.stored {
                        continue;
                    }
                    l.scu = y.scu;
                    if !y.quality.is_empty() {
                        l.quality = y.quality;
                    }
                }
                k
            }
            None => {
                self.jobs.push(RunningJob { station, ready_at: r.taken.min(now), announced: true, yields: read });
                self.jobs.len() - 1
            }
        };
        let before = self.jobs.len();
        self.act(k, Act::Collect);
        if let Some(g) = self.gone.last_mut().filter(|_| self.jobs.len() < before) {
            g.read = Some(self.reads);
        }
        self.store_note.clone().unwrap_or_default()
    }

    /// "Read a screenshot": choose or drop pictures of the terminal, check what was read, use it.
    fn read_card(&mut self, ui: &mut Ui) {
        // pictures dropped on the window
        let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        let pictures: Vec<_> = dropped.into_iter().filter(|p| p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))).collect();
        if !pictures.is_empty() {
            self.read_files(pictures, false);
        }
        // the file window's answer (empty: closed without one)
        if let Some(files) = self.choosing.as_ref().and_then(|c| c.lock().ok()?.take()) {
            self.choosing = None;
            if !files.is_empty() {
                let more = self.read.is_some();
                self.read_files(files, more);
            }
        }
        match self.reader.state() {
            tr::State::Done(r) => {
                self.read = Some(*r);
                self.reads += 1;
                self.reader.clear();
            }
            tr::State::Failed(e) => {
                self.read_note = Some((e, BAD));
                self.reader.clear();
            }
            _ => {}
        }
        let busy = if let tr::State::Busy(what) = self.reader.state() { Some(what) } else { None };
        self.reader.showing(self.read.as_ref());
        card(ui, |ui| {
            header(ui, if crate::capture::available() { "From the terminal" } else { "From a screenshot" }, |ui| {
                let t = self.read.as_ref().map(|o| if let [r] = &o.list[..] { kind_name(r.kind).to_string() } else { format!("{} orders", o.list.len()) });
                if let Some(t) = t {
                    pill(ui, &t, BLUE_TXT, LINE2);
                }
            });
            let waiting = busy.or(self.choosing.is_some().then_some("Choose the picture in the window that opened…"));
            if let Some(what) = waiting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(what).size(12.0).color(DIM));
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
            }
            let mut choose = false;
            if self.read.is_none() {
                if waiting.is_none() && crate::capture::available() {
                    self.window_button(ui, &mut choose);
                } else if waiting.is_none() {
                    choose = ui.add(egui::Button::new(RichText::new("Read a screenshot…").size(14.0).color(BLUE_TXT)).min_size(Vec2::new(ui.available_width(), 28.0))).clicked();
                    let first = if tr::ready() { "" } else { " The first time, this gets a text reader (12 MB) from its maker's site; pictures are read on this PC and sent nowhere." };
                    ui.add(Label::new(RichText::new(format!("Of the refinery terminal, with an order being set up, processed or completed. Or drop it on this window.{first}")).size(11.0).color(DIM)).wrap());
                }
            } else {
                choose = self.review(ui, waiting.is_some());
            }
            if let Some((t, c)) = &self.read_note {
                ui.add(Label::new(RichText::new(t).size(12.0).color(*c)).wrap());
            }
            if choose && self.choosing.is_none() {
                self.read_note = None;
                let a = Arc::new(Mutex::new(None));
                let to = Arc::clone(&a);
                std::thread::spawn(move || {
                    let got = rfd::FileDialog::new().set_title("Screenshots of the refinery terminal").add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).pick_files();
                    if let Ok(mut t) = to.lock() {
                        *t = Some(got.unwrap_or_default());
                    }
                });
                self.choosing = Some(a);
            }
        });
    }

    /// "Read the terminal": one click, where the desktop can hand over the game's window.
    fn window_button(&mut self, ui: &mut Ui, choose: &mut bool) {
        let chosen = crate::capture::chosen();
        let b = egui::Button::new(RichText::new("Read the terminal").size(15.0).color(OK)).fill(Color32::from_rgb(0x10, 0x34, 0x28)).min_size(Vec2::new(ui.available_width(), 30.0));
        if ui.add(b).on_hover_text("Takes one picture of the Star Citizen window and reads the refinery order on it. The picture stays in memory: it isn't saved or sent.").clicked() {
            self.read_window(false);
        }
        let mut t = String::from("With the refinery terminal open in the game, on an order being set up, processed or completed.");
        if !chosen {
            t += " The first time, your desktop asks which window to share: choose Star Citizen, and let it remember.";
        }
        if !tr::ready() {
            t += " This also gets a text reader once (12 MB).";
        }
        ui.add(Label::new(RichText::new(t).size(11.0).color(DIM)).wrap());
        ui.horizontal(|ui| {
            *choose = ui.add(egui::Button::new(RichText::new("Use a screenshot…").size(12.0))).on_hover_text("Choose one you've taken, or drop it on this window").clicked();
            if chosen && crate::capture::asks() && ui.add(egui::Button::new(RichText::new("Another window…").size(12.0))).on_hover_text("If the wrong window was chosen: your desktop asks again").clicked() {
                crate::capture::forget();
                self.read_window(false);
            }
        });
    }

    /// What was read, one order after the other. True: another picture is wanted (more of a long list).
    fn review(&mut self, ui: &mut Ui, busy: bool) -> bool {
        let Some(mut all) = self.read.take() else { return false };
        const AMBER: Color32 = Color32::from_rgb(0xf5, 0xb0, 0x41);
        let n = all.list.len();
        let mut done = Vec::new();
        for (k, r) in all.list.iter_mut().enumerate() {
            ui.push_id(("read-order", k), |ui| {
                let mut drop = false;
                if n > 1 {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Order {} of {n}", k + 1)).size(13.0).strong().color(BLUE_TXT));
                        pill(ui, kind_name(r.kind), BLUE_TXT, LINE2);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            drop = ui.add_enabled(!busy, egui::Button::new(RichText::new("Leave out").size(11.0))).on_hover_text("Forget this one: nothing is saved").clicked();
                        });
                    });
                }
                if self.review_order(ui, r, busy) || drop {
                    done.push(k);
                }
                if n > 1 {
                    ui.separator();
                }
            });
        }
        // everything on the screen is finished, and nothing's left to check
        let all_fine = n > 1 && all.unread == 0 && done.is_empty() && all.list.iter().all(|r| r.kind == tr::Kind::Completed && r.notes.is_empty() && usable(r));
        if all_fine && ui.add_enabled(!busy, egui::Button::new(RichText::new(format!("Save all {n} to Storage")).size(14.0).color(OK)).fill(Color32::from_rgb(0x10, 0x34, 0x28)).min_size(Vec2::new(ui.available_width(), 28.0))).on_hover_text("If you've collected every one of them").clicked() {
            self.read_note = Some(self.save_all(&all.list));
            done = (0..n).collect();
        }
        if all.unread > 0 {
            let t = if all.unread == 1 { "Another order is on the screen, but it couldn't be read: it's cut off or too small.".into() } else { format!("{} more orders are on the screen, but they couldn't be read: they're cut off or too small.", all.unread) };
            ui.add(Label::new(RichText::new(t).size(11.5).color(AMBER)).wrap());
        }
        let (mut more, mut drop, mut again) = (false, false, false);
        ui.horizontal(|ui| {
            if crate::capture::available() {
                again = ui.add_enabled(!busy, egui::Button::new(RichText::new("Read more").size(12.0))).on_hover_text("For an order longer than the terminal shows: scroll its list, then click this. New lines are added, and so are other orders.").clicked();
            }
            more = ui.add_enabled(!busy, egui::Button::new(RichText::new("Add another…").size(12.0))).on_hover_text("For an order longer than the terminal shows: scroll its list, take another screenshot and add it. Other orders are added too.").clicked();
            drop = ui.add_enabled(!busy, egui::Button::new(RichText::new(if n > 1 { "Discard all" } else { "Discard" }).size(12.0))).clicked();
        });
        for k in done.into_iter().rev() {
            all.list.remove(k);
        }
        if !drop && !all.list.is_empty() {
            self.read = Some(all);
        }
        if again && self.read.is_some() {
            self.read_window(true);
        }
        more
    }

    /// Every order on the screen was collected.
    fn save_all(&mut self, list: &[tr::Reading]) -> (String, Color32) {
        let said: Vec<(String, Color32)> = list.iter().map(|r| self.use_completed(r)).collect();
        let saved = said.iter().filter(|s| s.1 == OK).count();
        let mut text = vec![format!("{saved} orders saved to Storage.")];
        text.extend(said.iter().filter(|s| s.1 != OK).map(|s| s.0.clone()));
        (text.join(" "), if saved == list.len() { OK } else { WARN })
    }

    /// One order, to check and correct. True: it's been used.
    fn review_order(&mut self, ui: &mut Ui, r: &mut tr::Reading, busy: bool) -> bool {
        let (setup, completed) = (r.kind == tr::Kind::Setup, r.kind == tr::Kind::Completed);
        // station · method · time · cost
        let mut head = vec![r.station.as_deref().map(station_name).unwrap_or_else(|| "Station not read".into())];
        head.extend(r.method.as_deref().and_then(rc::method).map(|m| m.name.clone()));
        head.extend(r.seconds.map(|s| rc::format_duration(s as f64) + if setup { "" } else { " left" }));
        head.extend(r.cost.map(|c| format!("{} aUEC", money(c))));
        ui.add(Label::new(RichText::new(head.join(" · ")).size(12.5).color(TEXT)).wrap());
        if !setup {
            if let Some(s) = r.seconds {
                let at = r.taken + s;
                ui.label(RichText::new(format!("Ready {} {} (picture from {})", crate::session::weekday(at), crate::session::clock(at), crate::session::clock(r.taken))).size(11.0).color(DIM)).on_hover_text("From the time remaining and when the picture's file was saved.");
            }
        }
        let quoted = r.rows.iter().any(|x| !x.inert && x.yields.is_some());
        let w = ui.available_width();
        let (cq, cn) = (44.0, 56.0);
        let cols = if setup && quoted { 2.0 } else { 1.0 };
        let name_w = w - cq - cn * cols;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let mut heads = vec![("ORE", name_w), ("QUALITY", cq)];
            if setup {
                heads.push(("SCU IN", cn));
            }
            if quoted || !setup {
                heads.push(("SCU OUT", cn));
            }
            for (k, (t, cw)) in heads.into_iter().enumerate() {
                let (c, _) = ui.allocate_exact_size(Vec2::new(cw, 16.0), Sense::hover());
                let (at, al) = if k == 0 { (c.left_center(), Align2::LEFT_CENTER) } else { (c.right_center(), Align2::RIGHT_CENTER) };
                ui.painter().text(at, al, t, FontId::proportional(10.0), DIM);
            }
        });
        const AMBER: Color32 = Color32::from_rgb(0xf5, 0xb0, 0x41);
        let mut changed = false;
        for (k, x) in r.rows.iter_mut().enumerate() {
            let c = if x.doubt { AMBER } else if x.refine { TEXT } else { FAINT };
            let mut edited = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if x.ore.is_none() && !x.inert {
                    // a name that isn't known: choose it
                    ui.allocate_ui(Vec2::new(name_w, 22.0), |ui| {
                        egui::ComboBox::from_id_salt(("read-ore", k)).selected_text(RichText::new(&x.name).size(12.0).color(AMBER)).width(name_w - 12.0).height(420.0).show_ui(ui, |ui| {
                            let mut ores: Vec<&rc::Ore> = rc::data().ores.iter().collect();
                            ores.sort_by(|a, b| a.name.cmp(&b.name));
                            for o in ores {
                                edited |= ui.selectable_value(&mut x.ore, Some(o.id.clone()), &o.name).clicked();
                            }
                        });
                    });
                } else {
                    let (at, hover) = ui.allocate_exact_size(Vec2::new(name_w, 22.0), Sense::hover());
                    let name = if x.inert { "Inert".into() } else { x.ore.as_deref().map(ore_name).unwrap_or_default() };
                    ui.painter().with_clip_rect(at).text(at.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), c);
                    if setup && !x.refine && !x.inert {
                        hover.on_hover_text("Its Refine switch is off: it counts as idle material");
                    }
                }
                let mut field = |ui: &mut Ui, cw: f32, v: &mut Option<u32>, scu: bool| {
                    let mut f = v.unwrap_or(0) as f64 / if scu { 100.0 } else { 1.0 };
                    ui.allocate_ui_with_layout(Vec2::new(cw, 22.0), Layout::right_to_left(Align::Center), |ui| {
                        ui.visuals_mut().override_text_color = Some(if v.is_none() { AMBER } else { c });
                        ui.style_mut().override_font_id = Some(FontId::monospace(12.0));
                        ui.spacing_mut().button_padding = Vec2::new(3.0, 1.0);
                        ui.spacing_mut().interact_size.x = 30.0;
                        let d = egui::DragValue::new(&mut f).range(0.0..=if scu { 99_999.0 } else { 1000.0 }).speed(if scu { 0.01 } else { 0.2 }).fixed_decimals(if scu { 2 } else { 0 });
                        if ui.add(d).changed() {
                            *v = Some((f * if scu { 100.0 } else { 1.0 }).round() as u32);
                            edited = true;
                        }
                    });
                };
                if x.inert {
                    ui.allocate_exact_size(Vec2::new(cq, 22.0), Sense::hover());
                } else {
                    field(ui, cq, &mut x.quality, false);
                }
                if setup {
                    field(ui, cn, &mut x.amount, true);
                }
                if (quoted || !setup) && !x.inert {
                    field(ui, cn, &mut x.yields, true);
                }
            });
            if edited {
                x.doubt = false;
                changed = true;
            }
        }
        if changed {
            r.check();
        }
        for n in &r.notes {
            ui.add(Label::new(RichText::new(n).size(11.5).color(AMBER)).wrap());
        }
        ui.add_space(4.0);
        let ok = !busy && usable(r);
        let text = if setup { "Fill in the job setup" } else if completed { "Collected: save it to Storage" } else { "Start its countdown" };
        let b = egui::Button::new(RichText::new(text).size(14.0).color(if ok { OK } else { DIM })).fill(if ok { Color32::from_rgb(0x10, 0x34, 0x28) } else { INSET }).min_size(Vec2::new(w, 28.0));
        let hint = if setup { "Puts the station, method, ores, idle material and usage into the job setup below; the qualities go with the job's yield" } else if completed { "Puts these ores into Storage, and clears this order's countdown if it's in your jobs" } else { "Adds this order to your jobs, with its yield and qualities ready for storage" };
        let used = ui.add_enabled(ok, b).on_hover_text(hint).on_disabled_hover_text("Fill in what's missing first").clicked();
        if used {
            self.read_note = Some(if setup {
                self.use_setup(r);
                ("Filled in below. Start job starts its countdown.".into(), OK)
            } else if completed {
                self.use_completed(r)
            } else if self.use_processing(r) {
                ("That job was already running: its time is put right.".into(), OK)
            } else {
                ("Countdown started.".into(), OK)
            });
        }
        used
    }

    fn setup_card(&mut self, ui: &mut Ui, live: &Value, here_tag: &dyn Fn(&str) -> &'static str) {
        card(ui, |ui| {
            header(ui, "Job setup", |_| {});
            let w = ui.available_width();
            // station
            ui.label(label("Station"));
            let current = match &self.station {
                Some(id) => format!("{}{}", station_name(id), here_tag(id)),
                None => "None (0 % bonus)".into(),
            };
            let auto_text = if self.station_auto { format!("{current}  · auto") } else { current };
            egui::ComboBox::from_id_salt("ref-station").selected_text(RichText::new(auto_text).color(if self.station.is_some() { BLUE_TXT } else { DIM })).width(w - 8.0).height(460.0).show_ui(ui, |ui| {
                if ui.selectable_label(self.station_auto, "Automatic (where you are or are going)").clicked() {
                    self.station_auto = true;
                }
                if ui.selectable_label(!self.station_auto && self.station.is_none(), "None (0 % bonus)").clicked() {
                    self.station_auto = false;
                    self.station = None;
                }
                let t = crate::resources::get();
                for sys in ["Stanton", "Pyro", "Nyx"] {
                    ui.label(RichText::new(sys.to_uppercase()).size(11.0).strong().color(DIM));
                    for r in crate::refinery::all().iter().filter(|r| t.places.iter().any(|p| p.id == r.place && p.system == sys)) {
                        let on = !self.station_auto && self.station.as_deref() == Some(r.id.as_str());
                        if ui.selectable_label(on, format!("{}{}", r.name, here_tag(&r.id))).clicked() {
                            self.station_auto = false;
                            self.station = Some(r.id.clone());
                        }
                    }
                }
            });
            ui.add_space(6.0);
            // method
            ui.label(label("Method"));
            let mut methods: Vec<&rc::Method> = rc::data().methods.iter().collect();
            methods.sort_by(|a, b| a.name.cmp(&b.name));
            egui::ComboBox::from_id_salt("ref-method").selected_text(rc::method(&self.method).map(|m| m.name.as_str()).unwrap_or("")).width(w - 8.0).show_ui(ui, |ui| {
                for m in methods {
                    ui.selectable_value(&mut self.method, m.id.clone(), &m.name);
                }
            });
            ui.add_space(6.0);
            // add ore
            ui.label(label("Add ore batch"));
            let mut ores: Vec<&rc::Ore> = rc::data().ores.iter().collect();
            ores.sort_by(|a, b| a.name.cmp(&b.name));
            let mut add = false;
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("ref-ore").selected_text(ore_name(&self.add_ore)).width(150.0).height(420.0).show_ui(ui, |ui| {
                    for o in &ores {
                        ui.selectable_value(&mut self.add_ore, o.id.clone(), &o.name);
                    }
                });
                let r = ui.add(egui::TextEdit::singleline(&mut self.add_scu).desired_width(54.0).hint_text("SCU"));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    add = true;
                }
                if ui.button("+ Add").clicked() {
                    add = true;
                }
            });
            if add {
                if let Some(v) = num(&self.add_scu).filter(|v| *v > 0.0) {
                    self.batches.push(rc::Batch { ore: self.add_ore.clone(), scu: (v * 100.0).floor() / 100.0 });
                }
            }
            // batch rows
            let mut remove = None;
            for (k, b) in self.batches.iter_mut().enumerate() {
                Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(ore_name(&b.ore)).size(13.5));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("×").size(15.0).color(DIM)).frame(false)).on_hover_text("Remove").clicked() {
                                remove = Some(k);
                            }
                            ui.add(egui::DragValue::new(&mut b.scu).range(0.01..=99_999.0).speed(0.05).max_decimals(2).suffix(" SCU"));
                        });
                    });
                });
            }
            if let Some(k) = remove {
                self.batches.remove(k);
            }
            // quick add: the ores listed where you are mining
            if let (Some((cat, _)), Some((place, _))) = (crate::resources::category(live), crate::resources::current_place(live)) {
                let rows = crate::resources::get().rows_for(&place, cat);
                let mut chips: Vec<String> = Vec::new();
                for r in &rows {
                    let key = r.item.split(|c: char| c == ' ' || c == '(').next().unwrap_or("").to_lowercase();
                    if let Some(o) = rc::data().ores.iter().find(|o| o.name.to_lowercase().starts_with(&key) && !key.is_empty()) {
                        if !chips.contains(&o.id) {
                            chips.push(o.id.clone());
                        }
                    }
                }
                if !chips.is_empty() {
                    ui.add_space(4.0);
                    ui.label(label(&format!("Quick add: {}", crate::resources::place_name(&place))));
                    ui.horizontal_wrapped(|ui| {
                        for id in chips.iter().take(8) {
                            let chip = egui::Button::new(RichText::new(ore_name(id)).size(12.0).color(DIM)).corner_radius(CornerRadius::same(10)).stroke(Stroke::new(1.0_f32, LINE2)).fill(INSET).wrap_mode(egui::TextWrapMode::Extend);
                            if ui.add(chip).on_hover_text("Add with the SCU above").clicked() {
                                let v = num(&self.add_scu).filter(|v| *v > 0.0).unwrap_or(10.0);
                                self.batches.push(rc::Batch { ore: id.clone(), scu: (v * 100.0).floor() / 100.0 });
                            }
                        }
                    });
                }
            }
            ui.add_space(6.0);
            ui.label(label("Inert / idle in the load (SCU)")).on_hover_text("Material in your load that is not being refined (inert) or ore you left unselected. It adds time but yields nothing.");
            ui.add(egui::TextEdit::singleline(&mut self.inert).desired_width(80.0).hint_text("0"));
            ui.add_space(4.0);
            ui.label(label("Station usage %"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.usage).desired_width(80.0).hint_text("blank = full price"));
                ui.label(RichText::new("under 100 % halves the price").size(11.0).color(DIM)).on_hover_text("Prices between 93 % and 116 % usage are unconfirmed.");
            });
            ui.add_space(8.0);
            // start a countdown
            let (station, usage, inert) = self.job();
            let job = rc::Job { batches: &self.batches, inert_scu: inert, refinery: station.as_deref(), usage };
            let q = rc::quote(&job, &self.method).filter(|_| !self.batches.is_empty());
            let start = ui.add_enabled(q.is_some(), egui::Button::new(RichText::new("Start job").size(15.0).color(OK)).fill(Color32::from_rgb(0x10, 0x34, 0x28)).min_size(Vec2::new(ui.available_width(), 30.0)));
            if start.on_hover_text("Starts a countdown for this job and keeps its yield for Storage; the next job starts empty").clicked() {
                if let Some(q) = q {
                    let name = station.as_deref().map(station_name).unwrap_or_else(|| "Refinery".into());
                    let mut yields = YieldLine::of(&q);
                    fill_qualities(&mut yields, &q.lines, &mut self.qualities);
                    self.jobs.push(RunningJob { station: name, ready_at: crate::now_secs() + q.seconds, announced: false, yields });
                    self.jobs.sort_by_key(|j| j.ready_at);
                    self.batches.clear();
                    self.inert.clear();
                }
            }
            ui.add_space(8.0);
            // prices: credit, source, live switch
            let (fetched, n_live) = self.prices.lock().map(|s| (s.fetched_at, s.live.len())).unwrap_or((None, 0));
            let src = match (self.live_prices, fetched) {
                (true, Some(t)) if n_live > 0 => format!("live, updated {}", crate::session::clock(t)),
                (true, _) => format!("snapshot {} (live not reached)", snapshot().2),
                (false, _) => format!("snapshot {}", snapshot().2),
            };
            ui.add(Label::new(RichText::new(format!("Prices: UEX Corp (uexcorp.space), community-reported averages · {src}")).size(10.5).color(FAINT)).wrap());
            ui.label(RichText::new(format!("Refinery data: {}", rc::data().game_data_date)).size(10.5).color(FAINT));
            if ui.checkbox(&mut self.live_prices, RichText::new("Live prices (UEX)").size(11.0).color(DIM)).on_hover_text("Fetches UEX Corp's public price list at most once an hour. Sends nothing about you or the game. Off = the built-in snapshot.").changed() && self.live_prices {
                self.refresh_prices();
            }
        });
    }

    /// Below the job setup: each job's yield with a quality; Collected puts it into storage once it's ready.
    fn yield_card(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            header(ui, "Yield to storage", |_| {});
            let now = crate::now_secs();
            // ore · yield (999.99) · quality (1000) · tick
            let w = ui.available_width();
            let (wy, wq, wt) = (70.0, 48.0, 34.0);
            let cols = [w - wy - wq - wt, wy, wq, wt];
            let mono = || FontId::monospace(12.5);
            let cell = |ui: &mut Ui, k: usize, h: f32| ui.allocate_exact_size(Vec2::new(cols[k], h), Sense::hover()).0;
            let right = |ui: &Ui, r: Rect, t: &str, f: FontId, c: Color32| {
                ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, t, f, c);
            };
            let heads = |ui: &mut Ui, last: &str| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let r = cell(ui, 0, 16.0);
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "ORE", FontId::proportional(10.0), DIM);
                    for (k, t) in [(1, "YIELD SCU"), (2, "QUALITY"), (3, last)] {
                        let r = cell(ui, k, 16.0);
                        right(ui, r, t, FontId::proportional(10.0), DIM);
                    }
                });
            };
            let mut act = None;
            let mut shown = false;
            for (k, j) in self.jobs.iter_mut().enumerate().filter(|(_, j)| !j.yields.is_empty()) {
                let ready = j.ready_at <= now;
                if shown {
                    ui.add_space(8.0);
                }
                shown = true;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&j.station).size(13.5).color(TEXT));
                    ui.label(RichText::new(left_text(j.ready_at)).size(12.0).color(if ready { OK } else { DIM }));
                    if ready {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if discard_button(ui) {
                                act = Some((k, Act::Discard));
                            }
                        });
                    }
                });
                heads(ui, "SAVE");
                for l in j.yields.iter_mut() {
                    let known = st::material_of(&l.ore).is_some();
                    let on = l.stored || (known && l.pick);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let r = cell(ui, 0, 24.0);
                        // (a long name may use the empty start of the yield column)
                        let clip = r.with_max_x(r.right() + if known { 0.0 } else { 20.0 });
                        ui.painter().with_clip_rect(clip).text(r.left_center(), Align2::LEFT_CENTER, l.name(), FontId::proportional(if known { 13.5 } else { 11.5 }), if on { TEXT } else { DIM });
                        let r = cell(ui, 1, 24.0);
                        right(ui, r, &format!("{:.2}", l.scu), mono(), if on { TEXT } else { DIM });
                        let q = cell(ui, 2, 24.0);
                        let t = cell(ui, 3, 24.0);
                        if !known {
                            right(ui, t, "not crafted with", FontId::proportional(11.0), FAINT);
                        } else if l.stored {
                            right(ui, q, &l.quality, mono(), TEXT);
                            right(ui, t, "saved", FontId::proportional(11.0), OK);
                        } else {
                            let b = Rect::from_min_max(pos2(q.right() - 40.0, q.center().y - 10.0), pos2(q.right(), q.center().y + 10.0));
                            ui.painter().rect(b, CornerRadius::same(4), Color32::from_rgb(0x08, 0x0c, 0x12), Stroke::new(1.0_f32, BLUE_TXT.gamma_multiply(if l.pick { 0.7 } else { 0.3 })), egui::StrokeKind::Inside);
                            let edit = egui::TextEdit::singleline(&mut l.quality).frame(false).char_limit(4).margin(Margin::ZERO).horizontal_align(Align::Max).font(mono());
                            if ui.put(b.shrink2(Vec2::new(4.0, 2.0)), edit).on_hover_text(format!("{} quality, 200 to 1000", l.name())).changed() {
                                l.quality.retain(|c| c.is_ascii_digit());
                                self.store_note = None;
                            }
                            let c = Rect::from_min_max(pos2(t.right() - 18.0, t.top()), t.right_bottom());
                            if ui.put(c, egui::Checkbox::without_text(&mut l.pick)).on_hover_text("Save this ore").changed() {
                                self.store_note = None;
                            }
                        }
                    });
                }
                let n = j.saving();
                if !ready {
                    let t = if n > 0 { "Goes into Storage when you press Collected, once it's ready." } else { "Nothing ticked: none of it goes into Storage." };
                    ui.add(Label::new(RichText::new(t).size(12.0).color(DIM)).wrap());
                    continue;
                }
                let text = if n > 0 { format!("Collected: save {n} {} to Storage", ores(n)) } else { "Collected: nothing to save".into() };
                let button = egui::Button::new(RichText::new(text).size(14.0).color(OK)).fill(Color32::from_rgb(0x10, 0x34, 0x28)).min_size(Vec2::new(w, 28.0));
                if ui.add(button).clicked() {
                    act = Some((k, Act::Collect));
                }
            }
            if let Some((k, a)) = act {
                self.act(k, a);
            }
            if !shown {
                ui.add(Label::new(RichText::new("Start a job: its yield waits here, and goes into Storage when you've collected it.").size(12.0).color(DIM)).wrap());
            }
            self.note_line(ui);
        });
    }

    fn results_card(&mut self, ui: &mut Ui, fig: &Figures) {
        card(ui, |ui| {
            let mname = rc::method(&self.method).map(|m| m.name.clone()).unwrap_or_default();
            header(ui, "Results", |ui| {
                pill(ui, &mname, DIM, LINE2);
            });
            let Some(q) = fig.quotes.iter().find(|q| q.method.id == self.method).filter(|_| !self.batches.is_empty()) else {
                ui.label(RichText::new("Enter an ore amount.").size(13.0).color(DIM));
                return;
            };
            let rev = fig.revenue.get(&self.method).copied().unwrap_or(0.0);
            let profit = rev - q.cost as f64;
            let input: f64 = self.batches.iter().map(|b| b.scu).sum();
            let other_cost = {
                let (station, usage, inert) = self.job();
                let flipped = match usage {
                    Some(u) if u < 100.0 => None,
                    _ => Some(50.0),
                };
                rc::quote(&rc::Job { batches: &self.batches, inert_scu: inert, refinery: station.as_deref(), usage: flipped }, &self.method).map(|x| x.cost)
            };
            let items = [
                ("Time", big(q.duration.clone(), 20.0, TEXT)),
                ("Cost", big(format!("{} aUEC", money(q.cost as f64)), 20.0, TEXT)),
                ("Yield", big(format!("{:.2} SCU", q.yield_scu), 20.0, TEXT)),
                ("Revenue", big(money(rev), 20.0, TEXT)),
                ("Profit", big(money(profit), 20.0, if profit >= 0.0 { OK } else { BAD })),
            ];
            let r = ui.scope(|ui| kv_grid(ui, 5, &items)).response;
            if let Some(c) = other_cost {
                r.on_hover_text(format!("Cost at the other usage level: {} aUEC", money(c as f64)));
            }
            let ready = crate::now_secs() + q.seconds;
            let ready_txt = {
                let (_, _, d_now, _, _) = crate::session::local_parts(crate::now_secs());
                let (_, _, d_rdy, _, _) = crate::session::local_parts(ready);
                if d_now == d_rdy { crate::session::clock(ready) } else { format!("{} {}", crate::session::weekday(ready), crate::session::clock(ready)) }
            };
            ui.label(RichText::new(format!("Average yield {:.0} %  ·  Ready ~{} if started now", q.yield_scu / input.max(0.01) * 100.0, ready_txt)).size(11.5).color(DIM));
        });
    }

    fn compare_card(&mut self, ui: &mut Ui, fig: &Figures) {
        if self.batches.is_empty() {
            return;
        }
        card(ui, |ui| {
            header(ui, "Compare all methods", |_| {});
            let rows: Vec<(&rc::Quote, f64)> = fig.quotes.iter().map(|q| (q, fig.revenue.get(&q.method.id).copied().unwrap_or(0.0) - q.cost as f64)).collect();
            // the best of each column (first on ties, by time)
            let mut by_time: Vec<&(&rc::Quote, f64)> = rows.iter().collect();
            by_time.sort_by(|a, b| a.0.seconds_exact.total_cmp(&b.0.seconds_exact));
            let pick = |f: &dyn Fn(&(&rc::Quote, f64)) -> f64, min: bool| -> String {
                let mut best: Option<(&(&rc::Quote, f64), f64)> = None;
                for r in &by_time {
                    let v = f(r);
                    if best.map(|(_, b)| if min { v < b - 1e-9 } else { v > b + 1e-9 }).unwrap_or(true) {
                        best = Some((r, v));
                    }
                }
                best.map(|(r, _)| r.0.method.id.clone()).unwrap_or_default()
            };
            let badges = [
                (pick(&|r| r.0.seconds_exact, true), "Fastest"),
                (pick(&|r| r.0.cost as f64, true), "Cheapest"),
                (pick(&|r| r.0.yield_scu, false), "Best yield"),
                (pick(&|r| r.1, false), "Best profit"),
            ];
            let mut sorted = rows.clone();
            match self.sort {
                Sort::Time => sorted.sort_by(|a, b| a.0.seconds_exact.total_cmp(&b.0.seconds_exact)),
                Sort::Cost => sorted.sort_by(|a, b| a.0.cost.cmp(&b.0.cost)),
                Sort::Yield => sorted.sort_by(|a, b| b.0.yield_scu.total_cmp(&a.0.yield_scu)),
                Sort::Profit => sorted.sort_by(|a, b| b.1.total_cmp(&a.1)),
            }
            let w = ui.available_width();
            let cols = [w * 0.40, w * 0.16, w * 0.14, w * 0.13, w * 0.17];
            // header row: click to sort
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (k, (name, s)) in [("Method", None), ("Time", Some(Sort::Time)), ("Cost", Some(Sort::Cost)), ("Yield", Some(Sort::Yield)), ("Profit", Some(Sort::Profit))].iter().enumerate() {
                    let on = s.map(|s| s == self.sort).unwrap_or(false);
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(cols[k], 16.0), if s.is_some() { Sense::click() } else { Sense::hover() });
                    let al = if k == 0 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
                    let at = if k == 0 { r.left_center() } else { r.right_center() - Vec2::new(6.0, 0.0) };
                    ui.painter().text(at, al, name.to_uppercase(), FontId::proportional(10.0), if on { BLUE_TXT } else { DIM });
                    if let (Some(s), true) = (s, resp.clicked()) {
                        self.sort = *s;
                    }
                }
            });
            for (q, profit) in sorted {
                let selected = q.method.id == self.method;
                let resp = Frame::new()
                    .fill(if selected { Color32::from_rgb(0x12, 0x22, 0x30) } else { Color32::TRANSPARENT })
                    .stroke(Stroke::new(1.0_f32, if selected { BLUE_TXT } else { Color32::TRANSPARENT }))
                    .corner_radius(CornerRadius::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let short = q.method.name.split(' ').next().unwrap_or("").to_string();
                            let (r, _) = ui.allocate_exact_size(Vec2::new(cols[0], 24.0), Sense::hover());
                            let p = ui.painter();
                            let g = p.layout_no_wrap(short, FontId::proportional(13.5), TEXT);
                            let mut x = r.left() + 4.0;
                            p.galley(pos2(x, r.center().y - g.size().y / 2.0), g.clone(), TEXT);
                            x += g.size().x + 6.0;
                            for (id, tag) in &badges {
                                if *id == q.method.id {
                                    let tg = p.layout_no_wrap(tag.to_string(), FontId::proportional(9.5), OK);
                                    let br = Rect::from_min_size(pos2(x, r.center().y - 7.0), Vec2::new(tg.size().x + 10.0, 14.0));
                                    p.rect(br, CornerRadius::same(7), Color32::from_rgb(0x0e, 0x24, 0x1c), Stroke::new(1.0_f32, OK), egui::StrokeKind::Inside);
                                    p.galley(pos2(br.left() + 5.0, br.center().y - tg.size().y / 2.0), tg, OK);
                                    x = br.right() + 4.0;
                                }
                            }
                            let vals = [q.duration.clone(), money(q.cost as f64), format!("{:.2}", q.yield_scu), money(profit)];
                            for (k, v) in vals.iter().enumerate() {
                                let (r, _) = ui.allocate_exact_size(Vec2::new(cols[k + 1], 24.0), Sense::hover());
                                let col = if k == 3 { if profit >= 0.0 { OK } else { BAD } } else { TEXT };
                                ui.painter().text(r.right_center() - Vec2::new(6.0, 0.0), Align2::RIGHT_CENTER, v, FontId::monospace(12.5), col);
                            }
                        });
                    })
                    .response
                    .interact(Sense::click());
                if resp.on_hover_text("Use this method").clicked() {
                    self.method = q.method.id.clone();
                }
            }
        });
    }

    fn breakdown_card(&mut self, ui: &mut Ui, fig: &Figures) {
        let Some(q) = fig.quotes.iter().find(|q| q.method.id == self.method).filter(|_| !self.batches.is_empty()) else { return };
        card(ui, |ui| {
            header(ui, &format!("Breakdown · {}", q.method.name.split(' ').next().unwrap_or("")), |_| {});
            let w = ui.available_width();
            let cols = [w * 0.30, w * 0.26, w * 0.14, w * 0.14, w * 0.16];
            let row = |ui: &mut Ui, vals: [(String, Color32); 5], head: bool| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (k, (v, c)) in vals.iter().enumerate() {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(cols[k], if head { 16.0 } else { 22.0 }), Sense::hover());
                        let f = if head { FontId::proportional(10.0) } else if k == 0 { FontId::proportional(13.5) } else { FontId::monospace(12.5) };
                        if k == 0 {
                            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, v, f, *c);
                        } else {
                            ui.painter().text(r.right_center() - Vec2::new(6.0, 0.0), Align2::RIGHT_CENTER, v, f, *c);
                        }
                    }
                });
            };
            row(ui, [("ORE".into(), DIM), ("SCU IN > OUT".into(), DIM), ("BONUS".into(), DIM), ("TIME".into(), DIM), ("REVENUE".into(), DIM)], true);
            for l in &q.lines {
                let (price, live) = self.price(&l.ore);
                let bonus = if l.bonus > 0.0 { format!("+{:.0} %", l.bonus) } else if l.bonus < 0.0 { format!("−{:.0} %", -l.bonus) } else { "0 %".into() };
                let bc = if l.bonus > 0.0 { OK } else if l.bonus < 0.0 { BAD } else { DIM };
                ui.scope(|ui| {
                    row(
                        ui,
                        [
                            (ore_name(&l.ore), if l.bonus < 0.0 { BAD } else { TEXT }),
                            (format!("{:.2} > {:.2}", l.scu, l.yield_scu), TEXT),
                            (bonus, bc),
                            (rc::format_duration(l.seconds), TEXT),
                            (money((l.yield_scu * price).floor()), TEXT),
                        ],
                        false,
                    )
                })
                .response
                .on_hover_text(format!("{} aUEC per SCU ({})", money(price), if live { "UEX live" } else { "snapshot" }));
            }
            if q.idle_seconds > 0.0 {
                let without = q.seconds_exact - q.idle_seconds;
                let share = q.idle_seconds / q.seconds_exact.max(1.0) * 100.0;
                let over = without > 0.0 && q.idle_seconds / without > 0.10;
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Inert / idle adds {} ({share:.1} % of the time)", rc::format_duration(q.idle_seconds))).size(12.0).color(if over { BAD } else { DIM }))
                    .on_hover_text(format!("Without it: {}", rc::format_duration(without)));
            }
        });
    }

    fn station_card(&mut self, ui: &mut Ui, here_tag: &dyn Fn(&str) -> &'static str) {
        card(ui, |ui| {
            let tag = self.station.as_deref().map(here_tag).unwrap_or("");
            header(ui, "Refinery", |ui| {
                if tag.contains("arriving") {
                    pill(ui, "Arriving", BLUE_TXT, LINE2);
                } else if tag.contains("here") {
                    pill(ui, "Here", OK, OK_LINE);
                }
            });
            match self.station.as_deref().and_then(rc::refinery) {
                None => {
                    ui.label(RichText::new("No station: yields without a bonus.").size(12.5).color(DIM));
                }
                Some(r) => {
                    let place = crate::refinery::all().iter().find(|x| x.id == r.id).map(|x| crate::resources::place_name(&x.place)).unwrap_or_else(|| r.name.clone());
                    ui.label(big(place, 15.0, TEXT));
                    let mut list: Vec<(&String, f64)> = r.yield_bonus_pct.iter().filter(|(_, v)| **v != 0.0).map(|(k, v)| (k, *v)).collect();
                    list.sort_by(|a, b| b.1.total_cmp(&a.1).then(ore_name(a.0).cmp(&ore_name(b.0))));
                    for (ore, v) in list {
                        let in_batch = self.batches.iter().any(|b| &b.ore == ore);
                        let unlisted = r.observed_but_not_listed_in_game.contains_key(ore.as_str());
                        Frame::new().stroke(Stroke::new(1.0_f32, if in_batch { BLUE_TXT } else { Color32::TRANSPARENT })).corner_radius(CornerRadius::same(4)).inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}{}", ore_name(ore), if unlisted { " †" } else { "" })).size(13.0).color(if in_batch { TEXT } else { DIM }));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(if v > 0.0 { format!("+{v:.0} %") } else { format!("−{:.0} %", -v) }).size(12.0).monospace().color(if v > 0.0 { OK } else { BAD }));
                                });
                            });
                        });
                    }
                    ui.label(RichText::new("Other ores: no bonus").size(10.5).color(FAINT));
                    if !r.observed_but_not_listed_in_game.is_empty() {
                        ui.label(RichText::new("† applied in game but not shown on its bonus screen").size(10.5).color(FAINT));
                    }
                }
            }
            if !self.jobs.is_empty() {
                ui.add_space(6.0);
                ui.label(label("Jobs"));
                self.job_rows(ui);
            }
        });
    }

    fn best_card(&mut self, ui: &mut Ui) {
        if self.batches.is_empty() {
            return;
        }
        card(ui, |ui| {
            header(ui, "Best stations", |_| {});
            let mut ores: Vec<String> = Vec::new();
            for b in &self.batches {
                if !ores.contains(&b.ore) {
                    ores.push(b.ore.clone());
                }
            }
            let refs = &rc::data().refineries;
            for o in &ores {
                let mut list: Vec<(f64, &rc::Refinery)> = refs.iter().map(|r| (rc::bonus_pct(Some(&r.id), o), r)).filter(|(b, _)| *b > 0.0).collect();
                list.sort_by(|a, b| b.0.total_cmp(&a.0));
                ui.horizontal(|ui| {
                    ui.label(label(&ore_name(o)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if list.is_empty() {
                            ui.label(RichText::new("no station gives a bonus").size(11.0).color(FAINT));
                            return;
                        }
                        for (b, r) in list.iter().take(3).rev() {
                            if ui.add(egui::Button::new(RichText::new(format!("{} +{b:.0}", short_station(&r.name))).size(11.0).color(TEXT)).frame(false)).on_hover_text("Select this station").clicked() {
                                self.station_auto = false;
                                self.station = Some(r.id.clone());
                            }
                        }
                    });
                });
                let third = list.get(2).map(|x| x.0);
                let more = third.map(|t| list.iter().skip(3).filter(|x| (x.0 - t).abs() < 1e-9).count()).unwrap_or(0);
                if more > 0 {
                    ui.label(RichText::new(format!("+{more} more at +{:.0} %", third.unwrap_or(0.0))).size(10.5).color(FAINT));
                }
            }
            // stations that boost several of the batch's ores
            if ores.len() > 1 {
                let mut multi: Vec<(usize, &rc::Refinery)> = refs.iter().map(|r| (ores.iter().filter(|o| rc::bonus_pct(Some(&r.id), o) > 0.0).count(), r)).filter(|(n, _)| *n >= 2).collect();
                multi.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
                for (n, r) in multi.iter().take(2) {
                    ui.label(RichText::new(format!("{} boosts {n} of {} batch ores", short_station(&r.name), ores.len())).size(12.0).color(WARN));
                }
            }
            // the whole batch at every station, with this method
            ui.add_space(6.0);
            ui.label(label(&format!("Whole batch ({})", rc::method(&self.method).map(|m| m.name.split(' ').next().unwrap_or("")).unwrap_or(""))));
            let (_, usage, inert) = self.job();
            let mut ranked: Vec<(f64, &rc::Refinery)> = refs
                .iter()
                .filter_map(|r| {
                    let q = rc::quote(&rc::Job { batches: &self.batches, inert_scu: inert, refinery: Some(&r.id), usage }, &self.method)?;
                    Some((self.revenue_of(&q) - q.cost as f64, r))
                })
                .collect();
            ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
            let base = self.station.as_deref().and_then(|s| ranked.iter().find(|(_, r)| r.id == s).map(|x| x.0)).unwrap_or_else(|| {
                rc::quote(&rc::Job { batches: &self.batches, inert_scu: inert, refinery: None, usage }, &self.method).map(|q| self.revenue_of(&q) - q.cost as f64).unwrap_or(0.0)
            });
            let n = if self.show_all_stations { ranked.len() } else { 3 };
            for (p, r) in ranked.iter().take(n) {
                let sel = self.station.as_deref() == Some(r.id.as_str());
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(short_station(&r.name)).size(13.0).color(if sel { BLUE_TXT } else { TEXT })).frame(false)).on_hover_text("Select this station").clicked() {
                        self.station_auto = false;
                        self.station = Some(r.id.clone());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let d = p - base;
                        let (txt, c) = if sel { ("selected".to_string(), DIM) } else if d.abs() < 0.5 { ("±0".to_string(), DIM) } else if d > 0.0 { (format!("+{}", money(d)), OK) } else { (money(d), BAD) };
                        ui.label(RichText::new(txt).size(11.5).color(c));
                        ui.label(RichText::new(money(*p)).size(12.5).monospace().color(TEXT));
                    });
                });
            }
            if ui.add(egui::Button::new(RichText::new(if self.show_all_stations { "Show top 3" } else { "Show all" }).size(11.0).color(DIM)).frame(false)).clicked() {
                self.show_all_stations = !self.show_all_stations;
            }
        });
    }
}

// ---------------------------------------------------------------- jobs (also in the live window)

fn left_text(ready_at: u64) -> String {
    let now = crate::now_secs();
    if ready_at <= now {
        return "ready".into();
    }
    let s = ready_at - now;
    if s >= 3600 { format!("{}h {:02}m", s / 3600, s % 3600 / 60) } else if s >= 60 { format!("{}m {:02}s", s / 60, s % 60) } else { format!("{s}s") }
}

fn ores(n: usize) -> &'static str {
    if n == 1 { "ore" } else { "ores" }
}

fn discard_button(ui: &mut Ui) -> bool {
    ui.add(egui::Button::new(RichText::new("Discard").size(12.0).color(DIM)).frame(false)).on_hover_text("Clear this job without saving anything to Storage (you sold it, say)").clicked()
}

impl RefineryUi {
    /// Each job with its time; a finished one with Collected and Discard.
    fn job_rows(&mut self, ui: &mut Ui) {
        let now = crate::now_secs();
        let mut act = None;
        for (k, j) in self.jobs.iter_mut().enumerate() {
            let ready = j.ready_at <= now;
            ui.horizontal(|ui| {
                ui.label(RichText::new(&j.station).size(14.0).color(TEXT));
                if !ready {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(left_text(j.ready_at)).size(14.0).color(TEXT)));
                    return;
                }
                ui.label(RichText::new("ready").size(13.0).color(OK));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if discard_button(ui) {
                        act = Some((k, Act::Discard));
                    }
                    let n = j.saving();
                    let tip = if n > 0 { format!("Saves {n} {} to Storage and clears the job", ores(n)) } else { "Clears the job (it has nothing to save to Storage)".into() };
                    if ui.add(egui::Button::new(RichText::new("Collected").size(13.0).color(OK)).fill(Color32::from_rgb(0x10, 0x34, 0x28))).on_hover_text(tip).clicked() {
                        act = Some((k, Act::Collect));
                    }
                });
            });
            // Collected, but an ore has no quality yet: ask for it here
            if self.asking.as_ref().is_some_and(|(s, r)| *s == j.station && *r == j.ready_at) {
                for l in j.yields.iter_mut().filter(|l| l.open() && l.pick) {
                    let Some(range) = st::material_of(&l.ore).and_then(|m| st::qualities(&m)) else { continue };
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(RichText::new(format!("{} · {:.2} SCU", l.name(), l.scu)).size(12.5).color(DIM));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let edit = egui::TextEdit::singleline(&mut l.quality).desired_width(40.0).char_limit(4).hint_text("quality");
                            if ui.add(edit).on_hover_text(format!("{} quality, {} to {}", l.name(), range.start(), range.end())).changed() {
                                l.quality.retain(|c| c.is_ascii_digit());
                            }
                        });
                    });
                }
            }
        }
        if let Some((k, a)) = act {
            self.act(k, a);
        }
    }

    /// The live window's Jobs card (top of the right column), while jobs run or wait.
    pub fn jobs_card(&mut self, ui: &mut Ui) {
        let now = crate::now_secs();
        let just = self.gone.last().is_some_and(|g| now < g.at + SHOW_GONE);
        if self.jobs.is_empty() && !just {
            return;
        }
        card(ui, |ui| {
            header(ui, "Refinery jobs", |_| {});
            self.job_rows(ui);
            if just || self.asking.is_some() {
                self.note_line(ui);
            }
        });
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screenshot_fills_in_the_job_and_its_countdown() {
        let mut r = RefineryUi::load();
        (r.no_save, r.live_prices) = (true, false);
        r.jobs.clear();
        let shot = tr::Reading::sample(tr::Kind::Setup, 0);
        assert!(shot.notes.is_empty(), "{:?}", shot.notes);
        r.use_setup(&shot);
        assert_eq!((r.station.as_deref(), r.method.as_str(), r.inert.as_str(), r.usage.as_str()), (Some("mic-l1"), "dinyx", "3.34", "632"));
        // the calculator agrees with the terminal: 4h 41m and 149 aUEC
        let f = r.figures();
        let q = f.quotes.iter().find(|q| q.method.id == "dinyx").unwrap();
        println!("calculator: {} {} aUEC {:?}", q.duration, q.cost, q.lines.iter().map(|l| l.yield_scu).collect::<Vec<_>>());
        assert!((q.seconds_exact - 16_860.0).abs() < 240.0, "{}", q.duration);
        let mut y = YieldLine::of(q);
        fill_qualities(&mut y, &q.lines, &mut r.qualities);
        assert_eq!(y.iter().map(|l| l.quality.as_str()).collect::<Vec<_>>(), ["504", "665", "318", "511", "614"]);
        // the order once it's running: one countdown, however many pictures of it
        let now = crate::now_secs();
        assert!(!r.use_processing(&tr::Reading::sample(tr::Kind::Processing, now - 600)));
        r.jobs[0].yields[0].stored = true;
        assert!(r.use_processing(&tr::Reading::sample(tr::Kind::Processing, now - 540)));
        assert_eq!((r.jobs.len(), r.jobs[0].ready_at, r.jobs[0].yields[0].stored), (1, now - 540 + 16_860, true));
        assert_eq!((r.jobs[0].station.as_str(), r.jobs[0].yields[2].quality.as_str(), r.jobs[0].yields[2].scu), ("MIC-L1", "318", 9.69));
        // the same load again, hours later, is another job
        assert!(!r.use_processing(&tr::Reading::sample(tr::Kind::Processing, now - 540 - 20_000)));
        assert_eq!(r.jobs.len(), 2);
    }

    #[test]
    fn a_completed_order_goes_to_storage_once() {
        let mut r = RefineryUi::load();
        (r.no_save, r.live_prices) = (true, false);
        r.jobs.clear();
        let held = |m: &str, q| st::held(&st::stacks(), m, q);
        let shot = tr::Reading::sample_completed(5);
        // not among the jobs: it goes in as the terminal has it
        let (said, _) = r.use_completed(&shot);
        assert_eq!(said, "MIC-L5: 10 ores saved to Storage.");
        assert_eq!((held("Corundum", 504), held("Aslarite", 287), held("Agricium", 588), r.jobs.len()), (7.76, 4.11, 0.2, 0));
        // the same picture again isn't another load
        r.reads += 1;
        assert!(r.use_completed(&shot).0.contains("isn't saved again"));
        assert_eq!(held("Corundum", 504), 7.76);
        // undone, its countdown is back; reading it again collects that one, with the terminal's amounts
        r.undo();
        assert_eq!((held("Corundum", 504), r.jobs.len()), (0.0, 1));
        r.jobs[0].yields.reverse();
        r.jobs[0].yields[9].scu = 7.75;
        r.jobs[0].yields[9].quality.clear();
        r.jobs.push(RunningJob { station: "MIC-L1".into(), ..r.jobs[0].clone() });
        r.use_completed(&shot);
        assert_eq!((held("Corundum", 504), r.jobs.len(), r.jobs[0].station.as_str()), (7.76, 1, "MIC-L1"));
        r.undo();
        // a countdown with the line that's out of view: that's the job, and the line is saved with it
        let mut hidden = r.jobs[1].yields[0].clone();
        (hidden.ore, hidden.scu, hidden.quality, hidden.stored) = ("quartz".into(), 0.15, "431".into(), false);
        r.jobs[1].yields.insert(0, hidden);
        r.use_completed(&shot);
        assert_eq!((held("Quartz", 431), held("Corundum", 504), r.jobs.len()), (0.15, 7.76, 1));
        r.undo();
        let at = r.jobs.iter().position(|j| j.yields.len() == 11).unwrap();
        r.jobs[at].yields.remove(0);
        // saved without that line, then read whole: not saved twice
        r.use_completed(&shot);
        r.reads += 1;
        let mut whole = shot.clone();
        whole.rows.insert(0, tr::Row { quality: Some(287), yields: Some(9), ..shot.rows[0].clone() });
        assert!(r.use_completed(&whole).0.contains("Undo first"));
        assert_eq!(held("Corundum", 504), 7.76);
        r.undo();
        // the same ores in other amounts are another order
        r.jobs[0].yields[0].scu += 3.0;
        r.jobs[1].yields[0].scu += 3.0;
        r.use_completed(&shot);
        assert_eq!(r.jobs.len(), 2);
        r.undo();
    }

    #[test]
    fn several_orders_are_saved_each_to_its_own_job() {
        let mut r = RefineryUi::load();
        (r.no_save, r.live_prices) = (true, false);
        r.jobs.clear();
        let held = |m: &str, q| st::held(&st::stacks(), m, q);
        let was = (held("Corundum", 604), held("Agricium", 688));
        // two orders just alike and a third a little smaller, on one screen; two of them have countdowns
        let mut a = tr::Reading::sample_completed(5);
        // (the tests share one storage: these qualities are this one's own)
        a.rows.iter_mut().for_each(|x| x.quality = x.quality.map(|q| q + 100));
        let mut b = a.clone();
        b.rows[0].yields = Some(770);
        let job = |x: &tr::Reading| RunningJob { station: "MIC-L5".into(), ready_at: 5, announced: true, yields: read_yields(x) };
        r.jobs = vec![job(&a), job(&b), RunningJob { station: "MIC-L1".into(), ..job(&a) }];
        r.reads = 1;
        let list = [b.clone(), a.clone(), a.clone()];
        let (said, _) = r.save_all(&list);
        assert_eq!(said, "3 orders saved to Storage.");
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(near(held("Corundum", 604) - was.0, 7.70 + 7.76 * 2.0), "{}", held("Corundum", 604));
        assert_eq!(r.jobs.iter().map(|j| j.station.as_str()).collect::<Vec<_>>(), ["MIC-L1"]);
        // read again: none of them a second time
        r.reads = 2;
        assert!(r.save_all(&list).0.starts_with("0 orders saved"));
        // Undo takes them back one by one
        for left in [15.46, 7.70, 0.0] {
            r.undo();
            assert!(near(held("Corundum", 604) - was.0, left), "{left}");
        }
        assert!(near(held("Agricium", 688), was.1));
    }

    #[test]
    fn figures_and_prices() {
        let mut r = RefineryUi::load();
        r.batches = vec![rc::Batch { ore: "quartz".into(), scu: 12.4 }, rc::Batch { ore: "iron".into(), scu: 6.1 }, rc::Batch { ore: "laranite".into(), scu: 4.2 }];
        r.inert = "1,20".into(); // comma decimal accepted
        r.usage = "80".into();
        r.station = Some("arc-l1".into());
        r.live_prices = false;
        r.method = "cormack".into();
        let f = r.figures();
        let q = f.quotes.iter().find(|q| q.method.id == "cormack").unwrap();
        // the mock-up's job: 3m 46s, 319 aUEC, 7.56 SCU (each ore floored, then summed, as the
        // game does; the mock-up showed 7.57), revenue 36,226 (snapshot prices)
        assert_eq!((q.duration.as_str(), q.cost, q.yield_scu), ("3m 46s", 319, 7.56));
        assert_eq!(f.revenue["cormack"], 36226.0);
        assert_eq!(money(1234567.0), "1,234,567");
        assert_eq!(uex_name("aluminium"), "aluminum");
        assert_eq!(uex_name("raw-ice"), "pressurized ice");
    }

    #[test]
    fn ticked_ores_go_to_storage_with_their_quality() {
        let batch = |ore: &str, scu| rc::Batch { ore: ore.into(), scu };
        let batches = [batch("aluminium", 10.0), batch("iron", 6.1), batch("construction-rubble", 4.0)];
        let q = rc::quote(&rc::Job { batches: &batches, inert_scu: 0.0, refinery: None, usage: None }, "cormack").unwrap();
        let mut y = YieldLine::of(&q);
        // every open ore needs a quality from 200 to 1000
        assert_eq!(to_store(&y, "Refinery").unwrap_err(), "Enter a quality from 200 to 1000 for Aluminum.");
        y[0].quality = "1001".into();
        assert!(to_store(&y, "Refinery").is_err());
        y[0].quality = "1000".into();
        y[1].quality = "199".into();
        assert!(to_store(&y, "Refinery").is_err());
        // an unticked one doesn't; the rubble is never asked about
        y[1].pick = false;
        assert_eq!(to_store(&y, "MIC-L1").unwrap(), [st::stack("Aluminum", 1000, q.lines[0].yield_scu).at("MIC-L1")]);
        // once saved it can't be saved again, and the other one still can
        y[0].stored = true;
        assert_eq!(to_store(&y, "Refinery").unwrap_err(), "Tick at least one ore.");
        y[1].pick = true;
        y[1].quality = "200".into();
        assert_eq!(to_store(&y, "Refinery").unwrap(), [st::stack("Iron", 200, q.lines[1].yield_scu)]);
    }

    #[test]
    fn the_three_scraps_come_out_as_one_material() {
        let batches = ["construction-pieces", "iron", "construction-rubble", "construction-salvage", "raw-ice"].map(|o| rc::Batch { ore: o.into(), scu: 10.0 });
        let q = rc::quote(&rc::Job { batches: &batches, inert_scu: 0.0, refinery: None, usage: None }, "cormack").unwrap();
        let y = YieldLine::of(&q);
        assert_eq!(y.iter().map(|l| l.name()).collect::<Vec<_>>(), ["Construction Materials", "Iron", "Pressurized Ice"]);
        let sum = q.lines[0].yield_scu + q.lines[2].yield_scu + q.lines[3].yield_scu;
        assert!((y[0].scu - sum).abs() < 1e-9 && !y[0].open());
    }

    #[test]
    fn saving_by_clicking() {
        let mut r = RefineryUi::load();
        r.no_save = true;
        let line = |ore: &str, quality: &str, pick| YieldLine { ore: ore.into(), scu: 1.5, quality: quality.into(), pick, stored: false };
        let job = |ready_at, yields| RunningJob { station: "MIC-L1".into(), ready_at, announced: true, yields };
        let held = |m: &str| st::held(&st::stacks(), m, 1000);
        let screen = super::super::clicks::Screen::new();
        // still refining: nothing to press yet
        r.jobs = vec![job(crate::now_secs() + 500, vec![line("tin", "1000", true), line("torite", "1000", false)])];
        let seen = screen.read(&mut |u| r.yield_card(u));
        assert!(!seen.iter().any(|t| t.starts_with("Collected") || t == "Discard"), "{seen:?}");
        // ready: Collected saves the ticked ore and clears the job
        r.jobs[0].ready_at = 5;
        screen.click("Collected: save 1 ore to Storage", &mut |u| r.yield_card(u));
        assert_eq!((held("Tin"), held("Torite"), r.jobs.len()), (1.5, 0.0, 0));
        // Undo brings the job back and takes the ore out again
        screen.click("Undo", &mut |u| r.yield_card(u));
        assert_eq!((held("Tin"), r.jobs.len(), r.jobs[0].saving()), (0.0, 1, 1));
        assert!(!screen.read(&mut |u| r.yield_card(u)).iter().any(|t| t == "Undo"), "once");
    }

    /// The live window's card, where a finished job's x used to drop its yield.
    #[test]
    fn collected_in_the_live_window_saves_the_yield() {
        let mut r = RefineryUi::load();
        r.no_save = true;
        let line = |ore: &str, quality: &str| YieldLine { ore: ore.into(), scu: 2.5, quality: quality.into(), pick: true, stored: false };
        let held = |m: &str| st::held(&st::stacks(), m, 900);
        let screen = super::super::clicks::Screen::new();
        // a quality is missing: nothing saved, the job stays and asks
        r.jobs = vec![RunningJob { station: "MIC-L2".into(), ready_at: 5, announced: true, yields: vec![line("titanium", "900"), line("tungsten", ""), line("construction-rubble", "")] }];
        screen.click("Collected", &mut |u| r.jobs_card(u));
        assert_eq!((r.jobs.len(), held("Titanium"), held("Tungsten")), (1, 0.0, 0.0));
        let seen = screen.read(&mut |u| r.jobs_card(u));
        assert!(seen.iter().any(|t| t.starts_with("Enter a quality") && t.contains("Tungsten")) && seen.iter().any(|t| t == "Tungsten · 2.50 SCU"), "{seen:?}");
        r.jobs[0].yields[1].quality = "900".into();
        screen.click("Collected", &mut |u| r.jobs_card(u));
        assert_eq!((r.jobs.len(), held("Titanium"), held("Tungsten")), (0, 2.5, 2.5));
        assert!(st::stacks().iter().any(|s| s.material == "Titanium" && s.quality == 900 && s.place == "MIC-L2"), "where the job was");
        // the card stays a while to say so, with Undo
        assert!(screen.read(&mut |u| r.jobs_card(u)).iter().any(|t| t == "MIC-L2: 2 ores saved to Storage."));
        // some of it used meanwhile: Undo takes nothing
        st::take(&[st::stack("Tungsten", 900, 1.0)]).unwrap();
        screen.click("Undo", &mut |u| r.jobs_card(u));
        assert_eq!((r.jobs.len(), held("Titanium"), held("Tungsten")), (0, 2.5, 1.5));
        st::add(&[st::stack("Tungsten", 900, 1.0).at("MIC-L2")]).unwrap();
        screen.click("Undo", &mut |u| r.jobs_card(u));
        assert_eq!((r.jobs.len(), held("Titanium"), held("Tungsten")), (1, 0.0, 0.0));
        // Discard saves nothing, and can be undone too
        screen.click("Discard", &mut |u| r.jobs_card(u));
        assert_eq!((r.jobs.len(), held("Titanium")), (0, 0.0));
        screen.click("Undo", &mut |u| r.jobs_card(u));
        assert_eq!((r.jobs.len(), held("Titanium")), (1, 0.0));
        // a job from before yields were kept just clears
        r.jobs[0].yields.clear();
        screen.click("Collected", &mut |u| r.jobs_card(u));
        assert!(r.jobs.is_empty());
        r.gone.last_mut().unwrap().at = 5;
        assert!(screen.read(&mut |u| r.jobs_card(u)).is_empty(), "gone after a minute");
    }

    #[test]
    fn jobs_saved_before_storage_still_load() {
        let j: RunningJob = serde_json::from_str(r#"{"station":"MIC-L1","ready_at":5,"announced":true}"#).unwrap();
        assert!(j.yields.is_empty());
    }
}
