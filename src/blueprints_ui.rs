//! The Blueprints view (top-bar pill): blueprints you own by type, the ones you're missing, and
//! what each takes to craft. Three columns like the Refinery view: types · list · details.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use super::*;
use crate::blueprints::{self as bp, Bp, Owned, Store};
use crate::craft_plan as cp;
use crate::storage as st;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Owned,
    Can,    // owned, and your storage has the materials
    Almost, // owned, and one material short
    Missing,
    All,
}

/// Group filter: one of bp::GROUPS, or names the catalog doesn't know.
#[derive(Clone, PartialEq)]
enum Pick {
    All,
    Group(usize, Option<String>), // group, optional type label
    Unknown,
}

pub struct BlueprintsUi {
    pub open: bool,
    pictures: crate::pictures::Pictures,
    store: Arc<Mutex<Store>>,
    pick: Pick,
    tab: Tab,
    az: bool,
    search: String,
    receivable_only: bool,
    show_hidden: bool,
    selected: Option<String>, // key: catalog id, or raw:<name>
    ticked: BTreeSet<String>,
    month: usize, // 0 = no month
    year: String,
    file: String,
    message: Option<(String, bool)>,
    /// the missions view: which blueprint's missions, the picked mission, its tab and variant
    missions_of: Option<String>,
    mission: Option<usize>,
    mission_tab: u8,
    variant: usize,
    /// the craft view: which blueprint, how many, the quality typed per material (kept between
    /// sessions) and the text in each slot's quality field
    craft_of: Option<String>,
    make: u32,
    qualities: std::collections::HashMap<String, u32>,
    q_text: Vec<String>,
    /// where you're crafting ("" = what has no location): only what's kept there counts, and is used
    craft_at: String,
    /// the quality clicked for a material whose quality changes nothing in this item
    picked: std::collections::HashMap<String, u32>,
    /// what the last "Subtract materials" took, for Undo, and what it says
    storage: storage_ui::StorageUi,
    taken: Option<Vec<st::Stack>>,
    craft_note: Option<(String, Color32)>,
    /// the craft list, and its entry as it was before the last "Subtract materials"
    list: craft_list_ui::CraftListUi,
    unlisted: Option<(usize, cp::Entry)>,
    /// what your storage can make of what you own (by id), and what that was worked out from
    can: (Vec<st::Stack>, BTreeSet<String>, std::collections::HashMap<String, cp::Can>),
    /// the ones you own that are one material short (by id), and the material picked to see only its own
    almost: std::collections::HashMap<String, cp::Almost>,
    short_of: Option<String>,
}

/// One line of the list.
struct Row<'a> {
    key: String,
    bp: Option<&'a Bp>,
    owned: Option<Owned>,
    hidden: bool,
}

impl Row<'_> {
    fn name(&self) -> &str {
        self.bp.map(|b| b.name.as_str()).or(self.owned.as_ref().map(|o| o.name.as_str())).unwrap_or("")
    }

    /// As it's shown: without an ammo item's "(15 cap)".
    fn shown(&self) -> &str {
        bp::shown_name(self.name())
    }
}

