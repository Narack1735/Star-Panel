//! The craft list, in the Blueprints view: the blueprints you want and how many · what they take
//! together and what's short · where to get that. The counting is in craft_plan.rs.

use super::*;
use crate::blueprints::{self as bp, Bp};
use crate::craft_plan::{self as cp, Book, List, Plan};
use crate::storage as st;

pub struct CraftListUi {
    pub open: bool,
    pub book: Book,
    /// count what's still missing for the Wikelo trades you track too
    wikelo: bool,
    note: Option<String>,
    /// the plan, and what it was made from
    made: Option<(List, Vec<(String, f64)>, Vec<st::Stack>, Plan)>,
}

/// What a row asks for.
enum Ask {
    Count(usize, u32),
    Quality(usize, u32),
    First(usize),
    Remove(usize),
    Craft(usize),
}

/// A small number field on dark.
fn field(ui: &mut Ui, id: impl std::hash::Hash, t: &mut String, hint: &str, w: f32) -> egui::Response {
    Frame::new()
        .fill(Color32::from_rgb(0x08, 0x0c, 0x12))
        .stroke(Stroke::new(1.0_f32, LINE2))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| ui.add(egui::TextEdit::singleline(t).id_salt(id).hint_text(hint).frame(false).desired_width(w).horizontal_align(Align::Center)))
        .inner
}

/// The richest places for a material and the refineries that give the most of it.
pub fn sources(ui: &mut Ui, mat: &str) {
    let places = crate::crafting::places(mat, 3);
    if !places.is_empty() {
        ui.label(label("Richest places"));
        for (p, v) in &places {
            // (the share first, so a long name is cut short of it)
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(v).size(12.0).monospace().color(OK));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(p).size(12.0).color(TEXT)).truncate());
                    });
                });
            });
        }
    }
    let refs = crate::crafting::refineries(mat, 2);
    if !refs.is_empty() {
        ui.label(label("Refine at (yield bonus)"));
        ui.label(RichText::new(refs.iter().map(|(n, b)| format!("{n} +{b} %")).collect::<Vec<_>>().join("  ·  ")).size(12.0).color(BLUE_TXT));
    }
}

fn status(r: &cp::Row, count: u32) -> (String, Color32) {
    let can = r.can.as_ref().map(|c| c.text());
    let short = if r.short.is_empty() { String::new() } else { format!("Short of {}", r.short.join(", ")) };
    match (r.ready, can) {
        (n, Some(t)) if n >= count => (t, OK),
        // "2 of 3 ready at Lorville"
        (n, Some(t)) if n > 0 => {
            let first = format!("{n} of {count} {}", t.replacen("Ready", "ready", 1));
            (if short.is_empty() { format!("{first}. The rest is in other places or qualities") } else { format!("{first}. {short} for the rest") }, WARN)
        }
        (_, Some(t)) if short.is_empty() => (t, WARN),
        (_, Some(t)) => (format!("{short}. {t}, you can make one"), WARN),
        (_, None) if short.is_empty() => ("Not in the game data any more".into(), FAINT),
        (_, None) => (short, BAD),
    }
}

impl CraftListUi {
    pub fn new() -> Self {
        CraftListUi { open: false, book: Book::open(), wikelo: true, note: None, made: None }
    }

    pub fn change<R>(&mut self, f: impl FnOnce(&mut List) -> R) -> Option<R> {
        match self.book.change(f) {
            Ok(r) => {
                self.note = None;
                Some(r)
            }
            Err(e) => {
                self.note = Some(e);
                None
            }
        }
    }

    /// "Add to craft list", or how many are on it: then a click opens the list (true).
    pub fn add_button(&mut self, ui: &mut Ui, b: &Bp, n: u32) -> bool {
        let on = self.book.list.count(&b.id);
        let text = if on > 0 { format!("On craft list ({on})") } else { "Add to craft list".into() };
        if ui.button(text).on_hover_text(if on > 0 { "Open the craft list" } else { "The craft list adds up what everything on it takes, and shows what you're short of" }).clicked() {
            if on > 0 {
                self.open = true;
                return true;
            } else {
                self.change(|l| l.add(&b.id, bp::shown_name(&b.name), n));
            }
        }
        if let Some(e) = &self.note {
            ui.label(RichText::new(e).size(12.0).color(BAD));
        }
        false
    }

    fn plan(&mut self, wanted: &[(String, f64)]) -> Plan {
        let stacks = st::stacks();
        let wanted = if self.wikelo { wanted } else { &[] };
        if let Some((l, w, s, p)) = &self.made {
            if *l == self.book.list && w == wanted && *s == stacks {
                return p.clone();
            }
        }
        let p = cp::plan(&self.book.list, wanted, &stacks);
        self.made = Some((self.book.list.clone(), wanted.to_vec(), stacks, p.clone()));
        p
    }

    /// The three columns. Gives back the blueprint to craft: id, how many, where, lowest quality.
    pub fn view(&mut self, ui: &mut Ui, full: Vec2, gap: f32, wanted: &[(String, f64)], owns: &dyn Fn(&str) -> bool) -> Option<(String, u32, Option<String>, u32)> {
        let plan = self.plan(wanted);
        let room = full.x - 2.0 * gap;
        let (w1, w2) = ((room * 0.40).max(360.0), (room * 0.30).max(280.0));
        let w3 = (room - w1 - w2).max(280.0);
        let mut ask = None;
        column(ui, "cl-list", w1, full.y, |ui| ask = self.list_card(ui, &plan, owns));
        column(ui, "cl-need", w2, full.y, |ui| self.need_card(ui, &plan, !wanted.is_empty()));
        column(ui, "cl-get", w3, full.y, |ui| get_card(ui, &plan));
        match ask? {
            Ask::Count(i, n) => _ = self.change(|l| if let Some(e) = l.items.get_mut(i) { e.count = n }),
            Ask::Quality(i, q) => _ = self.change(|l| if let Some(e) = l.items.get_mut(i) { e.quality = q }),
            Ask::First(i) => _ = self.change(|l| if i < l.items.len() { let e = l.items.remove(i); l.items.insert(0, e) }),
            Ask::Remove(i) => _ = self.change(|l| if i < l.items.len() { l.items.remove(i); }),
            Ask::Craft(i) => {
                let (e, r) = (self.book.list.items.get(i)?, plan.rows.get(i)?);
                let n = if r.ready > 0 { r.ready } else if r.short.is_empty() { e.count } else { 1 };
                return Some((e.id.clone(), n, r.can.as_ref().map(|c| c.place.clone()), e.quality));
            }
        }
        None
    }