pub fn craft_time(s: u32) -> String {
    match s {
        0 => "—".into(),
        s if s < 60 => format!("{s} s"),
        s if s < 3600 => if s % 60 == 0 { format!("{} min", s / 60) } else { format!("{} min {} s", s / 60, s % 60) },
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

fn received(o: &Owned) -> String {
    let d = bp::show_date(&o.date);
    match (o.from_log(), d.is_empty()) {
        (true, false) => format!("{d} · from your game log"),
        (true, true) => "from your game log".into(),
        (false, false) => format!("added by you, {d}"),
        (false, true) => "added by you".into(),
    }
}

impl BlueprintsUi {
    pub fn new() -> Self {
        Self::with(bp::start())
    }

    fn with(store: Arc<Mutex<Store>>) -> Self {
        let home = std::env::var_os("HOME").or(std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_default();
        BlueprintsUi {
            pictures: Default::default(),
            open: std::env::var("SC_NETMON_VIEW").map(|v| v.starts_with("blueprints")).unwrap_or(false),
            store,
            pick: Pick::All,
            tab: Tab::Owned,
            az: false,
            search: String::new(),
            receivable_only: true,
            show_hidden: false,
            selected: None,
            ticked: BTreeSet::new(),
            month: 0,
            year: String::new(),
            file: home.join("star-panel-blueprints.json").to_string_lossy().to_string(),
            message: None,
            missions_of: None,
            mission: None,
            mission_tab: std::env::var("SC_NETMON_MISSION_TAB").ok().and_then(|v| v.parse().ok()).unwrap_or(0), // (screenshots)
            variant: 0,
            craft_of: None,
            make: 1,
            qualities: crate::crafting::load_qualities(),
            q_text: Vec::new(),
            craft_at: String::new(),
            picked: Default::default(),
            storage: Default::default(),
            taken: None,
            craft_note: None,
            list: craft_list_ui::CraftListUi::new(),
            unlisted: None,
            can: Default::default(),
            almost: Default::default(),
            short_of: None,
        }
    }

    /// Owned and not hidden (the contract card's checklist).
    pub fn owns(&self, id: &str) -> bool {
        self.store.lock().unwrap().owns(id)
    }

    pub fn owned_ids(&self) -> BTreeSet<String> {
        self.store.lock().unwrap().owned_ids()
    }

    /// Open on a mission's card (the contract card's "In Blueprints"): the missions of one of
    /// the blueprints it gives, one you don't have first.
    pub fn show_mission(&mut self, k: usize) {
        let Some(m) = bp::missions().get(k) else { return };
        let pools: Vec<(String, f64)> = m.pools.iter().map(|p| (p.pool.clone(), p.chance)).collect();
        let list = crate::contracts::pool_blueprints(&pools);
        let Some(b) = list.iter().find(|b| !self.owns(&b.id)).or(list.first()) else { return };
        self.open = true;
        self.tab = Tab::All;
        self.craft_of = None;
        self.selected = Some(b.id.clone());
        self.missions_of = Some(b.id.clone());
        self.mission = Some(k);
        self.variant = 0;
    }

    /// The optional "received" date the user set: "2026-03", "2026" or "".
    fn add_date(&self) -> String {
        match (self.year.trim().parse::<u32>().ok().filter(|y| (2010..=2100).contains(y)), self.month) {
            (Some(y), 0) => format!("{y}"),
            (Some(y), m) => format!("{y}-{m:02}"),
            _ => String::new(),
        }
    }

    pub fn view(&mut self, ui: &mut Ui, full: Vec2, gap: f32, wanted: &dyn Fn() -> Vec<(String, f64)>) {
        // SC_NETMON_VIEW=blueprints:missing:<blueprint id> (screenshots): a tab and a pick
        if let Some(v) = std::env::var("SC_NETMON_VIEW").ok().filter(|v| v.starts_with("blueprints:")) {
            if self.selected.is_none() {
                let mut p = v.split(':').skip(1);
                if p.next() == Some("missing") {
                    self.tab = Tab::Missing;
                }
                if let Some(b) = p.next().and_then(bp::by_id) {
                    self.selected = Some(b.id.clone());
                    self.pick = Pick::Group(bp::GROUPS.iter().position(|g| *g == b.group).unwrap_or(0), Some(bp::type_label(&b.kind)));
                }
            }
        }
        // SC_NETMON_VIEW=blueprints:missions:<blueprint id> (screenshots): straight to its missions
        if let Some(id) = std::env::var("SC_NETMON_VIEW").ok().and_then(|v| v.strip_prefix("blueprints:missions:").map(String::from)) {
            if self.missions_of.is_none() && self.mission.is_none() {
                self.selected = Some(id.clone());
                self.missions_of = Some(id);
            }
        }
        // SC_NETMON_VIEW=blueprints:craft:<blueprint id> (screenshots): straight to its craft view
        if let Some(id) = std::env::var("SC_NETMON_VIEW").ok().and_then(|v| v.strip_prefix("blueprints:craft:").map(String::from)) {
            static ONCE: std::sync::Once = std::sync::Once::new();
            let mut first = false;
            ONCE.call_once(|| first = true);
            if first {
                self.selected = Some(id.clone());
                self.open_craft(&id);
                if let Some(n) = std::env::var("SC_NETMON_MAKE").ok().and_then(|v| v.parse().ok()) {
                    self.make = n;
                }
            }
        }
        // SC_NETMON_VIEW=blueprints:can / blueprints:almost:<material> / blueprints:list:<id>*<n>,<id>*<n> (screenshots; the list with SC_NETMON_DEMO)
        if let Ok(v) = std::env::var("SC_NETMON_VIEW") {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                if v.starts_with("blueprints:can") {
                    self.tab = Tab::Can;
                }
                if let Some(m) = v.strip_prefix("blueprints:almost") {
                    self.tab = Tab::Almost;
                    self.short_of = m.strip_prefix(':').map(String::from);
                }
                if let Some(l) = v.strip_prefix("blueprints:list") {
                    self.list.open = true;
                    for part in l.trim_start_matches(':').split(',').filter(|_| std::env::var_os("SC_NETMON_DEMO").is_some()) {
                        let (id, n) = part.split_once('*').unwrap_or((part, "1"));
                        if let Some(b) = bp::by_id(id) {
                            self.list.change(|l| l.add(&b.id, bp::shown_name(&b.name), n.parse().unwrap_or(1)));
                        }
                    }
                }
            });
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // back out of the craft view, the missions or the craft list first, then out of the view
            if self.craft_of.take().is_none() && self.missions_of.take().is_none() && !std::mem::take(&mut self.list.open) {
                self.open = false;
            }
        }
        let store = self.store.clone();
        let mut st = store.lock().unwrap();
        // every row: the catalog (receivable only unless switched off; owned ones always), then
        // owned names the catalog doesn't know
        let mut rows: Vec<Row> = Vec::new();
        for b in bp::catalog() {
            let owned = st.owned.iter().find(|o| o.id.as_deref() == Some(b.id.as_str())).cloned();
            let hidden = st.hidden.contains(&b.id);
            if self.receivable_only && !b.receivable && owned.is_none() {
                continue;
            }
            rows.push(Row { key: b.id.clone(), bp: Some(b), owned, hidden });
        }
        for o in st.owned.iter().filter(|o| o.id.is_none()) {
            rows.push(Row { key: o.key(), bp: None, hidden: st.hidden.contains(&o.key()), owned: Some(o.clone()) });
        }
        let is_owned = |r: &Row| r.owned.is_some() && !r.hidden;
        self.find_can(rows.iter().filter(|r| is_owned(r)).filter_map(|r| r.bp).map(|b| b.id.clone()).collect());

        let left = 330.0;
        let right = 330.0;
        let mid = (full.x - left - right - 2.0 * gap).max(380.0);
        let mut changed = false;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if let Some(b) = self.craft_of.clone().and_then(|id| bp::by_id(&id)) {
                // the craft view: recipe and qualities · the finished item · where to get it
                let room = full.x - 2.0 * gap;
                let (w1, w2) = ((room * 0.36).max(330.0), (room * 0.30).max(280.0));
                let w3 = (room - w1 - w2).max(300.0);
                column(ui, "bp-craft", w1, full.y, |ui| self.craft_card(ui, b));
                column(ui, "bp-result", w2, full.y, |ui| self.result_card(ui, b));
                column(ui, "bp-where", w3, full.y, |ui| {
                    if let Some(r) = cr::recipe(&b.id) {
                        let mut mats: Vec<String> = r.slots.iter().filter_map(|s| s.options.first()).map(|o| o.0.clone()).collect();
                        let mut seen = BTreeSet::new();
                        mats.retain(|m| seen.insert(m.clone()));
                        self.storage.card(ui, Some(&mats));
                    }
                    self.where_card(ui, b)
                });
                return;
            }
            if self.list.open {
                if let Some((id, n, place, quality)) = self.list.view(ui, full, gap, &wanted(), &|id| st.owns(id)) {
                    self.open_craft(&id);
                    self.craft_with(&id, n, place, quality);
                }
                return;
            }
            match self.missions_of.clone().and_then(|id| bp::by_id(&id)) {
                Some(b) => {
                    // missions for a blueprint: the search / types panel is hidden; the mission list
                    // takes 42 % of the width (30 % + 40 %), the picked mission's card the other 58 %
                    let list = bp::missions_for(b);
                    if self.mission.map(|m| !list.contains(&m)).unwrap_or(true) {
                        self.mission = list.first().copied();
                        self.variant = 0;
                    }
                    let room = full.x - gap;
                    let lw = (room * 0.42).max(260.0);
                    let cw = (room - lw).max(380.0);
                    column(ui, "bp-mlist", lw, full.y, |ui| self.missions_card(ui, b, &list));
                    column(ui, "bp-mcard", cw, full.y, |ui| self.mission_card(ui, b, &st));
                }
                None => {
                    column(ui, "bp-left", left, full.y, |ui| changed |= self.left_card(ui, &mut st, &rows, &is_owned));
                    column(ui, "bp-mid", mid, full.y, |ui| changed |= self.list_card(ui, &mut st, &rows, &is_owned));
                    column(ui, "bp-right", right, full.y, |ui| {
                        changed |= self.detail_cards(ui, &mut st, &rows, &is_owned);
                        self.missing_card(ui);
                    });
                }
            }
        });
        if changed {
            st.save();
        }
    }

    fn in_pick(&self, r: &Row) -> bool {
        match (&self.pick, r.bp) {
            (Pick::All, _) => true,
            (Pick::Unknown, b) => b.is_none(),
            (Pick::Group(g, t), Some(b)) => b.group == bp::GROUPS[*g] && t.as_ref().map(|t| bp::type_label(&b.kind) == *t).unwrap_or(true),
            (Pick::Group(..), None) => false,
        }
    }

    fn left_card(&mut self, ui: &mut Ui, st: &mut Store, rows: &[Row], is_owned: &dyn Fn(&Row) -> bool) -> bool {
        let mut changed = false;
        card(ui, |ui| {
            header(ui, "Blueprints", |ui| {
                if st.scanning {
                    ui.label(RichText::new("reading logs…").size(11.0).color(FAINT));
                }
            });
            let w = ui.available_width();
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search all blueprints").desired_width(w - 8.0));
            let n = self.list.book.list.items.len();
            if ui.add(egui::Button::new(RichText::new(if n > 0 { format!("Craft list ({n})") } else { "Craft list".into() }).size(13.0).color(BLUE_TXT)).fill(INSET).stroke(Stroke::new(1.0_f32, BLUE_LINE)).min_size(Vec2::new(w, 28.0))).on_hover_text("What you want to make, and the materials you still need for it").clicked() {
                self.list.open = true;
            }
            let owned = rows.iter().filter(|r| is_owned(r)).count();
            let total = rows.iter().filter(|r| r.bp.is_some()).count();
            let today = (crate::now_secs() / 86400) as i64;
            let week = rows.iter().filter(|r| is_owned(r)).filter_map(|r| r.owned.as_ref().and_then(|o| bp::days(&o.date))).filter(|d| today - d < 7).count();
            ui.label(big(format!("{owned} owned"), 20.0, TEXT));
            ui.label(RichText::new(format!("of {total} {} · {week} this week", if self.receivable_only { "receivable" } else { "blueprints" })).size(12.0).color(DIM));
            ui.checkbox(&mut self.receivable_only, "Receivable only")
                .on_hover_text("Only blueprints the game actually rewards (in at least one reward pool). Off: every blueprint in the game data.");
            ui.add_space(4.0);
            // groups, each with owned / all and a bar; the chosen one opens into its types
            let mut pick = self.pick.clone();
            let line = |ui: &mut Ui, text: &str, n: usize, of: usize, on: bool, indent: f32| -> bool {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(w, if indent > 0.0 { 20.0 } else { 30.0 }), Sense::click());
                let p = ui.painter();
                if on {
                    p.rect_filled(r, CornerRadius::same(4), BLUE_BG);
                }
                let col = if on { BLUE_TXT } else if indent > 0.0 { DIM } else { TEXT };
                let size = if indent > 0.0 { 12.0 } else { 13.0 };
                let y = if indent > 0.0 { r.center().y } else { r.top() + 11.0 };
                p.text(pos2(r.left() + 6.0 + indent, y), Align2::LEFT_CENTER, text, FontId::proportional(size), col);
                p.text(pos2(r.right() - 6.0, y), Align2::RIGHT_CENTER, format!("{n} / {of}"), FontId::monospace(11.5), if n > 0 { OK } else { FAINT });
                if indent == 0.0 {
                    let bar = Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 7.0), Vec2::new(w - 12.0, 3.0));
                    p.rect_filled(bar, CornerRadius::same(1), TRACK);
                    if of > 0 {
                        p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * n as f32 / of as f32, 3.0)), CornerRadius::same(1), OK);
                    }
                }
                resp.clicked()
            };
            if line(ui, "All types", owned, total, pick == Pick::All, 0.0) {
                pick = Pick::All;
            }
            for (g, gname) in bp::GROUPS.iter().enumerate() {
                let inside: Vec<&Row> = rows.iter().filter(|r| r.bp.map(|b| b.group == *gname).unwrap_or(false)).collect();
                if inside.is_empty() {
                    continue;
                }
                let on = matches!(&pick, Pick::Group(x, None) if *x == g);
                if line(ui, gname, inside.iter().filter(|r| is_owned(r)).count(), inside.len(), on, 0.0) {
                    pick = Pick::Group(g, None);
                }
                if matches!(&pick, Pick::Group(x, _) if *x == g) {
                    let mut types: Vec<String> = inside.iter().map(|r| bp::type_label(&r.bp.unwrap().kind)).collect();
                    types.sort();
                    types.dedup();
                    if types.len() > 1 {
                        for t in types {
                            let of: Vec<&&Row> = inside.iter().filter(|r| bp::type_label(&r.bp.unwrap().kind) == t).collect();
                            let on = matches!(&pick, Pick::Group(x, Some(y)) if *x == g && *y == t);
                            if line(ui, &t, of.iter().filter(|r| is_owned(r)).count(), of.len(), on, 14.0) {
                                pick = Pick::Group(g, Some(t.clone()));
                            }
                        }
                    }
                }
            }
            let unknown = rows.iter().filter(|r| r.bp.is_none()).count();
            if unknown > 0 && line(ui, "Not in the game data", unknown, unknown, pick == Pick::Unknown, 0.0) {
                pick = Pick::Unknown;
            }
            if pick != self.pick {
                self.pick = pick;
                self.ticked.clear();
            }
            if !st.hidden.is_empty() {
                ui.checkbox(&mut self.show_hidden, format!("Show hidden ({})", st.hidden.len()));
            }
            ui.add_space(6.0);
            ui.separator();
            ui.label(label("Your list"));
            ui.add(egui::TextEdit::singleline(&mut self.file).desired_width(w - 8.0)).on_hover_text("File to export to or import from");
            ui.horizontal(|ui| {
                if ui.button("Export list").on_hover_text("Save your blueprints to the file above (the scforge owned-blueprints shape)").clicked() {
                    self.message = Some(match crate::dirs::save(std::path::Path::new(&self.file), st.export()) {
                        Ok(()) => (format!("Saved {} blueprints.", st.owned.iter().filter(|o| o.id.is_some()).count()), true),
                        Err(e) => (format!("Couldn't save: {e}"), false),
                    });
                }
                if ui.button("Import list").on_hover_text("Add the blueprints in the file above to yours").clicked() {
                    self.message = Some(match std::fs::read_to_string(&self.file).map_err(|e| e.to_string()).and_then(|t| st.import(&t)) {
                        Ok(n) => {
                            changed = true;
                            (format!("{n} new blueprints added."), true)
                        }
                        Err(e) => (format!("Couldn't import: {e}"), false),
                    });
                }
            });
            if let Some((m, ok)) = &self.message {
                ui.label(RichText::new(m).size(11.5).color(if *ok { OK } else { BAD }));
            }
            let src = if st.live_dir.is_some() { "Read from the game's LIVE logs" } else { "Looking for the game's logs…" };
            let r = ui.add(Label::new(RichText::new(format!("{src}. Kept for good, even after the game deletes old logs.")).size(10.5).color(FAINT)).wrap());
            if let Some(d) = &st.live_dir {
                r.on_hover_text(d.display().to_string());
            }
        });
        changed
    }

    fn list_card(&mut self, ui: &mut Ui, st: &mut Store, rows: &[Row], is_owned: &dyn Fn(&Row) -> bool) -> bool {
        let mut changed = false;
        let q = self.search.trim().to_lowercase();
        let in_view: Vec<&Row> = rows
            .iter()
            .filter(|r| if q.is_empty() { self.in_pick(r) } else { r.name().to_lowercase().contains(&q) || r.bp.map(|b| b.maker.to_lowercase().contains(&q)).unwrap_or(false) })
            .filter(|r| self.show_hidden || !r.hidden)
            .collect();
        let n_owned = in_view.iter().filter(|r| r.owned.is_some()).count();
        let n_missing = in_view.iter().filter(|r| r.owned.is_none()).count();
        let n_can = in_view.iter().filter(|r| self.can.2.contains_key(&r.key)).count();
        // the materials that are the only one missing, the one that finishes the most first
        let mut only: Vec<(String, u32, f64, u32)> = Vec::new(); // material, blueprints, enough for one of each, its lowest quality
        for a in in_view.iter().filter_map(|r| self.almost.get(&r.key)) {
            let n = &a.need;
            match only.iter_mut().find(|o| o.0 == n.material) {
                Some(o) => (o.1, o.2, o.3) = (o.1 + 1, o.2 + n.amount, o.3.max(n.min)),
                None => only.push((n.material.clone(), 1, n.amount, n.min)),
            }
        }
        only.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let n_almost: u32 = only.iter().map(|o| o.1).sum();
        if self.short_of.as_ref().is_some_and(|m| !only.iter().any(|o| o.0 == *m)) {
            self.short_of = None;
        }
        let title = if !q.is_empty() {
            format!("Search · {}", self.search.trim())
        } else {
            match &self.pick {
                Pick::All => "All types".to_string(),
                Pick::Group(_, Some(t)) => t.clone(),
                Pick::Group(g, None) => bp::GROUPS[*g].to_string(),
                Pick::Unknown => "Not in the game data".to_string(),
            }
        };
        card(ui, |ui| {
            header(ui, &title, |ui| {
                if ui.selectable_label(self.az, "A–Z").clicked() {
                    self.az = true;
                }
                if ui.selectable_label(!self.az, "Newest").clicked() {
                    self.az = false;
                }
            });
            ui.horizontal(|ui| {
                for (t, name, n) in [(Tab::Owned, "Owned", n_owned), (Tab::Can, "Can craft", n_can), (Tab::Almost, "Almost there", n_almost as usize), (Tab::Missing, "Missing", n_missing), (Tab::All, "All", in_view.len())] {
                    let tab = ui.selectable_label(self.tab == t, format!("{name} {n}"));
                    let tab = match t {
                        Tab::Can => tab.on_hover_text("The ones you own that your storage has the materials for, and where"),
                        Tab::Almost => tab.on_hover_text("The ones you own that are only one material short"),
                        _ => tab,
                    };
                    if tab.clicked() && self.tab != t {
                        self.tab = t;
                        self.ticked.clear();
                    }
                }
            });
            if self.tab == Tab::Almost && !only.is_empty() {
                ui.label(label("The one material they're short of"));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    for (m, n, ..) in &only {
                        let on = self.short_of.as_deref() == Some(m.as_str());
                        let chip = egui::Button::new(RichText::new(format!("{m} {n}")).size(12.0).color(if on { BLUE_TXT } else { TEXT }))
                            .corner_radius(CornerRadius::same(10))
                            .stroke(Stroke::new(1.0_f32, if on { BLUE_TXT } else { LINE2 }))
                            .fill(INSET)
                            .wrap_mode(egui::TextWrapMode::Extend);
                        if ui.add(chip).on_hover_text(if on { "Click to see them all" } else { "Click to see only these" }).clicked() {
                            self.short_of = (!on).then(|| m.clone());
                        }
                    }
                });
                if let Some((m, n, v, min)) = only.iter().find(|o| self.short_of.as_ref().map_or(o.0 == only[0].0, |s| *s == o.0)) {
                    let (amount, from) = (st::amount_text(m, *v), cp::from_quality(m, *min));
                    let t = match (&self.short_of, n) {
                        (None, 1) => "Each needs a different material.".to_string(),
                        (None, _) => format!("{m} finishes the most: {amount}{from}, is enough for one of each of the {n}."),
                        (Some(_), 1) => format!("{amount} of {m}{from}, is enough for it."),
                        (Some(_), _) => format!("{amount} of {m}{from}, is enough for one of each of the {n}."),
                    };
                    let t = if from.is_empty() { t.replace(", is enough", " is enough") } else { t };
                    ui.add(Label::new(RichText::new(t).size(12.0).color(DIM)).wrap());
                }
                ui.add_space(4.0);
            }
            let mut list: Vec<&Row> = in_view
                .into_iter()
                .filter(|r| match self.tab {
                    Tab::Owned => r.owned.is_some(),
                    Tab::Can => self.can.2.contains_key(&r.key),
                    Tab::Almost => self.almost.get(&r.key).is_some_and(|a| self.short_of.as_ref().is_none_or(|m| *m == a.need.material)),
                    Tab::Missing => r.owned.is_none(),
                    Tab::All => true,
                })
                .collect();
            if self.az || self.tab == Tab::Missing {
                list.sort_by_key(|r| r.name().to_lowercase());
            } else {
                // newest first; owned before missing; undated after dated
                list.sort_by(|a, b| {
                    let d = |r: &Row| r.owned.as_ref().map(|o| o.date.clone());
                    d(b).cmp(&d(a)).then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase()))
                });
            }
            // what's ready where it is comes before what needs something brought
            if self.tab == Tab::Can {
                list.sort_by_key(|r| !self.can.2[&r.key].ready());
            }
            // by material, as above
            if self.tab == Tab::Almost {
                list.sort_by_key(|r| only.iter().position(|o| o.0 == self.almost[&r.key].need.material));
            }
            let w = ui.available_width();
            let ticking = matches!(self.tab, Tab::Missing | Tab::All);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let pad = if ticking { 24.0 } else { 0.0 };
                for (k, (name, cw)) in [("Blueprint", w * 0.48 - pad), ("Maker", w * 0.24), ("Received", w * 0.28 + pad)].iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(*cw, 16.0), Sense::hover());
                    let (at, al) = if k == 2 { (r.right_center() - Vec2::new(6.0, 0.0), Align2::RIGHT_CENTER) } else { (r.left_center() + Vec2::new(if k == 0 { pad + 4.0 } else { 0.0 }, 0.0), Align2::LEFT_CENTER) };
                    ui.painter().text(at, al, name.to_uppercase(), FontId::proportional(10.0), DIM);
                }
            });
            if list.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(match self.tab {
                    Tab::Owned => "None owned here yet.",
                    Tab::Can if st::stacks().is_empty() => "Your storage is empty. Add what you have on the Storage page, and what it can make shows here.",
                    Tab::Can => "Your storage doesn't have the materials for any you own here.",
                    Tab::Almost => "None you own here are just one material short.",
                    Tab::Missing => "You own every one here.",
                    Tab::All => "Nothing here.",
                }).size(12.5).color(DIM));
            }
            let row_h = if matches!(self.tab, Tab::Can | Tab::Almost) { 42.0 } else { 26.0 };
            egui::ScrollArea::vertical().id_salt("bp-list").max_height(560.0).auto_shrink([false, true]).show_rows(ui, row_h, list.len(), |ui, range| {
                for r in &list[range] {
                    let sel = self.selected.as_deref() == Some(r.key.as_str());
                    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
                    let p = ui.painter();
                    if sel {
                        p.rect(rect, CornerRadius::same(4), Color32::from_rgb(0x12, 0x22, 0x30), Stroke::new(1.0_f32, BLUE_TXT), egui::StrokeKind::Inside);
                    } else if resp.hovered() {
                        p.rect_filled(rect, CornerRadius::same(4), INSET);
                    }
                    // under the name: where it can be made, or what it's short of
                    let mut rect = rect;
                    let under = match self.tab {
                        Tab::Can => self.can.2.get(&r.key).map(|c| (c.text(), if c.ready() { OK } else { WARN })),
                        Tab::Almost => self.almost.get(&r.key).map(|a| (a.text(), WARN)),
                        _ => None,
                    };
                    if let Some((text, color)) = under {
                        let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), FontId::proportional(12.0), color);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(w - 14.0);
                        let g = p.layout_job(job);
                        let cut = g.elided;
                        p.galley(pos2(rect.left() + 4.0, rect.bottom() - 6.0 - g.size().y), g, TEXT);
                        if cut {
                            resp = resp.on_hover_text(text);
                        }
                        rect.max.y = rect.top() + 24.0;
                    }
                    let dim = r.owned.is_none() || r.hidden;
                    let mut x = rect.left() + 4.0;
                    if ticking {
                        if r.owned.is_none() {
                            let on = self.ticked.contains(&r.key);
                            let b = Rect::from_center_size(pos2(x + 9.0, rect.center().y), Vec2::splat(14.0));
                            p.rect(b, CornerRadius::same(3), if on { BLUE_BG } else { TRACK }, Stroke::new(1.0_f32, if on { BLUE_TXT } else { LINE2 }), egui::StrokeKind::Inside);
                            if on {
                                p.text(b.center(), Align2::CENTER_CENTER, "✔", FontId::proportional(11.0), BLUE_TXT);
                            }
                            let br = ui.interact(b.expand(4.0), egui::Id::new(("bp-tick", &r.key)), Sense::click());
                            if br.clicked() {
                                if on {
                                    self.ticked.remove(&r.key);
                                } else {
                                    self.ticked.insert(r.key.clone());
                                }
                            }
                        }
                        x += 24.0;
                    }
                    let p = ui.painter();
                    let name_w = w * 0.48 - (x - rect.left());
                    let g = p.layout(r.shown().to_string(), FontId::proportional(13.0), if dim { DIM } else { TEXT }, name_w - 6.0);
                    let g = if g.rows.len() > 1 { p.layout_no_wrap(format!("{}…", r.shown().chars().take(30).collect::<String>()), FontId::proportional(13.0), if dim { DIM } else { TEXT }) } else { g };
                    p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, TEXT);
                    let maker = r.bp.map(|b| b.maker.as_str()).unwrap_or("");
                    p.text(pos2(rect.left() + w * 0.48, rect.center().y), Align2::LEFT_CENTER, maker.chars().take(22).collect::<String>(), FontId::proportional(11.5), FAINT);
                    let right = rect.right() - 6.0;
                    match &r.owned {
                        Some(o) => {
                            let (tag, col) = if r.hidden { ("hidden", FAINT) } else if o.from_log() { ("log", OK) } else { ("added", BLUE_TXT) };
                            let tg = p.layout_no_wrap(tag.to_string(), FontId::proportional(9.5), col);
                            let br = Rect::from_min_size(pos2(right - tg.size().x - 10.0, rect.center().y - 7.0), Vec2::new(tg.size().x + 10.0, 14.0));
                            p.rect(br, CornerRadius::same(7), INSET, Stroke::new(1.0_f32, col), egui::StrokeKind::Inside);
                            p.galley(pos2(br.left() + 5.0, br.center().y - tg.size().y / 2.0), tg, col);
                            let d = bp::show_date(&o.date);
                            p.text(pos2(br.left() - 6.0, rect.center().y), Align2::RIGHT_CENTER, d, FontId::monospace(11.5), DIM);
                        }
                        None => {
                            if r.bp.is_some() {
                                let b = Rect::from_min_size(pos2(right - 78.0, rect.center().y - 9.0), Vec2::new(78.0, 18.0));
                                let br = ui.interact(b, egui::Id::new(("bp-own", &r.key)), Sense::click());
                                let p = ui.painter();
                                p.rect(b, CornerRadius::same(4), if br.hovered() { BLUE_BG } else { INSET }, Stroke::new(1.0_f32, BLUE_LINE), egui::StrokeKind::Inside);
                                p.text(b.center(), Align2::CENTER_CENTER, "I own this", FontId::proportional(11.0), BLUE_TXT);
                                if br.on_hover_text("Mark as yours: added by you, with the date below if set").clicked() {
                                    changed |= st.add(&r.key, &self.add_date());
                                    self.ticked.remove(&r.key);
                                }
                            }
                        }
                    }
                    if resp.clicked() {
                        self.selected = Some(r.key.clone());
                    }
                }
            });
            // the date for adding, and "Add selected"
            if ticking {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if self.ticked.is_empty() { "Received".to_string() } else { format!("{} selected · received", self.ticked.len()) }).size(12.0).color(DIM));
                    egui::ComboBox::from_id_salt("bp-month").width(70.0).selected_text(if self.month == 0 { "month".to_string() } else { bp::month_name(self.month).to_string() }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.month, 0, "—");
                        for m in 1..=12 {
                            ui.selectable_value(&mut self.month, m, bp::month_name(m));
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut self.year).hint_text("year").desired_width(44.0));
                    ui.label(RichText::new("(optional)").size(11.0).color(FAINT));
                    if ui.add_enabled(!self.ticked.is_empty(), egui::Button::new("Add selected")).clicked() {
                        let d = self.add_date();
                        for k in std::mem::take(&mut self.ticked) {
                            changed |= st.add(&k, &d);
                        }
                    }
                });
            }
        });
        let _ = is_owned;
        changed
    }

    fn detail_cards(&mut self, ui: &mut Ui, st: &mut Store, rows: &[Row], is_owned: &dyn Fn(&Row) -> bool) -> bool {
        let mut changed = false;
        let Some(r) = self.selected.as_ref().and_then(|k| rows.iter().find(|r| &r.key == k)) else {
            card(ui, |ui| {
                header(ui, "Blueprint", |_| {});
                ui.label(RichText::new("Pick a blueprint to see what it takes to craft.").size(12.5).color(DIM));
            });
            return false;
        };
        card(ui, |ui| {
            header(ui, "Blueprint", |_| {});
            // the item's picture beside its name, then what it is (size, grade, class, type) and the
            // game's description of it, where the data has them
            let info = r.bp.and_then(|b| bp::item_info(&b.item));
            // an armour piece shows its whole set (one picture for the series)
            let key = r.bp.map(|b| info.and_then(|i| i.picture.clone()).unwrap_or_else(|| b.item.clone()));
            let pic = key.and_then(|k| self.pictures.get(ui.ctx(), crate::pictures::CRAFT, &k));
            let head = |ui: &mut Ui| {
                ui.add(Label::new(big(r.shown(), 18.0, TEXT)).wrap());
                if let Some(b) = r.bp.filter(|b| !b.maker.is_empty()) {
                    ui.add(Label::new(RichText::new(&b.maker).size(12.5).color(DIM)).wrap());
                }
            };
            match &pic {
                Some(t) => {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        crate::pictures::show(ui, t, 140.0, r.shown());
                        ui.vertical(|ui| head(ui));
                    });
                }
                None => head(ui),
            }
            if let Some(b) = r.bp {
                match info {
                    Some(i) => {
                        ui.add_space(4.0);
                        // rows of tags, each measured first: a tag that doesn't fit starts the next row
                        // (a wrapping layout can't tell a framed tag's width before placing it, and the
                        // card grew past the window)
                        let w = ui.available_width();
                        let mut rows: Vec<Vec<String>> = vec![Vec::new()];
                        let mut x = 0.0;
                        for t in i.tags() {
                            let tw = ui.painter().layout_no_wrap(t.clone(), FontId::monospace(11.0), ITEM_TAG).size().x + 12.0 + 2.0;
                            if x > 0.0 && x + tw > w {
                                rows.push(Vec::new());
                                x = 0.0;
                            }
                            x += tw + 5.0;
                            rows.last_mut().unwrap().push(t);
                        }
                        for row in rows {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                for t in &row {
                                    tag(ui, t, ITEM_TAG);
                                }
                            });
                        }
                        if let Some(text) = &i.text {
                            ui.add_space(2.0);
                            ui.add(Label::new(RichText::new(text).size(12.0).color(DIM)).wrap());
                        }
                        // its stats, as the game's description gives them
                        // (as the recipe: the label, then its value, which wraps)
                        if !i.stats.is_empty() {
                            ui.add_space(4.0);
                            let font = FontId::proportional(12.0);
                            let w = ui.available_width();
                            let longest = i.stats.iter().map(|(k, _)| ui.painter().layout_no_wrap(k.clone(), font.clone(), DIM).size().x).fold(0.0_f32, f32::max);
                            let col = (longest + 14.0).clamp(w * 0.38, w * 0.6);
                            for (k, v) in &i.stats {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    let g = ui.painter().layout(k.clone(), font.clone(), DIM, col - 10.0);
                                    let (r, _) = ui.allocate_exact_size(Vec2::new(col, g.size().y.max(18.0)), Sense::hover());
                                    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, DIM);
                                    ui.add(Label::new(RichText::new(v).size(12.5).color(TEXT)).wrap());
                                });
                            }
                        }
                    }
                    None => {
                        ui.label(RichText::new(format!("{} · {}", b.group, bp::type_label(&b.kind))).size(12.0).color(DIM));
                    }
                }
                if !b.receivable {
                    ui.label(RichText::new("Not in any reward pool today").size(11.5).color(FAINT));
                }
            } else {
                ui.label(RichText::new("Not in the game data yet (a newer patch?)").size(12.0).color(WARN));
            }
            ui.add_space(4.0);
            match &r.owned {
                Some(o) => {
                    ui.label(RichText::new(received(o)).size(12.5).color(if r.hidden { FAINT } else { OK }));
                    if o.from_log() {
                        let (t, tip) = if r.hidden { ("Bring back", "Show it as owned again") } else { ("Hide", "Hide it if the log misread (you can bring it back)") };
                        if ui.button(t).on_hover_text(tip).clicked() {
                            st.set_hidden(&r.key, !r.hidden);
                            changed = true;
                        }
                    } else if ui.button("Remove").on_hover_text("Remove this blueprint you added").clicked() {
                        st.remove(&r.key);
                        changed = true;
                    }
                }
                None => {
                    ui.label(RichText::new("Not owned").size(12.5).color(DIM));
                    ui.horizontal(|ui| {
                        if ui.button("I own this").clicked() {
                            changed |= st.add(&r.key, &self.add_date());
                        }
                        let d = bp::show_date(&self.add_date());
                        ui.label(RichText::new(if d.is_empty() { "no date (set one under the list)".into() } else { format!("received {d}") }).size(11.0).color(FAINT));
                    });
                }
            }
            // where to get it: the missions that reward it, or a note (event rewards); and the
            // craft view (what material quality does to it)
            if let Some(b) = r.bp {
                let n = bp::missions_for(b).len();
                let craft = cr::recipe(&b.id).is_some();
                if n > 0 || craft {
                    ui.horizontal(|ui| {
                        if n > 0 && ui.button(format!("Missions ({n})")).on_hover_text("The missions that can reward this blueprint, with their details").clicked() {
                            self.missions_of = Some(b.id.clone());
                            self.mission = None;
                        }
                        if craft && ui.button("Craft it").on_hover_text("What it takes from your storage, the finished item's stats, and where to get the materials").clicked() {
                            self.open_craft(&b.id);
                            if let Some(c) = self.can.2.get(&b.id).cloned() {
                                self.craft_with(&b.id, 1, Some(c.place), 0);
                            }
                        }
                    });
                }
                if craft {
                    ui.horizontal(|ui| self.list.add_button(ui, b, 1));
                    if let Some(c) = self.can.2.get(&b.id) {
                        ui.add(Label::new(RichText::new(c.text()).size(12.5).color(if c.ready() { OK } else { WARN })).wrap());
                    }
                    if let Some(a) = self.almost.get(&b.id) {
                        ui.add(Label::new(RichText::new(format!("Almost there. {}", a.text())).size(12.5).color(WARN)).wrap());
                    }
                }
                if n == 0 {
                    if let Some(note) = bp::source_note(b) {
                        ui.label(RichText::new(note).size(11.5).color(FAINT));
                    }
                }
            }
            if let Some(b) = r.bp {
                ui.add_space(6.0);
                ui.label(label("What it takes to craft"));
                let w = ui.available_width();
                let rows = bp::recipe(b);
                // the slot column fits this blueprint's longest slot name (Frequency Controller…),
                // up to 60 % of the card; a longer name wraps
                let font = FontId::proportional(12.0);
                let longest = rows.iter().map(|(s, _)| ui.painter().layout_no_wrap(s.clone(), font.clone(), DIM).size().x).fold(0.0_f32, f32::max);
                let col = (longest + 14.0).clamp(w * 0.38, w * 0.6);
                for (slot, what) in rows {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let g = ui.painter().layout(slot, font.clone(), DIM, col - 10.0);
                        let (sr, _) = ui.allocate_exact_size(Vec2::new(col, g.size().y.max(20.0)), Sense::hover());
                        ui.painter().galley(pos2(sr.left(), sr.center().y - g.size().y / 2.0), g, DIM);
                        ui.add(Label::new(RichText::new(what).size(12.5).color(TEXT)).wrap());
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Craft time").size(12.0).color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(craft_time(b.seconds)).size(12.5).strong().color(TEXT));
                    });
                });
            }
        });
        // this type: owned of all, newest, from logs / added
        if let Some(b) = r.bp {
            let t = bp::type_label(&b.kind);
            let same: Vec<&Row> = rows.iter().filter(|x| x.bp.map(|y| y.group == b.group && bp::type_label(&y.kind) == t).unwrap_or(false)).collect();
            let owned: Vec<&&Row> = same.iter().filter(|x| is_owned(x)).collect();
            let newest = owned.iter().filter_map(|x| x.owned.as_ref()).max_by(|a, b| a.date.cmp(&b.date));
            card(ui, |ui| {
                header(ui, "This type", |_| {});
                ui.label(RichText::new(&t).size(13.0).color(TEXT));
                let kv = |ui: &mut Ui, k: &str, v: String| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(k).size(12.0).color(DIM));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(v).size(12.5).color(TEXT));
                        });
                    });
                };
                kv(ui, "Owned", format!("{} of {}", owned.len(), same.len()));
                if let Some(n) = newest {
                    kv(ui, "Newest", n.name.clone());
                }
                kv(ui, "From your logs", owned.iter().filter(|x| x.owned.as_ref().map(|o| o.from_log()).unwrap_or(false)).count().to_string());
                kv(ui, "Added by you", owned.iter().filter(|x| x.owned.as_ref().map(|o| !o.from_log()).unwrap_or(false)).count().to_string());
            });
        }
        changed
    }
}

// ---------------------------------------------------------------- missions that reward a blueprint

fn reward_text(m: &bp::Mission) -> (String, Color32) {
    match (m.route, m.reward_min, m.reward_max) {
        (true, _, _) => ("Set by the route".into(), WARN),
        (_, Some(a), Some(b)) if a == b => (format!("{} aUEC", thousands(a)), WARN),
        (_, Some(a), Some(b)) => (format!("{} – {} aUEC", thousands(a), thousands(b)), WARN),
        _ => ("Not listed".into(), DIM),
    }
}

/// A brief: [LOCATION]-style tokens as small chips, **emphasis** in blue, wrapped to the card.
fn brief(ui: &mut Ui, text: &str) {
    use egui::text::{LayoutJob, TextFormat};
    for para in text.split("\n\n") {
        let mut job = LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        let plain = TextFormat { font_id: FontId::proportional(13.0), color: Color32::from_rgb(0xbe, 0xc8, 0xd4), ..Default::default() };
        let strong = TextFormat { font_id: FontId::proportional(13.0), color: BLUE_TXT, ..Default::default() };
        let chip = TextFormat { font_id: FontId::monospace(11.5), color: BLUE_TXT, background: BLUE_BG, ..Default::default() };
        let mut rest = para.trim_matches('\n');
        while !rest.is_empty() {
            let next = [rest.find('['), rest.find("**")].into_iter().flatten().min();
            match next {
                Some(i) => {
                    job.append(&rest[..i], 0.0, plain.clone());
                    rest = &rest[i..];
                    if let Some(r) = rest.strip_prefix("**") {
                        let end = r.find("**").unwrap_or(r.len());
                        job.append(&r[..end], 0.0, strong.clone());
                        rest = r.get(end + 2..).unwrap_or("");
                    } else {
                        let end = rest.find(']').map(|e| e + 1).unwrap_or(rest.len());
                        job.append(&format!(" {} ", &rest[..end]), 1.0, chip.clone());
                        job.append(" ", 0.0, plain.clone());
                        rest = &rest[end..];
                    }
                }
                None => {
                    job.append(rest, 0.0, plain.clone());
                    rest = "";
                }
            }
        }
        ui.label(job);
        ui.add_space(4.0);
    }
}