    fn list_card(&mut self, ui: &mut Ui, plan: &Plan, owns: &dyn Fn(&str) -> bool) -> Option<Ask> {
        let mut ask = None;
        card(ui, |ui| {
            header(ui, "Craft list", |ui| {
                if ui.button("Back").on_hover_text("Back to the blueprints (Esc)").clicked() {
                    self.open = false;
                }
            });
            if let Some(e) = &self.note {
                ui.add(Label::new(RichText::new(e).size(12.0).color(BAD)).wrap());
            }
            let items = &self.book.list.items;
            if items.is_empty() {
                ui.add(Label::new(RichText::new("Nothing here yet. Pick a blueprint and press Add to craft list: this page then adds up the materials and shows what you still have to get.").size(13.0).color(DIM)).wrap());
                return;
            }
            let n: u32 = items.iter().map(|e| e.count).sum();
            let time: u32 = items.iter().filter_map(|e| bp::by_id(&e.id).map(|b| b.seconds.saturating_mul(e.count))).fold(0, u32::saturating_add);
            ui.label(RichText::new(format!("{n} to make · {} of crafting", blueprints_ui::craft_time(time))).size(12.0).color(DIM));
            if items.len() > 1 {
                ui.label(RichText::new("The top of the list gets its materials first.").size(12.0).color(DIM));
            }
            let w = ui.available_width();
            for (i, (e, row)) in items.iter().zip(&plan.rows).enumerate() {
                let b = bp::by_id(&e.id);
                Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                    ui.set_width(w - 22.0);
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("×").size(16.0).color(DIM)).frame(false)).on_hover_text("Take it off the list").clicked() {
                                ask = Some(Ask::Remove(i));
                            }
                            if !owns(&e.id) {
                                ui.label(RichText::new("not owned yet").size(11.5).color(WARN));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(Label::new(RichText::new(b.map_or(e.name.as_str(), |b| bp::shown_name(&b.name))).size(15.0).color(TEXT)).truncate());
                            });
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(label("Make"));
                        if ui.small_button("−").clicked() && e.count > 1 {
                            ask = Some(Ask::Count(i, e.count - 1));
                        }
                        let mut t = e.count.to_string();
                        if field(ui, ("cl-n", &e.id), &mut t, "", 28.0).changed() {
                            ask = Some(Ask::Count(i, t.trim().parse().unwrap_or(1).clamp(1, cp::MOST)));
                        }
                        if ui.small_button("+").clicked() && e.count < cp::MOST {
                            ask = Some(Ask::Count(i, e.count + 1));
                        }
                        // only where quality changes the item
                        if crate::crafting::recipe(&e.id).is_some_and(|r| r.slots.iter().any(|s| !s.mods.is_empty())) {
                            ui.add_space(6.0);
                            ui.label(label("Quality from"));
                            let mut t = if e.quality == 0 { String::new() } else { e.quality.to_string() };
                            if field(ui, ("cl-q", &e.id), &mut t, "any", 32.0).on_hover_text("Only count materials of this quality or better, where quality changes the item. Empty: any.").changed() {
                                ask = Some(Ask::Quality(i, t.trim().parse().unwrap_or(0).min(1000)));
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if b.is_some() && ui.button("Craft it").on_hover_text("Open it where the materials are, and subtract them when it's made").clicked() {
                                ask = Some(Ask::Craft(i));
                            }
                            if i > 0 && ui.button("To top").on_hover_text("Give this one its materials first").clicked() {
                                ask = Some(Ask::First(i));
                            }
                        });
                    });
                    let (t, c) = status(row, e.count);
                    ui.add(Label::new(RichText::new(t).size(12.5).color(c)).wrap());
                });
            }
        });
        ask
    }

    fn need_card(&mut self, ui: &mut Ui, plan: &Plan, trades: bool) {
        card(ui, |ui| {
            header(ui, "What it takes", |_| {});
            if trades {
                ui.checkbox(&mut self.wikelo, "Count your Wikelo trades too").on_hover_text("Adds the materials your tracked Wikelo trades still need, after the crafts have theirs");
            }
            if plan.totals.is_empty() {
                ui.label(RichText::new("No materials yet.").size(12.5).color(DIM));
                return;
            }
            let short = plan.totals.iter().filter(|t| t.short > 0.0).count();
            let (t, c) = if short == 0 { ("You have it all".to_string(), OK) } else { (format!("Short of {short} of {}", plan.totals.len()), WARN) };
            ui.label(big(t, 18.0, c));
            ui.spacing_mut().item_spacing.y = 4.0;
            for t in &plan.totals {
                let amount = |v: f64| st::amount_text(&t.material, v);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&t.material).size(14.0).color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (s, c) = if t.short > 0.0 { (format!("{} short", amount(t.short)), BAD) } else { ("enough".into(), OK) };
                        ui.label(RichText::new(s).size(13.0).strong().color(c));
                    });
                });
                let part = if t.need > 0.0 { ((t.need - t.short) / t.need).clamp(0.0, 1.0) as f32 } else { 1.0 };
                if part > 0.0 {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(2), LINE2);
                    ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(r.width() * part, 4.0)), CornerRadius::same(2), if t.short > 0.0 { WARN } else { OK });
                }
                let mut line = format!("Needs {} · you have {}", amount(t.need), if t.held > 0.0 { amount(t.held) } else { "none".into() });
                if t.wikelo > 0.0 {
                    line += &format!(" · {} is for Wikelo", amount(t.wikelo));
                }
                ui.add(Label::new(RichText::new(line).size(12.0).color(DIM)).wrap());
                if t.short > 0.0 && t.low > 0.0 {
                    ui.add(Label::new(RichText::new(format!("{} more is too low in quality", amount(t.low))).size(12.0).color(DIM)).wrap());
                }
                if t.short > 0.0 && !t.top_up.is_empty() {
                    let q: Vec<String> = t.top_up.iter().map(|q| q.to_string()).collect();
                    ui.add(Label::new(RichText::new(format!("What you have left only helps if you match its quality, {}. If you can't, get {}.", q.join(" and "), amount(t.fresh))).size(12.0).color(DIM)).wrap())
                        .on_hover_text("One craft takes a material at one quality, so what's left of yours only helps if the rest matches it");
                }
            }
        });
    }
}

fn get_card(ui: &mut Ui, plan: &Plan) {
    card(ui, |ui| {
        header(ui, "Where to get what's short", |_| {});
        let short: Vec<&cp::Total> = plan.totals.iter().filter(|t| t.short > 0.0).collect();
        if short.is_empty() {
            ui.label(RichText::new(if plan.totals.is_empty() { "Nothing to get yet." } else { "Nothing: you have every material on the list." }).size(12.5).color(DIM));
            return;
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        for (i, t) in short.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(&t.material).size(15.0).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(crate::crafting::method(&t.material)).size(11.0).color(DIM));
                });
            });
            sources(ui, &t.material);
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Share = how much of the rocks there are this material, as the harvestable map shows it.").size(10.5).color(FAINT));
        if ui.button("Open the map").clicked() {
            crate::resources::open_map(None);
        }
    });
}