/// A fixed-width cell with its text on the left (add_sized centres it).
fn left_cell(ui: &mut Ui, w: f32, text: RichText) -> egui::Response {
    ui.allocate_ui_with_layout(Vec2::new(w, 18.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(w);
        ui.label(text)
    })
    .inner
}

/// The colour of an item's size, grade, class and type tags.
const ITEM_TAG: Color32 = Color32::from_rgb(0xbe, 0xcd, 0xdc);

/// A small outlined tag (system, contractor, legal, chain, type), like the window's pills.
fn tag(ui: &mut Ui, text: &str, fg: Color32) {
    Frame::new()
        .stroke(Stroke::new(1.0_f32, fg.gamma_multiply(0.6)))
        .fill(fg.gamma_multiply(0.08))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            // one line: a tag that doesn't fit goes to the next row whole
            ui.add(Label::new(RichText::new(text).size(11.0).monospace().color(fg)).extend());
        });
}

impl BlueprintsUi {
    fn missions_card(&mut self, ui: &mut Ui, b: &Bp, list: &[usize]) {
        card(ui, |ui| {
            header(ui, "Missions", |ui| {
                if ui.button("Back").on_hover_text("Back to the blueprint (Esc)").clicked() {
                    self.missions_of = None;
                }
            });
            ui.label(RichText::new(format!("Missions that can reward {}", bp::shown_name(&b.name))).size(14.0).strong().color(TEXT));
            ui.label(RichText::new("From the game data (PTU). Variants of a mission (party, timed, cargo type) share one card.").size(11.0).color(FAINT));
            ui.add_space(4.0);
            let w = ui.available_width();
            for &k in list {
                let m = &bp::missions()[k];
                let sel = self.mission == Some(k);
                let resp = Frame::new()
                    .fill(if sel { Color32::from_rgb(0x12, 0x22, 0x30) } else { INSET })
                    .stroke(Stroke::new(1.0_f32, if sel { BLUE_TXT } else { LINE }))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(w - 22.0);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(Label::new(RichText::new(&m.title).size(13.0).strong().color(TEXT)).truncate());
                        ui.horizontal(|ui| {
                            // the reward keeps its room on the right; the contractor is cut short before it
                            let (t, c) = reward_text(m);
                            let rw = ui.fonts(|f| f.layout_no_wrap(t.clone(), egui::FontId::monospace(11.5), c).size().x);
                            let cw = (ui.available_width() - rw - 10.0).max(40.0);
                            ui.allocate_ui(Vec2::new(cw, 16.0), |ui| {
                                ui.set_max_width(cw);
                                ui.add(Label::new(RichText::new(&m.contractor).size(11.5).color(DIM)).truncate());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(t).size(11.5).monospace().color(c));
                            });
                        });
                        let place = if m.systems.is_empty() { "Offered by the contractor".to_string() } else { m.systems.join(", ") };
                        let var = if m.variants > 1 { format!(" · {} variants", m.variants) } else { String::new() };
                        ui.label(RichText::new(format!("{} · {}{}", m.kind, place, var)).size(11.0).color(FAINT));
                        if m.tier.is_some() || !m.ranks.is_empty() {
                            let mut t = m.tier.clone().map(|t| format!("{t} · ")).unwrap_or_default();
                            t += &if m.ranks.is_empty() { "No rank needed".to_string() } else { m.ranks.join(" + ") };
                            ui.add(Label::new(RichText::new(t).size(11.0).color(BLUE_TXT)).truncate());
                        }
                    })
                    .response
                    .interact(Sense::click());
                if resp.clicked() {
                    self.mission = Some(k);
                    self.variant = 0;
                }
            }
        });
    }

    fn mission_card(&mut self, ui: &mut Ui, b: &Bp, st: &Store) {
        let Some(m) = self.mission.map(|k| &bp::missions()[k]) else {
            card(ui, |ui| {
                header(ui, "Mission", |_| {});
                ui.label(RichText::new("No mission in this build rewards it.").size(12.5).color(DIM));
            });
            return;
        };
        card(ui, |ui| {
            header(ui, "Mission", |ui| {
                ui.label(RichText::new(m.kind.to_uppercase()).size(11.0).color(DIM));
            });
            ui.add(Label::new(big(&m.title, 18.0, TEXT)).wrap());
            ui.label(RichText::new(&m.contractor).size(12.5).color(DIM));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                if let Some(t) = &m.tier {
                    tag(ui, &format!("DANGER: {}", t.to_uppercase()), TEXT);
                }
                for s in &m.systems {
                    tag(ui, s, WARN);
                }
                if m.illegal {
                    tag(ui, "ILLEGAL", BAD);
                } else {
                    tag(ui, "LEGAL", OK);
                }
                match m.chain.as_deref() {
                    Some("intro") => tag(ui, "INTRO", BLUE_TXT),
                    Some(_) => tag(ui, "CHAIN", BLUE_TXT),
                    None => {}
                }
                match m.shareable {
                    Some(true) => tag(ui, "SHAREABLE", VIOLET),
                    Some(false) => tag(ui, "SOLO", VIOLET),
                    None => {}
                }
            });
            // difficulty: one rating for the whole mission (the game's combined score), the four
            // areas it's made of on hover
            if let Some(hi) = m.difficulty_max {
                let n = bp::difficulty_stars(hi);
                let lo = bp::difficulty_stars(m.difficulty_min.unwrap_or(hi));
                let mut tip = format!("Overall {hi:.1} of 7 (the game's own weighting of four ratings)");
                for (key, name) in [("mechanicalSkill", "Mechanical skill"), ("mentalLoad", "Mental load"), ("riskOfLoss", "Risk of loss"), ("gameKnowledge", "Game knowledge")] {
                    if let Some(r) = m.difficulty.get(key) {
                        tip += &format!("\n{name}: {} of 7, {}", r.level, r.words);
                    }
                }
                if lo != n {
                    tip += &format!("\nVariants range from {} to {} stars; shown: the hardest.", lo, n);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(label("Difficulty"));
                    let s: String = (0..5).map(|i| if i < n { '★' } else { '☆' }).collect();
                    ui.label(RichText::new(s).size(16.0).color(WARN));
                    ui.label(RichText::new(bp::difficulty_word(n)).size(12.5).color(TEXT));
                })
                .response
                .on_hover_text(tip);
            }
            ui.add_space(4.0);
            // tabs
            ui.horizontal(|ui| {
                for (k, name) in ["Overview", "Requirements", "Enemies", "Blueprints"].iter().enumerate() {
                    if ui.selectable_label(self.mission_tab == k as u8, *name).clicked() {
                        self.mission_tab = k as u8;
                    }
                }
            });
            ui.separator();
            match self.mission_tab {
                1 => {
                    let kv = |ui: &mut Ui, k: &str, v: String| {
                        ui.label(label(k));
                        ui.add(Label::new(RichText::new(v).size(12.5).color(TEXT)).wrap());
                        ui.add_space(4.0);
                    };
                    let places = if m.places.is_empty() { "Wherever the contractor offers it (no region set)".to_string() } else { m.places.join(", ") };
                    kv(ui, "Offered in", places);
                    kv(ui, "Chain", match m.chain.as_deref() {
                        Some("intro") => "Introduction: offered once, opens the contractor's other missions".into(),
                        Some(_) => "Follows an earlier mission from this contractor".into(),
                        None => "None: open to anyone who can see it".into(),
                    });
                    kv(ui, "Reputation", if m.ranks.is_empty() { "No rank needed".into() } else { m.ranks.join(" + ") });
                    kv(ui, "Law", if m.illegal { "Illegal contract".into() } else { "Legal".into() });
                    if let Some(t) = m.minutes.filter(|t| *t > 0.0) {
                        kv(ui, "Expected time", format!("About {t:.0} min"));
                    }
                    if let Some(s) = m.shareable {
                        kv(ui, "Party", if s { "Shareable: party members can join".into() } else { "Solo: can't be shared".into() });
                    }
                    if m.buyin > 0 {
                        kv(ui, "Buy-in", format!("{} aUEC to accept", thousands(m.buyin)));
                    }
                    ui.label(label("Opens up"));
                    if m.opens.is_empty() {
                        ui.label(RichText::new("Nothing in this build needs it completed").size(12.5).color(DIM));
                    } else {
                        for o in &m.opens {
                            let n = if o.count > 1 { format!(" ({})", o.count) } else { String::new() };
                            let who = if o.contractor != m.contractor && !o.contractor.is_empty() { format!(" · {}", o.contractor) } else { String::new() };
                            ui.add(Label::new(RichText::new(format!("› {}{n}{who}", o.title)).size(12.5).color(BLUE_TXT)).wrap());
                        }
                        ui.label(RichText::new(format!("{} follow-up contracts in all.", m.opens_total)).size(11.0).color(FAINT));
                    }
                }
                2 => {
                    if m.enemies.is_empty() {
                        ui.label(RichText::new("No ship spawns in the mission data (on-foot or objective-only mission).").size(12.5).color(DIM));
                    }
                    // by side only (hostile / protect / objective): the game's own group names
                    // (waves, wrappers) mean nothing to the player; same ship kind merged
                    for (key, title, col) in [("hostile", "Hostile", BAD), ("protect", "Protect", OK), ("objective", "Objective", BLUE_TXT)] {
                        let mut ships: Vec<(u32, u32, &str)> = Vec::new();
                        for o in m.enemies.iter().filter(|g| g.side == key).flat_map(|g| &g.options) {
                            match ships.iter_mut().find(|s| s.2 == o.what) {
                                Some(s) => {
                                    s.0 = s.0.min(o.min);
                                    s.1 = s.1.max(o.max);
                                }
                                None => ships.push((o.min, o.max, &o.what)),
                            }
                        }
                        if ships.is_empty() {
                            continue;
                        }
                        ui.label(label(title));
                        for (lo, hi, what) in ships {
                            ui.horizontal(|ui| {
                                let n = if lo == hi { lo.to_string() } else { format!("{lo}–{hi}") };
                                left_cell(ui, 34.0, RichText::new(n).size(12.5).strong().monospace().color(col));
                                ui.add(Label::new(RichText::new(what).size(12.5).color(TEXT)).wrap());
                            });
                        }
                        ui.add_space(4.0);
                    }
                }
                3 => {
                    for p in &m.pools {
                        let members = bp::pool_members(&p.pool);
                        ui.label(RichText::new(format!("{} blueprints · {:.0} % chance per completion", members.len(), p.chance * 100.0)).size(11.5).color(FAINT));
                        for x in members {
                            let owned = st.owns(&x.id);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(if owned { "✔" } else { "·" }).size(12.0).color(if owned { OK } else { FAINT }));
                                let col = if x.id == b.id { BLUE_TXT } else if owned { TEXT } else { DIM };
                                ui.label(RichText::new(&x.name).size(12.5).color(col));
                            });
                        }
                        ui.add_space(4.0);
                    }
                }
                _ => {
                    if m.briefs.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Variant {} of {}", self.variant + 1, m.briefs.len())).size(11.0).color(FAINT));
                            if ui.small_button("‹").clicked() {
                                self.variant = (self.variant + m.briefs.len() - 1) % m.briefs.len();
                            }
                            if ui.small_button("›").clicked() {
                                self.variant = (self.variant + 1) % m.briefs.len();
                            }
                        });
                    }
                    brief(ui, &m.briefs[self.variant.min(m.briefs.len() - 1)]);
                }
            }
            ui.add_space(6.0);
            ui.separator();
            // rewards: aUEC, reputation, items, this blueprint's odds, buy-in (only when there is one)
            ui.label(label("Rewards"));
            let row = |ui: &mut Ui, k: &str, v: RichText| {
                ui.horizontal(|ui| {
                    left_cell(ui, 88.0, RichText::new(k).size(12.0).color(DIM));
                    ui.add(Label::new(v).wrap());
                });
            };
            let (t, c) = reward_text(m);
            row(ui, "aUEC", RichText::new(t).size(13.5).strong().monospace().color(c));
            for r in &m.reputation {
                let amt = if r.min == r.max { format!("{:+}", r.min) } else { format!("{:+} to {:+}", r.min, r.max) };
                row(ui, "Reputation", RichText::new(format!("{amt}  {}", r.faction)).size(13.0).strong().monospace().color(OK));
            }
            let fixed: Vec<String> = m.items.iter().filter(|i| !i.choice).map(|i| format!("{} × {}", i.amount, i.name)).collect();
            if !fixed.is_empty() {
                row(ui, "Items", RichText::new(fixed.join(", ")).size(12.5).color(TEXT));
            }
            let pick: Vec<String> = m.items.iter().filter(|i| i.choice).map(|i| format!("{} × {}", i.amount, i.name)).collect();
            if !pick.is_empty() {
                row(ui, "Item, one of", RichText::new(pick.join(", ")).size(12.5).color(TEXT));
            }
            if let Some(p) = m.pools.iter().find(|p| b.pools.contains(&p.pool)) {
                let n = bp::pool_members(&p.pool).len();
                row(ui, "Blueprint", RichText::new(format!("1 of {n} in pool · {:.0} %", p.chance * 100.0)).size(13.0).strong().monospace().color(OK));
            }
            if m.buyin > 0 {
                row(ui, "Buy-in", RichText::new(format!("{} aUEC", thousands(m.buyin))).size(13.0).monospace().color(WARN));
            }
            ui.label(RichText::new("[LOCATION] and the like are filled in by the game when the mission is offered.").size(10.5).color(FAINT));
        });
    }
}

// ---------------------------------------------------------------- the craft view

use crate::crafting as cr;

/// "0.36 SCU" / "1.08 SCU", trailing zeros cut.
fn scu(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} SCU")
}

/// A stat value as the game shows it.
fn stat_value(v: f64, unit: &str) -> String {
    let n = |d: usize| {
        let s = format!("{:.*}", d, v.abs());
        let (int, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((s.clone(), None));
        let mut g = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(c);
        }
        let sign = if v < 0.0 { "-" } else { "" };
        match frac {
            Some(f) => format!("{sign}{g}.{f}"),
            None => format!("{sign}{g}"),
        }
    };
    match unit {
        "rpm" => format!("{} rpm", n(2)),
        "m" => format!("{} m", n(0)),
        "c" => format!("{}{} °C", if v > 0.0 { "+" } else { "" }, n(1)),
        "mrem" => format!("{} mRem", n(1)),
        "mrems" => format!("{} mRem/s", n(2)),
        _ if v.fract() == 0.0 => n(0), // whole numbers (power pips) without decimals
        _ if v.abs() < 100.0 => n(2),
        _ => n(0),
    }
}

/// A standard stat as the Result panel lists it: "2,220", "45 m", "-30 °C", "14.3 s".
fn info_value(v: f64, unit: &str) -> String {
    let n = if v.fract().abs() < 1e-9 && v.abs() >= 1.0 {
        // whole numbers with thousands separators: 2,220 · 40 · -30
        let d = format!("{}", v.abs() as i64);
        let mut g = String::new();
        for (i, c) in d.chars().enumerate() {
            if i > 0 && (d.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(c);
        }
        if v < 0.0 { format!("-{g}") } else { g }
    } else if v.abs() < 0.1 {
        format!("{v:.4}").trim_end_matches('0').to_string()
    } else {
        format!("{v:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
    };
    match unit {
        "" => n,
        "%" => format!("{n} %"),
        u => format!("{n} {u}"),
    }
}

/// A place on the craft view; "" is what has none set.
fn at_text(place: &str) -> &str {
    if place.is_empty() { "No location set" } else { place }
}

/// How much of a material one craft takes (all its slots), and the lowest quality they accept.
fn needed(r: &cr::Recipe, mat: &str) -> (f64, u32) {
    r.slots.iter().filter_map(|s| s.options.first().filter(|o| o.0 == mat).map(|o| (o.1, s.min))).fold((0.0, 0), |a, b| (a.0 + b.0, a.1.max(b.1)))
}

/// Where to craft it: the place with enough of the most materials; the last one used if that's as good.
fn best_place(r: &cr::Recipe, stacks: &[st::Stack], last: &str) -> String {
    let mats: BTreeSet<&String> = r.slots.iter().filter_map(|s| s.options.first()).map(|o| &o.0).collect();
    let covers = |p: &str| {
        mats.iter().filter(|m| {
            let (need, min) = needed(r, m);
            stacks.iter().any(|s| s.material == ***m && s.place == p && s.quality >= min && st::enough(s.amount, need))
        }).count()
    };
    let places: BTreeSet<&str> = stacks.iter().map(|s| s.place.as_str()).collect();
    places.into_iter().max_by_key(|p| (covers(p), *p == last, !p.is_empty())).unwrap_or_default().to_string()
}

impl BlueprintsUi {
    /// Works out what can be crafted of these, when they or your storage changed.
    fn find_can(&mut self, owned: BTreeSet<String>) {
        let stacks = st::stacks();
        if self.can.0 != stacks || self.can.1 != owned {
            let can = owned.iter().filter_map(|id| Some((id.clone(), cp::can(&cp::needs(cr::recipe(id)?, 0), &stacks, "")?))).collect();
            self.almost = owned.iter().filter_map(|id| Some((id.clone(), cp::almost(&cp::needs(cr::recipe(id)?, 0), &stacks)?))).collect();
            self.can = (stacks, owned, can);
        }
    }

    /// Almost there: where to get the material the picked blueprint is short of, or the picked material.
    fn missing_card(&self, ui: &mut Ui) {
        if self.tab != Tab::Almost {
            return;
        }
        let of = self.selected.as_ref().and_then(|id| self.almost.get(id)).map(|a| &a.need.material);
        let Some(mat) = of.or(self.short_of.as_ref()) else { return };
        card(ui, |ui| {
            header(ui, "Where to get it", |_| {});
            ui.horizontal(|ui| {
                ui.label(RichText::new(mat).size(15.0).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(cr::method(mat)).size(11.0).color(DIM));
                });
            });
            craft_list_ui::sources(ui, mat);
        });
    }

    /// The craft view set for what's there: how many, where, and qualities there's enough of. The one
    /// you typed last stays if it will do; else the best.
    fn craft_with(&mut self, id: &str, n: u32, place: Option<String>, quality: u32) {
        let Some(r) = cr::recipe(id) else { return };
        self.make = n.max(1);
        if let Some(p) = place {
            self.craft_at = p;
        }
        let stacks = st::stacks();
        for need in cp::needs(r, quality).iter().filter(|x| !cr::any_quality(r, &x.material)) {
            let amount = need.amount * self.make as f64;
            let fits = |s: &&st::Stack| s.material == need.material && s.place == self.craft_at && s.quality >= need.min && st::enough(s.amount, amount);
            let typed = self.qualities.get(&need.material).copied();
            let best = stacks.iter().filter(fits).map(|s| s.quality).max();
            if let Some(q) = best.filter(|_| !stacks.iter().filter(fits).any(|s| Some(s.quality) == typed)) {
                self.qualities.insert(need.material.clone(), q);
            }
        }
        self.q_text.clear();
    }

    fn open_craft(&mut self, id: &str) {
        self.craft_of = Some(id.to_string());
        self.make = 1;
        self.q_text.clear();
        self.picked.clear();
        self.taken = None;
        self.unlisted = None;
        self.craft_note = None;
        if let Some(r) = cr::recipe(id) {
            self.craft_at = best_place(r, &st::stacks(), &self.craft_at);
        }
    }

    /// The quality for each slot: the material's last typed quality, 500 if none yet. Where quality
    /// changes nothing: the one clicked, else the lowest here that's enough, to keep the best.
    fn slot_qualities(&self, r: &cr::Recipe) -> Vec<u32> {
        let stacks = st::stacks();
        let one = |mat: &String| {
            if !cr::any_quality(r, mat) {
                return self.qualities.get(mat).copied().unwrap_or(500);
            }
            if let Some(q) = self.picked.get(mat) {
                return *q;
            }
            let (need, min) = needed(r, mat);
            let need = need * self.make as f64;
            let here = || stacks.iter().filter(|s| &s.material == mat && s.place == self.craft_at && s.quality >= min);
            here().filter(|s| st::enough(s.amount, need)).map(|s| s.quality).min().or(here().max_by(|a, b| a.amount.total_cmp(&b.amount)).map(|s| s.quality)).unwrap_or(min.max(500))
        };
        r.slots.iter().map(|s| s.options.first().map_or(500, |o| one(&o.0))).collect()
    }

    /// What n crafts take from storage at the chosen qualities: one line per material
    /// (slots of the same material together).
    fn from_storage(&self, r: &cr::Recipe) -> Vec<st::Stack> {
        let mut out: Vec<st::Stack> = Vec::new();
        for (s, q) in r.slots.iter().zip(self.slot_qualities(r)) {
            let Some((mat, amount, _)) = s.options.first() else { continue };
            let q = if st::qualities(mat).is_some() { q } else { st::NO_QUALITY };
            let need = amount * self.make as f64;
            match out.iter_mut().find(|o| &o.material == mat) {
                Some(o) => o.amount += need,
                None => out.push(st::stack(mat, q, need)),
            }
        }
        out
    }

    /// Materials whose chosen quality the game refuses for this recipe.
    fn too_low(&self, r: &cr::Recipe) -> Vec<String> {
        r.slots.iter().zip(self.slot_qualities(r)).filter(|(s, q)| *q < s.min).filter_map(|(s, _)| s.options.first().map(|o| format!("{} must be quality {} or better", o.0, s.min))).collect()
    }

    /// Under a slot's amount: what you hold of it where you're crafting, and where else if that's too
    /// little. A click uses that quality.
    fn held_row(&self, ui: &mut Ui, mat: &str, min: u32, all: &[st::Stack], needs: &[st::Stack]) -> Option<u32> {
        let stacks: &[st::Stack] = &all.iter().filter(|s| s.place == self.craft_at).cloned().collect::<Vec<_>>();
        let need = needs.iter().find(|n| n.material == mat)?;
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
            ui.label(label("You have here"));
            let mine: Vec<&st::Stack> = stacks.iter().filter(|s| s.material == mat).collect();
            if mine.is_empty() {
                ui.label(RichText::new("none").size(12.0).color(FAINT));
            }
            for s in &mine {
                let on = s.quality == need.quality;
                let chip = egui::Button::new(RichText::new(if s.quality == st::NO_QUALITY { st::amount_text(mat, s.amount) } else { format!("{} · {}", s.quality, st::amount_text(mat, s.amount)) }).size(12.0).color(if on { BLUE_TXT } else { DIM }))
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0_f32, if on { BLUE_TXT } else { LINE2 }))
                    .fill(INSET)
                    .wrap_mode(egui::TextWrapMode::Extend);
                let ok = s.quality >= min;
                if ui.add_enabled(ok, chip).on_disabled_hover_text(format!("This slot needs quality {min} or better")).clicked() && s.quality != st::NO_QUALITY {
                    pick = Some(s.quality);
                }
            }
            if !mine.is_empty() {
                let h = st::held(stacks, mat, need.quality);
                let (text, c) = if need.quality < min {
                    (format!("{} is too low", need.quality), BAD)
                } else if h == 0.0 {
                    (format!("none at {}", need.quality), FAINT)
                } else if st::enough(h, need.amount) {
                    (format!("{} left", st::amount_text(mat, (h - need.amount).max(0.0))), OK)
                } else {
                    (format!("{} short", st::amount_text(mat, need.amount - h)), BAD)
                };
                ui.label(RichText::new(text).size(12.0).color(c));
            }
        });
        if !st::enough(st::held(stacks, mat, need.quality), need.amount) {
            let mut other: std::collections::BTreeMap<&str, f64> = Default::default();
            for s in all.iter().filter(|s| s.material == mat && s.place != self.craft_at && s.quality >= min) {
                *other.entry(at_text(&s.place)).or_default() += s.amount;
            }
            if !other.is_empty() {
                let t = other.iter().map(|(p, v)| format!("{} ({})", p, st::amount_text(mat, (v * 1e4).round() / 1e4))).collect::<Vec<_>>().join(", ");
                ui.add(Label::new(RichText::new(format!("Elsewhere: {t}")).size(12.0).color(WARN)).wrap()).on_hover_text("Bring it here and record the move on the Storage page, or craft there");
            }
        }
        pick
    }

    /// Takes the materials off storage, with Undo.
    fn subtract_row(&mut self, ui: &mut Ui, b: &Bp, stacks: &[st::Stack], needs: &[st::Stack], too_low: &[String]) {
        if needs.is_empty() || (stacks.is_empty() && self.taken.is_none()) {
            return;
        }
        let stacks: &[st::Stack] = &stacks.iter().filter(|s| s.place == self.craft_at).cloned().collect::<Vec<_>>();
        let place = if self.craft_at.is_empty() { String::new() } else { format!(" at {}", self.craft_at) };
        ui.add_space(4.0);
        let what = if self.make == 1 { "1 craft".to_string() } else { format!("{} crafts", self.make) };
        let short: Vec<String> = needs.iter().filter(|n| !st::enough(st::held(stacks, &n.material, n.quality), n.amount)).map(|n| n.name()).collect();
        let ok = short.is_empty() && too_low.is_empty();
        let button = egui::Button::new(RichText::new(format!("Subtract materials for {what}")).size(14.0).color(if ok { OK } else { DIM })).fill(if ok { Color32::from_rgb(0x10, 0x34, 0x28) } else { INSET }).min_size(Vec2::new(ui.available_width(), 30.0));
        if ui.add(button).on_hover_text(format!("Takes what these crafts use off your storage{place}")).clicked() {
            self.craft_note = Some(if ok {
                match st::take_at(needs, &self.craft_at) {
                    Ok(took) => {
                        self.taken = Some(took);
                        // made: off the craft list too
                        let n = self.make;
                        self.unlisted = if self.list.book.list.count(&b.id) > 0 { self.list.change(|l| l.made(&b.id, n)).flatten() } else { None };
                        let list = match (&self.unlisted, self.list.book.list.count(&b.id)) {
                            (None, _) => String::new(),
                            (_, 0) => " That's all of it on your craft list.".into(),
                            (_, n) => format!(" {n} left on your craft list."),
                        };
                        (format!("Took the materials for {what} from storage{place}.{list}"), DIM)
                    }
                    Err(e) => (e, BAD),
                }
            } else if !too_low.is_empty() {
                (format!("{}.", too_low.join(", ")), BAD)
            } else {
                (format!("Not enough {}{place}.", short.join(", ")), BAD)
            });
        }
        if self.craft_note.is_none() && self.taken.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some((t, c)) = &self.craft_note {
                ui.label(RichText::new(t).size(12.0).color(*c));
            }
            if self.taken.is_some() && ui.small_button("Undo").on_hover_text("Put back what was last subtracted").clicked() {
                self.craft_note = Some(match st::add(self.taken.as_deref().unwrap_or_default()) {
                    Ok(()) => {
                        self.taken = None;
                        if let Some(was) = self.unlisted.take() {
                            self.list.change(|l| l.put_back(was));
                        }
                        ("Put back in storage.".into(), DIM)
                    }
                    Err(e) => (e, BAD),
                });
            }
        });
    }

    /// A quality for a material: every slot that uses it shows the same.
    fn use_quality(&mut self, r: &cr::Recipe, mat: &str, q: u32, but: Option<usize>) {
        if cr::any_quality(r, mat) {
            self.picked.insert(mat.to_string(), q);
            return;
        }
        self.qualities.insert(mat.to_string(), q);
        for (j, s) in r.slots.iter().enumerate() {
            if Some(j) != but && s.options.first().is_some_and(|o| o.0 == mat) {
                if let Some(t) = self.q_text.get_mut(j) {
                    *t = q.to_string();
                }
            }
        }
    }

    fn craft_card(&mut self, ui: &mut Ui, b: &Bp) {
        let Some(r) = cr::recipe(&b.id) else { return };
        if self.q_text.len() != r.slots.len() {
            self.q_text = self.slot_qualities(r).iter().map(|q| q.to_string()).collect();
        }
        let mut save = false;
        let stacks = st::stacks();
        card(ui, |ui| {
            header(ui, "Craft", |ui| {
                if ui.button("Back").on_hover_text("Back to the blueprint (Esc)").clicked() {
                    self.craft_of = None;
                }
            });
            ui.add(Label::new(big(bp::shown_name(&b.name), 18.0, TEXT)).wrap());
            let maker = if b.maker.is_empty() { String::new() } else { format!("{} · ", b.maker) };
            ui.label(RichText::new(format!("{maker}{}", bp::type_label(&b.kind))).size(12.0).color(DIM));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(label("Make"));
                if ui.small_button("−").clicked() && self.make > 1 {
                    self.make -= 1;
                }
                let mut t = self.make.to_string();
                let r = Frame::new()
                    .fill(Color32::from_rgb(0x08, 0x0c, 0x12))
                    .stroke(Stroke::new(1.0_f32, LINE2))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(4, 1))
                    .show(ui, |ui| ui.add(egui::TextEdit::singleline(&mut t).frame(false).desired_width(30.0).horizontal_align(Align::Center)))
                    .inner;
                if r.changed() {
                    self.make = t.trim().parse::<u32>().unwrap_or(1).clamp(1, 999);
                }
                if ui.small_button("+").clicked() && self.make < 999 {
                    self.make += 1;
                }
                if b.seconds > 0 {
                    let each = if self.make > 1 { format!("  ({} each)", craft_time(b.seconds)) } else { String::new() };
                    ui.label(RichText::new(format!("Craft time {}{each}", craft_time(b.seconds * self.make))).size(12.0).color(DIM));
                }
            });
            if ui.horizontal(|ui| self.list.add_button(ui, b, self.make)).inner {
                self.craft_of = None;
            }
            if !stacks.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(label("Crafting at"));
                    let before = self.craft_at.clone();
                    egui::ComboBox::from_id_salt("craft-at").selected_text(at_text(&before)).width(ui.available_width() - 8.0).height(380.0).truncate().show_ui(ui, |ui| {
                        let mut all = storage_ui::used_places();
                        if stacks.iter().any(|s| s.place.is_empty()) {
                            all.push(String::new());
                        }
                        for p in all {
                            ui.selectable_value(&mut self.craft_at, p.clone(), at_text(&p));
                        }
                    }).response.on_hover_text("Only what's kept there counts, and is taken off your storage");
                    if self.craft_at != before {
                        self.picked.clear();
                        self.craft_note = None;
                    }
                });
            }
            ui.add_space(4.0);
            let w = ui.available_width();
            let needs = self.from_storage(r);
            let used = self.slot_qualities(r);
            for (i, s) in r.slots.iter().enumerate() {
                let Some((mat, amount, count)) = s.options.first().cloned() else { continue };
                Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(w - 22.0);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    // slot name · material and amount for n crafts · what it moves
                    ui.label(label(&s.name));
                    let (tot, each) = if count {
                        (format!("{mat}  × {}", amount as u32 * self.make), format!("{} each", amount as u32))
                    } else {
                        (format!("{mat}  {}", scu(amount * self.make as f64)), format!("{} each", scu(amount)))
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tot).size(15.0).color(TEXT));
                        if self.make > 1 {
                            ui.label(RichText::new(each).size(11.0).color(FAINT));
                        }
                        if s.options.len() > 1 {
                            let alt: Vec<String> = s.options[1..].iter().map(|o| o.0.clone()).collect();
                            ui.label(RichText::new(format!("or {}", alt.join(", "))).size(11.0).color(FAINT));
                        }
                        if s.min > 0 {
                            let low = used[i] < s.min;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(format!("needs quality {}+", s.min)).size(12.0).color(if low { BAD } else { OK })).on_hover_text("The game refuses anything lower in this slot");
                            });
                        }
                    });
                    if !stacks.is_empty() {
                        if let Some(q) = self.held_row(ui, &mat, s.min, &stacks, &needs) {
                            self.use_quality(r, &mat, q, None);
                            save = true;
                        }
                    }
                    if s.mods.is_empty() {
                        ui.label(RichText::new("Quality doesn't change the item").size(11.0).color(FAINT));
                        return;
                    }
                    // the quality: typed, or dragged on the band bar
                    let mut q = self.qualities.get(&mat).copied().unwrap_or(500);
                    let before = q;
                    let m = cr::material(&mat);
                    ui.horizontal(|ui| {
                        ui.label(label("Quality"));
                        let resp = Frame::new()
                            .fill(Color32::from_rgb(0x08, 0x0c, 0x12))
                            .stroke(Stroke::new(1.0_f32, BLUE_TXT.gamma_multiply(0.7)))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(4, 1))
                            .show(ui, |ui| ui.add(egui::TextEdit::singleline(&mut self.q_text[i]).frame(false).desired_width(40.0).horizontal_align(Align::Max).font(egui::TextStyle::Monospace)))
                            .inner;
                        if resp.changed() {
                            if let Ok(v) = self.q_text[i].trim().parse::<u32>() {
                                q = v.min(1000);
                                save = true;
                            }
                        }
                        if resp.lost_focus() {
                            self.q_text[i] = q.to_string();
                        }
                        let counts = cr::counts_as(&mat, q);
                        let band = m.and_then(|m| m.band(q)).map(|b| format!("  (band {}–{})", b[0], b[1])).unwrap_or_default();
                        ui.add(Label::new(RichText::new(format!("counts as {counts}{band}")).size(12.0).color(DIM)).truncate());
                    });
                    // the band bar
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::click_and_drag());
                    let p = ui.painter();
                    let x = |v: f32| rect.left() + rect.width() * v / 1000.0;
                    let track = Rect::from_min_max(pos2(rect.left(), rect.center().y - 4.0), pos2(rect.right(), rect.center().y + 4.0));
                    match m {
                        Some(m) => {
                            for bd in &m.bands {
                                let on = (bd[0]..=bd[1]).contains(&q);
                                let r = Rect::from_min_max(pos2(x(bd[0] as f32) + 1.0, track.top()), pos2((x(bd[1] as f32 + 1.0) - 1.0).max(x(bd[0] as f32) + 2.0), track.bottom()));
                                p.rect_filled(r, 1.0, if on { Color32::from_rgb(0x2e, 0x68, 0x8c) } else { Color32::from_rgb(0x1c, 0x26, 0x34) });
                            }
                        }
                        None => {
                            p.rect_filled(track, 1.0, Color32::from_rgb(0x1c, 0x26, 0x34));
                        }
                    }
                    p.circle_filled(pos2(x(q as f32), rect.center().y), 6.5, BLUE_TXT);
                    if resp.dragged() || resp.clicked() {
                        if let Some(pt) = resp.interact_pointer_pos() {
                            q = (((pt.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * 1000.0).round() as u32;
                            self.q_text[i] = q.to_string();
                            save = true;
                        }
                    }
                    if q != before {
                        self.use_quality(r, &mat, q, Some(i));
                    }
                    // what this slot does to each stat it moves, at this quality
                    let counts = cr::counts_as(&mat, q);
                    for md in &s.mods {
                        let name = cr::data().stats.get(&md.0).map(|st| if r.kind == "WeaponMining" { st.laser.clone().unwrap_or(st.name.clone()) } else { st.name.clone() }).unwrap_or(md.0.clone());
                        // shown as the game shows it: + = better (a lower-is-better stat flips)
                        let sign = if md.lower_better() { -1.0 } else { 1.0 };
                        let (range, change, good) = if md.additive() {
                            let d = cr::modifier(md, counts) * sign;
                            (format!("{:+} to {:+}", (md.start() * sign) as i64, (md.end() * sign) as i64), format!("{:+}", d as i64), d >= 0.0)
                        } else {
                            let p = (cr::modifier(md, counts) - 1.0) * 100.0 * sign;
                            (format!("×{} – ×{}", md.start(), md.end()), format!("{p:+.2} %"), p >= 0.0)
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&name).size(12.0).color(TEXT));
                            ui.label(RichText::new(range).size(11.0).color(FAINT));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(change).size(12.5).strong().color(if good { OK } else { BAD }));
                            });
                        });
                    }
                });
            }
            self.subtract_row(ui, b, &stacks, &self.from_storage(r), &self.too_low(r));
            // which slots deserve the best material
            let outs = cr::outcomes(r, &self.slot_qualities(r));
            if let Some(o) = outs.iter().find(|o| cr::slots_moving(r, &o.stat).len() > 1) {
                let set = cr::slots_moving(r, &o.stat);
                let names: Vec<String> = set.iter().map(|&k| r.slots[k].name.clone()).collect();
                // every stat these same slots share
                let stats: Vec<String> = outs.iter().filter(|x| cr::slots_moving(r, &x.stat) == set).map(|x| x.name.clone()).collect();
                let stats = match stats.len() {
                    0 | 1 => o.name.clone(),
                    n => format!("{} and {}", stats[..n - 1].join(", "), stats[n - 1]),
                };
                let both = if names.len() == 2 { "both" } else { "all" };
                ui.add_space(2.0);
                Frame::new().fill(Color32::from_rgb(0x0c, 0x1a, 0x16)).stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x1e, 0x50, 0x3c))).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(w - 22.0);
                    ui.add(Label::new(RichText::new(format!("{} {both} move {stats}: their effects add up, so they're the place for your best material.", names.join(" and "))).size(12.0).color(OK)).wrap());
                });
            }
        });
        if save {
            cr::save_qualities(&self.qualities);
        }
    }

    fn result_card(&mut self, ui: &mut Ui, b: &Bp) {
        let Some(r) = cr::recipe(&b.id) else { return };
        let outs = cr::outcomes(r, &self.slot_qualities(r));
        card(ui, |ui| {
            header(ui, "Result", |_| {});
            if outs.is_empty() {
                ui.label(RichText::new("Material quality doesn't change this item.").size(12.5).color(DIM));
            }
            for o in &outs {
                ui.add_space(2.0);
                ui.label(label(&o.name));
                let change = o.change_text();
                let good = o.not_worse();
                ui.horizontal(|ui| {
                    match o.value() {
                        Some(v) => {
                            ui.label(big(stat_value(v, &o.unit), 22.0, TEXT));
                            ui.label(RichText::new(format!("standard {}", stat_value(o.base.unwrap_or(0.0), &o.unit))).size(11.5).color(DIM));
                        }
                        None => {
                            ui.label(big(change.clone(), 22.0, TEXT));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&change).size(14.0).strong().color(if good { OK } else { BAD }));
                    });
                });
                // worst · standard · best
                let (lo, hi) = (o.worst.min(o.best), o.worst.max(o.best));
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 8.0), Sense::hover());
                let p = ui.painter();
                // worst on the left, best on the right (a lower-is-better stat runs the other way)
                let x = |f: f64| {
                    let t = ((f - lo) / (hi - lo).max(1e-9)).clamp(0.0, 1.0);
                    rect.left() + rect.width() * (if o.lower_better { 1.0 - t } else { t }) as f32
                };
                p.rect_filled(rect.shrink2(Vec2::new(0.0, 1.5)), 2.0, Color32::from_rgb(0x1c, 0x26, 0x34));
                p.rect_filled(Rect::from_min_max(pos2(rect.left(), rect.top() + 1.5), pos2(x(o.factor), rect.bottom() - 1.5)), 2.0, Color32::from_rgb(0x2e, 0xa0, 0x78));
                let std = o.standard();
                p.line_segment([pos2(x(std), rect.top() - 3.0), pos2(x(std), rect.bottom() + 3.0)], Stroke::new(2.0_f32, DIM));
                let end = |f: f64| match o.at(f) {
                    Some(v) => stat_value(v, &o.unit),
                    None if o.additive => format!("{:+}", (if o.lower_better { -f } else { f }) as i64),
                    None => {
                        let p = (f - 1.0) * 100.0;
                        format!("{:+.1} %", if o.lower_better { -p } else { p })
                    }
                };
                ui.horizontal(|ui| {
                    let (left, right) = if o.lower_better { (end(hi), end(lo)) } else { (end(lo), end(hi)) };
                    ui.label(RichText::new(left).size(10.5).monospace().color(FAINT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(right).size(10.5).monospace().color(FAINT));
                        ui.centered_and_justified(|ui| {
                            ui.label(RichText::new("worst · standard · best").size(10.0).color(FAINT));
                        });
                    });
                });
            }
            // the item's other stats, at their standard values
            let mut other: Vec<(&str, String)> = cr::other_stats(r, &outs).into_iter().map(|(_, name, v, unit)| (name.as_str(), v.as_f64().map_or_else(|| v.as_str().unwrap_or("").to_string(), |x| info_value(x, unit)))).collect();
            // an item quality doesn't change (an attachment): what the game's description lists too
            if outs.is_empty() {
                let said = bp::item_info(&b.item).map(|i| i.stats.as_slice()).unwrap_or_default();
                let more: Vec<_> = said.iter().filter(|(k, _)| !other.iter().any(|o| o.0.eq_ignore_ascii_case(k))).map(|(k, v)| (k.as_str(), v.clone())).collect();
                other.splice(0..0, more);
                if other.is_empty() {
                    ui.label(RichText::new("The game lists no stats for it.").size(12.5).color(DIM));
                }
            }
            if !other.is_empty() {
                ui.add_space(4.0);
                ui.separator();
                ui.label(label(if outs.is_empty() { "Base stats" } else { "Other stats" }));
                for (name, shown) in other {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).size(12.0).color(DIM));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(shown).size(12.5).monospace().color(TEXT));
                        });
                    });
                }
            }
            ui.add_space(6.0);
            let how = if outs.is_empty() { "From the game files." } else { "Each material's quality counts as its band's value; slots that move the same stat add up (checked in game). Other stats are the standard item's, from the game files." };
            ui.label(RichText::new(how).size(10.5).color(FAINT));
            if outs.iter().any(|o| o.base.is_none() && o.unit != "pct") {
                ui.label(RichText::new("Where only a % shows, the standard value isn't read from the game files yet.").size(10.5).color(FAINT));
            }
        });
    }

    fn where_card(&mut self, ui: &mut Ui, b: &Bp) {
        let Some(r) = cr::recipe(&b.id) else { return };
        let qs = self.slot_qualities(r);
        card(ui, |ui| {
            header(ui, "Where to get it", |_| {});
            let mut seen: Vec<String> = Vec::new();
            for (i, s) in r.slots.iter().enumerate() {
                let Some(mat) = s.options.first().map(|o| o.0.clone()) else { continue };
                if seen.contains(&mat) {
                    continue;
                }
                seen.push(mat.clone());
                if seen.len() > 1 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&mat).size(15.0).color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(cr::method(&mat)).size(11.0).color(DIM));
                    });
                });
                let kv_row = |ui: &mut Ui, k: &str, v: &str, c: Color32| {
                    ui.horizontal(|ui| {
                        ui.add(Label::new(RichText::new(k).size(12.0).color(TEXT)).truncate());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(v).size(12.0).monospace().color(c));
                        });
                    });
                };
                craft_list_ui::sources(ui, &mat);
                if !s.mods.is_empty() {
                    let q = qs[i];
                    let start = cr::material(&mat).and_then(|m| m.band(q)).map(|b| b[0]).unwrap_or(q);
                    let ch = cr::chances(&mat, q);
                    if !ch.is_empty() {
                        ui.label(label(&format!("Chance it's as good as yours ({start}+)")));
                        for (where_, c) in ch {
                            kv_row(ui, &where_, &format!("{:.0} %", c * 100.0), TEXT);
                        }
                    }
                }
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Share = how much of the rocks there are this material, as the harvestable map shows it.").size(10.5).color(FAINT));
            if ui.button("Open the map").clicked() {
                crate::resources::open_map(None);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_contract_cards_link_opens_the_missions_of_a_blueprint_you_lack() {
        let r = crate::contracts::rewards("Neutralize UEE Threat: Agnolo Canton", "InterSec Defense Solutions").unwrap();
        let k = r.missions[0];
        let pool = bp::missions()[k].pools[0].pool.clone();
        let members = bp::pool_members(&pool);
        // you have the first of the pool: the link opens on another one
        let mut st = Store::default();
        st.owned.push(Owned { id: Some(members[0].id.clone()), name: members[0].name.clone(), date: String::new(), source: "added".into() });
        let mut ui = BlueprintsUi::with(Arc::new(Mutex::new(st)));
        ui.show_mission(k);
        assert!(ui.open);
        assert_eq!(ui.mission, Some(k));
        let id = ui.missions_of.clone().unwrap();
        assert_ne!(id, members[0].id);
        assert!(bp::missions_for(bp::by_id(&id).unwrap()).contains(&k), "that blueprint's missions list the contract");
    }

    #[test]
    fn active_ship_components_and_weapons_say_what_they_are() {
        // every ship component you can get the blueprint of has its size, grade, class, type and text
        let comps: Vec<&Bp> = bp::catalog().iter().filter(|b| b.group == "Ship components" && b.receivable).collect();
        assert!(comps.len() >= 150, "{}", comps.len());
        for b in &comps {
            let i = bp::item_info(&b.item).unwrap_or_else(|| panic!("no details for {}", b.item));
            assert_eq!(i.tags().len(), 4, "{}: {i:?}", b.item);
            assert!(i.text.as_ref().is_some_and(|t| !t.contains("Size:") && !t.contains("\\n")), "{}: {i:?}", b.item);
        }
        let i = bp::item_info("POWR_AEGS_S02_Bolide_SCItem").unwrap();
        assert_eq!(i.tags(), ["Size 2", "Grade B", "Military", "Power plant"]);
        // mining, salvage and utility: their stats; a mining laser's "Size: S0" is its size
        let h = bp::item_info("Mining_Laser_THCN_Helix_S0").unwrap();
        assert_eq!((h.size, h.grade.as_deref(), h.stats.first().map(|s| s.0.as_str())), (Some(0), Some("B"), Some("Optimal Range")));
        assert!(!h.stats.iter().any(|s| s.0 == "Size"), "{h:?}");
        assert_eq!(bp::item_info("Mining_Modules_Active_Clearcut").unwrap().tags(), ["Mining module"]);
        // FPS weapons and gear: a gun's class and size; an attachment's "Type"; a knife's length isn't a size
        assert_eq!(bp::item_info("gmni_sniper_ballistic_01").map(|i| i.tags()), Some(vec!["Size 3".to_string(), "Ballistic".into(), "Sniper rifle".into()]));
        let fps: Vec<&Bp> = bp::catalog().iter().filter(|b| b.group == "FPS weapons and gear" && b.receivable).collect();
        assert!(fps.len() >= 150, "{}", fps.len());
        for b in &fps {
            let i = bp::item_info(&b.item).unwrap_or_else(|| panic!("no details for {}", b.item));
            assert!(i.kind.is_some() && i.text.is_some(), "{}: {i:?}", b.item);
        }
        // the maker the game shows, where the catalog's is wrong or missing
        assert_eq!(bp::catalog().iter().find(|b| b.item == "Mining_Laser_GRIN_Arbor_S1").map(|b| b.maker.as_str()), Some("Greycat Industrial"));
        // every active armour piece has its series' picture
        for b in bp::catalog().iter().filter(|b| b.group == "Armour" && b.receivable) {
            let p = bp::item_info(&b.item).and_then(|i| i.picture.clone()).unwrap_or_else(|| panic!("no picture key for {}", b.item));
            assert!(crate::pictures::CRAFT.iter().any(|(k, _)| k.eq_ignore_ascii_case(&p)), "{}: no picture {p}", b.item);
        }
        // armour: its type and slot, and its series' picture
        let i = bp::item_info("cds_legacy_armor_heavy_arms_01_01_01").unwrap();
        assert_eq!(i.tags(), ["Heavy armor", "Arms"]);
        assert_eq!(i.picture.as_deref(), Some("cds_legacy_armor_heavy_01_01_01"));
        assert!(i.stats.iter().any(|s| s.0 == "Damage Reduction"), "{i:?}");
        // ammo: "(15 cap)" isn't shown (the capacity is a stat), but stays in the catalog for the logs
        assert_eq!(bp::shown_name("A03 Sniper Rifle Magazine (15 cap)"), "A03 Sniper Rifle Magazine");
        assert_eq!(bp::shown_name("Mag (Grade AA)"), "Mag (Grade AA)");
        assert!(bp::catalog().iter().any(|b| b.name == "A03 Sniper Rifle Magazine (15 cap)" && b.maker == "Gemini"));
        // ship weapons: size and type (the files give them no grade or class), and their text
        let guns: Vec<&Bp> = bp::catalog().iter().filter(|b| b.group == "Ship weapons" && b.receivable).collect();
        assert!(guns.len() >= 80, "{}", guns.len());
        for b in &guns {
            let i = bp::item_info(&b.item).unwrap_or_else(|| panic!("no details for {}", b.item));
            assert!(i.size.is_some() && i.kind.is_some() && i.grade.is_none() && i.text.is_some(), "{}: {i:?}", b.item);
        }
        // and every built-in picture is of a blueprint's item, and decodes
        // (an armour set's picture is named for its series, which its pieces point to)
        for (class, bytes) in crate::pictures::CRAFT {
            let used = bp::catalog().iter().any(|b| b.item.eq_ignore_ascii_case(class) || bp::item_info(&b.item).and_then(|i| i.picture.as_deref()).is_some_and(|p| p.eq_ignore_ascii_case(class)));
            assert!(used, "a picture for no blueprint: {class}");
            image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).unwrap_or_else(|e| panic!("{class}: {e}"));
        }
    }

    #[test]
    fn subtract_and_undo_by_clicking() {
        // the made-up storage: Aluminum 742 0.31, Hephaestanite 688 0.05, Iron 521 0.4
        let b = bp::catalog().iter().find(|b| b.name == "P4-AR Rifle").unwrap();
        let mut ui = BlueprintsUi::with(Default::default());
        ui.open_craft(&b.id);
        ui.qualities = [("Aluminum", 742), ("Hephaestanite", 688), ("Iron", 521)].map(|(m, q)| (m.to_string(), q)).into();
        let screen = super::super::clicks::Screen::new();
        // the Iron is at MIC-L1: only what's here counts, and it says where the rest is
        ui.craft_at = String::new();
        let seen = screen.read(&mut |u| ui.craft_card(u, b));
        assert!(seen.iter().any(|t| t.starts_with("Elsewhere: ") && t.contains("MIC-L1 (0.4 SCU)")), "{seen:?}");
        screen.click("Subtract materials for 1 craft", &mut |u| ui.craft_card(u, b));
        assert_eq!(ui.craft_note.as_ref().unwrap().0, "Not enough Iron at quality 521.");
        for (m, q, v) in [("Aluminum", 742, 0.31), ("Hephaestanite", 688, 0.05)] {
            st::relocate(&[st::stack(m, q, v)], "MIC-L1").unwrap();
        }
        ui.craft_at = "MIC-L1".into();
        let now = || ["Aluminum", "Hephaestanite", "Iron"].iter().zip([742, 688, 521]).map(|(m, q)| (st::held(&st::stacks(), m, q) * 1000.0).round() as i64).collect::<Vec<_>>();
        assert_eq!(now(), [310, 50, 400]);
        // three need 0.06 Hephaestanite: nothing is taken
        ui.make = 3;
        assert!(screen.read(&mut |u| ui.craft_card(u, b)).iter().any(|t| t == "0.01 SCU short"));
        screen.click("Subtract materials for 3 crafts", &mut |u| ui.craft_card(u, b));
        assert_eq!(now(), [310, 50, 400]);
        assert_eq!(ui.craft_note.as_ref().unwrap().0, "Not enough Hephaestanite at quality 688 at MIC-L1.");
        // two fit; Undo puts them back, once
        ui.make = 2;
        screen.click("Subtract materials for 2 crafts", &mut |u| ui.craft_card(u, b));
        assert_eq!(now(), [230, 10, 360]);
        screen.click("Undo", &mut |u| ui.craft_card(u, b));
        assert_eq!(now(), [310, 50, 400]);
        assert!(!screen.read(&mut |u| ui.craft_card(u, b)).iter().any(|t| t == "Undo"));
        assert!(st::stacks().iter().any(|s| s.material == "Iron" && s.place == "MIC-L1" && s.amount == 0.4), "back where it was");
    }

    #[test]
    fn a_minimum_quality_is_kept() {
        // Deluge: 0.2 Iron and 0.1 Copper, both 800 or better
        let b = bp::by_id("69b3ab1d-034c-4432-b8fb-099f19a3680d").unwrap();
        let mut ui = BlueprintsUi::with(Default::default());
        ui.open_craft(&b.id);
        st::add(&[st::stack("Iron", 799, 1.0), st::stack("Iron", 800, 1.0), st::stack("Copper", 900, 1.0)]).unwrap();
        ui.craft_at = String::new();
        let screen = super::super::clicks::Screen::new();
        let held = |q| st::held(&st::stacks(), "Iron", q);
        // quality changes nothing here: the lowest that the slot takes; a pile that's too low can't be picked
        screen.click("799 · ", &mut |u| ui.craft_card(u, b));
        assert!(ui.picked.is_empty());
        screen.click("Subtract materials for 1 craft", &mut |u| ui.craft_card(u, b));
        assert_eq!((held(799), held(800)), (1.0, 0.8));
        // most recipes take anything
        assert!(cr::recipe("072e8086-c290-4c39-857c-19f657c30d4b").unwrap().slots.iter().all(|s| s.min == 0));
    }

    #[test]
    fn every_blueprint_can_be_crafted_and_an_attachment_shows_its_base_stats() {
        for b in bp::catalog() {
            assert!(cr::recipe(&b.id).is_some_and(|r| !r.slots.is_empty()), "{}", b.name);
        }
        let b = bp::catalog().iter().find(|b| b.item.eq_ignore_ascii_case("arma_barrel_comp_s1")).unwrap();
        let mut ui = BlueprintsUi::with(Default::default());
        ui.open_craft(&b.id);
        let screen = super::super::clicks::Screen::new();
        let seen = screen.read(&mut |u| ui.result_card(u, b));
        for t in ["Material quality doesn't change this item.", "BASE STATS", "Aim Recoil", "-30%"] {
            assert!(seen.iter().any(|x| x == t), "{t}: {seen:?}");
        }
    }

    #[test]
    fn it_starts_where_most_of_the_recipe_is_and_keeps_the_best_material() {
        let r = cr::recipe("69b3ab1d-034c-4432-b8fb-099f19a3680d").unwrap(); // 0.2 Iron, 0.1 Copper, 800+
        let at = |m: &str, q, v, p: &str| st::stack(m, q, v).at(p);
        let stacks = [at("Iron", 900, 1.0, "Lorville"), at("Copper", 700, 1.0, "Lorville"), at("Iron", 850, 1.0, "Orison"), at("Copper", 800, 1.0, "Orison"), at("Iron", 990, 9.0, "")];
        assert_eq!(best_place(r, &stacks, "Lorville"), "Orison");
        assert_eq!(best_place(r, &stacks[..2], ""), "Lorville");
        assert_eq!(best_place(r, &[stacks[0].clone(), stacks[2].clone()], "Lorville"), "Lorville", "as good: the last one used");
        assert_eq!(best_place(r, &[], "Lorville"), "");
        // the lowest that's enough, unless another is clicked
        st::add(&[at("Iron", 810, 0.1, "Craft test"), at("Iron", 850, 1.0, "Craft test"), at("Iron", 990, 1.0, "Craft test")]).unwrap();
        let mut ui = BlueprintsUi::with(Default::default());
        (ui.craft_at, ui.make) = ("Craft test".into(), 1);
        let iron = |ui: &BlueprintsUi| ui.from_storage(r).iter().find(|n| n.material == "Iron").unwrap().quality;
        assert_eq!(iron(&ui), 850);
        ui.make = 6;
        assert_eq!(iron(&ui), 850, "none is enough for six");
        let typed = ui.qualities.get("Iron").copied();
        ui.use_quality(r, "Iron", 990, None);
        assert_eq!((iron(&ui), ui.qualities.get("Iron").copied()), (990, typed), "the typed one is for items it matters to");
        st::take(&[at("Iron", 810, 0.1, "Craft test"), at("Iron", 850, 1.0, "Craft test"), at("Iron", 990, 1.0, "Craft test")]).unwrap();
    }

    #[test]
    fn from_can_craft_to_the_list_to_made_by_clicking() {
        // armour arms: 0.06 Ouratite and 0.02 Aslarite, which no other test keeps
        let b = bp::by_id("005d95db-96ca-45b7-9647-7e7537b8fac8").unwrap();
        let mut store = Store::default();
        store.owned.push(Owned { id: Some(b.id.clone()), name: b.name.clone(), date: String::new(), source: "added".into() });
        let mut ui = BlueprintsUi::with(Arc::new(Mutex::new(store)));
        ui.qualities = [("Ouratite".to_string(), 500), ("Aslarite".to_string(), 500)].into();
        let screen = super::super::clicks::Screen::new();
        let size = Vec2::new(980.0, 2300.0);
        let name = bp::shown_name(&b.name).to_string();
        macro_rules! page { () => { &mut |u: &mut Ui| ui.view(u, size, 8.0, &|| vec![("Aslarite".to_string(), 1.0)]) } }
        assert!(screen.read(page!()).iter().any(|t| t == "Can craft 0"));
        let at = |m: &str, q, v, p: &str| st::stack(m, q, v).at(p);
        st::add(&[at("Ouratite", 610, 0.13, "Plan A"), at("Aslarite", 700, 0.05, "Plan B")]).unwrap();
        // the one there's more to bring of doesn't matter: one trip either way
        screen.click("Can craft 1", page!());
        let seen = screen.read(page!());
        assert!(seen.iter().any(|t| t == "At Plan A, if you bring 0.02 SCU of Aslarite from Plan B"), "{seen:?}");
        st::relocate(&[at("Aslarite", 700, 0.05, "Plan B")], "Plan A").unwrap();
        assert!(screen.read(page!()).iter().any(|t| t == "Ready at Plan A"));
        // from any tab, it opens where the card says, with the quality that's there
        screen.click("Owned 1", page!());
        screen.click(&name, page!());
        ui.craft_at = "Plan B".into();
        screen.click("Craft it", page!());
        assert_eq!((ui.craft_at.as_str(), ui.qualities["Ouratite"], ui.qualities["Aslarite"]), ("Plan A", 610, 700));
        screen.click("Back", page!());
        // onto the list, three of them: Ouratite is short, and Wikelo's Aslarite comes after
        screen.click("Add to craft list", page!());
        screen.click("On craft list (1)", page!());
        screen.click("+", page!());
        screen.click("+", page!());
        let seen = screen.read(page!());
        for t in ["2 of 3 ready at Plan A. Short of Ouratite, Aslarite for the rest", "0.05 SCU short", "Needs 0.18 SCU · you have 0.13 SCU", "Needs 1.06 SCU · you have 0.05 SCU · 1 SCU is for Wikelo"] {
            assert!(seen.iter().any(|x| x == t), "{t}: {seen:?}");
        }
        screen.click("Count your Wikelo", page!());
        assert!(screen.read(page!()).iter().any(|t| t == "Needs 0.06 SCU · you have 0.05 SCU"));
        // two can be made: it opens on that, where they are, with a quality there's enough of
        screen.click("Craft it", page!());
        let seen = screen.read(page!());
        assert!(seen.iter().any(|t| t == "Subtract materials for 2 crafts"), "{seen:?}");
        screen.click("Subtract materials for 2 crafts", page!());
        let left = || (st::held(&st::stacks(), "Ouratite", 610) * 1000.0).round();
        assert_eq!(left(), 10.0);
        let seen = screen.read(page!());
        assert!(seen.iter().any(|t| t == "Took the materials for 2 crafts from storage at Plan A. 1 left on your craft list."), "{seen:?}");
        screen.click("Undo", page!());
        let seen = screen.read(page!());
        assert_eq!(left(), 130.0);
        assert!(seen.iter().any(|t| t == "On craft list (3)"), "{seen:?}");
        // back to the list, then a quality nothing there has
        screen.click("Back", page!());
        assert!(screen.read(page!()).iter().any(|t| t == "WHAT IT TAKES" || t == "What it takes"));
        ui.list.change(|l| l.items[0].quality = 800);
        let seen = screen.read(page!());
        assert!(seen.iter().any(|t| t == "Short of Ouratite, Aslarite") && seen.iter().any(|t| t == "0.13 SCU more is too low in quality"), "{seen:?}");
        screen.click("×", page!());
        assert!(ui.list.book.list.items.is_empty());
        st::take(&[at("Ouratite", 610, 0.13, "Plan A"), at("Aslarite", 700, 0.05, "Plan A")]).unwrap();
    }

    #[test]
    fn almost_there_by_clicking() {
        let id = "db3f4c97-8d40-4b36-b397-452dea1594fc"; // 0.39 Stileron and 20 Feynmaline, which no other test keeps
        let b = bp::by_id(id).unwrap();
        let mut store = Store::default();
        store.owned.push(Owned { id: Some(b.id.clone()), name: b.name.clone(), date: String::new(), source: "added".into() });
        let mut ui = BlueprintsUi::with(Arc::new(Mutex::new(store)));
        let screen = super::super::clicks::Screen::new();
        let size = Vec2::new(980.0, 2300.0);
        macro_rules! page { () => { &mut |u: &mut Ui| ui.view(u, size, 8.0, &Vec::new) } }
        let has = |seen: &[String], t: &str| assert!(seen.iter().any(|x| x == t), "{t}: {seen:?}");
        has(&screen.read(page!()), "Almost there 0");
        let feynmaline = [st::stack("Feynmaline", 640, 20.0).at("Plan C")];
        st::add(&feynmaline).unwrap();
        screen.click("Almost there 1", page!());
        let seen = screen.read(page!());
        has(&seen, "Stileron 1");
        has(&seen, "Needs 0.39 SCU of Stileron");
        // the chip shows where to get it; a blueprint picked says it too
        screen.click("Stileron 1", page!());
        let seen = screen.read(page!());
        has(&seen, "0.39 SCU of Stileron is enough for it.");
        has(&seen, "Stileron");
        screen.click(bp::shown_name(&b.name), page!());
        has(&screen.read(page!()), "Almost there. Needs 0.39 SCU of Stileron");
        // once there's enough it moves to Can craft
        let stileron = [st::stack("Stileron", 700, 0.39).at("Plan C")];
        st::add(&stileron).unwrap();
        let seen = screen.read(page!());
        has(&seen, "Almost there 0");
        has(&seen, "Can craft 1");
        st::take(&feynmaline).unwrap();
        st::take(&stileron).unwrap();
    }

    #[test]
    fn slots_of_one_material_are_added_together() {
        // Rampart: Riccite 0.42 and 0.68, and 58 Beradom, counted in pieces
        let mut ui = BlueprintsUi::with(Default::default());
        ui.qualities = [("Riccite".to_string(), 700), ("Beradom".to_string(), 640)].into();
        ui.make = 2;
        let need = ui.from_storage(cr::recipe("072e8086-c290-4c39-857c-19f657c30d4b").unwrap());
        assert_eq!(need.len(), 2);
        assert_eq!(need[1], st::stack("Beradom", 640, 116.0));
        assert_eq!((need[0].material.as_str(), need[0].quality), ("Riccite", 700));
        assert!((need[0].amount - 2.2).abs() < 1e-9);
    }
}
