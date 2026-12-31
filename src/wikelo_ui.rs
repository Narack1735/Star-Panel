//! The Wikelo page (top-bar pill): pick a trade from the menu, tick off what you have for it, and
//! see what's still to find for all of them. Tracked trades on the left, one table on the right.

use super::*;
use crate::storage as st;
use crate::wikelo::{self as wk, Book, Need, Trade};

const QUOTE: Color32 = Color32::from_rgb(0xde, 0xd0, 0xb4);
const QUOTE_BAR: Color32 = Color32::from_rgb(0xc8, 0xa0, 0x5a);

pub struct WikeloUi {
    pub open: bool,
    pictures: crate::pictures::Pictures,
    book: Book,
    picked: Option<u32>,          // None: all trades
    edit: Option<(String, String)>, // the item whose count is being typed
    note: Option<(String, Color32)>,
}

/// "Mirai Guardian" + "Wikelo War Special"; others keep their name, with the contract's title under it.
fn split(t: &Trade, name: &str) -> (String, String) {
    match name.find(" Wikelo ").filter(|_| t.group.starts_with("Ships")) {
        Some(i) => {
            let (a, b) = (&name[..i], &name[i + 1..]);
            // the number of a trade tracked twice stays with the first line
            match b.rsplit_once(" #") {
                Some((b, n)) => (format!("{a} #{n}"), b.into()),
                None => (a.into(), b.into()),
            }
        }
        None => (name.into(), t.title.clone()),
    }
}

fn amount(v: f64, scu: bool) -> String {
    if scu && v.fract() != 0.0 { format!("{}", (v * 100.0).round() / 100.0) } else { format!("{v:.0}") }
}

fn right(ui: &Ui, r: Rect, t: &str, f: FontId, c: Color32) {
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, t, f, c);
}

const ROW: f32 = 34.0;

/// What a name that's only a code stands for, and how to get it. The Onyx Facility's samples are
/// called RCMBNT-<catalyst>-<reagent> in game; "recombinant" is only in their descriptions.
fn explained(item: &str) -> Option<(&'static str, String)> {
    let (catalyst, reagent) = item.strip_prefix("RCMBNT-")?.split_once('-')?;
    Some(("recombinant sample", format!("{item}: a recombinant sample from the Onyx Facility. At its terminal pick catalyst CTLST-{catalyst} and reagent REAGENT-0{reagent}; it comes to the facility's freight elevator.")))
}

/// An item's name in its cell, with what a code stands for beside it; the whole text on hover.
fn item_name(ui: &Ui, r: Rect, item: &str, c: Color32) {
    let p = ui.painter().with_clip_rect(r);
    let name = p.text(r.left_center(), Align2::LEFT_CENTER, item, FontId::proportional(13.5), c);
    let known = explained(item);
    if let Some((what, _)) = &known {
        p.text(pos2(name.right() + 8.0, r.center().y), Align2::LEFT_CENTER, what, FontId::proportional(11.5), DIM);
    }
    ui.interact(r, ui.id().with(("item", item)), Sense::hover()).on_hover_text(known.map(|k| k.1).unwrap_or_else(|| item.to_string()));
}

impl WikeloUi {
    /// The recipe materials your tracked trades still need, for the craft list.
    pub fn wanted(&self) -> Vec<(String, f64)> {
        let made_of = |item: &str, scu: bool| st::materials().iter().any(|m| m.0 == item && m.1 != scu);
        self.book.lists.missing().into_iter().filter(|(item, _, _, scu)| made_of(item, *scu)).map(|(item, have, need, _)| (item, need - have)).collect()
    }

    pub fn load() -> Self {
        let mut s = WikeloUi { open: false, pictures: Default::default(), book: Book::open(), picked: None, edit: None, note: None };
        // SC_NETMON_VIEW=wikelo (with SC_NETMON_DEMO, which saves nothing): a few trades half done;
        // wikelo:all for the list of everything missing
        let view = std::env::var("SC_NETMON_VIEW").unwrap_or_default();
        if view.starts_with("wikelo") {
            s.open = true;
            if std::env::var_os("SC_NETMON_DEMO").is_some() {
                for (name, have) in [("Mirai Guardian Wikelo War Special", vec![8.0, 15.0, 4.0, 1.0]), ("RSI Ursa Medivac Wikelo Special", vec![4.0, 6.0]), ("Aopoa Nox Wikelo Special", vec![4.0]), ("Strata Heatwave set", vec![12.0]), ("Polaris Bit", vec![7.5])] {
                    if let Some(t) = wk::trades().iter().find(|t| t.name == name) {
                        if let Ok(k) = s.book.track(t) {
                            for (n, v) in t.needs.iter().zip(have) {
                                let _ = s.book.set(k, n, v);
                            }
                        }
                    }
                }
                let _ = st::add(&[st::stack("Saldynium (Ore)", 540, 9.0), st::stack("Carinite", 610, 34.0)]);
                s.picked = if view.ends_with("all") { None } else { view.split(':').nth(1).and_then(|n| n.parse().ok()).or(Some(1)) };
            }
        }
        s
    }

    fn say(&mut self, r: Result<(), String>) {
        self.note = r.err().map(|e| (e, BAD));
    }

    pub fn view(&mut self, ui: &mut Ui, full: Vec2) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
        let w = full.x.min(1000.0);
        column(ui, "wikelo", w, full.y, |ui| self.page(ui));
    }

    fn page(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            header(ui, "Wikelo", |ui| self.menu(ui));
            ui.separator();
            let w = ui.available_width();
            let left = (w * 0.32).clamp(210.0, 300.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                ui.allocate_ui_with_layout(Vec2::new(left, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    self.list(ui);
                });
                ui.allocate_ui_with_layout(Vec2::new(w - left - 18.0, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w - left - 18.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    match self.picked.filter(|k| self.book.lists.tracked.iter().any(|t| t.key == *k)) {
                        Some(k) => self.checklist(ui, k),
                        None => self.all(ui),
                    }
                    if let Some((t, c)) = &self.note {
                        ui.add_space(8.0);
                        ui.add(Label::new(RichText::new(t).size(12.5).color(*c)).wrap());
                    }
                });
            });
        });
    }

    /// Every trade, by group.
    fn menu(&mut self, ui: &mut Ui) {
        let mut add: Option<&Trade> = None;
        egui::ComboBox::from_id_salt("wikelo-menu").selected_text("Add a trade to track").width(330.0).height(460.0).show_ui(ui, |ui| {
            let mut group = "";
            for t in wk::trades() {
                if t.group != group {
                    group = &t.group;
                    ui.label(RichText::new(group.to_uppercase()).size(11.0).strong().color(DIM));
                }
                // the four ways to a favor differ only in their title
                let twins = wk::trades().iter().filter(|x| x.name == t.name).count() > 1;
                let text = if twins { format!("{} · {}", t.name, t.title) } else { t.name.clone() };
                if ui.selectable_label(false, text).on_hover_text(format!("In game: {}", t.title)).clicked() {
                    add = Some(t);
                }
            }
        });
        if let Some(t) = add {
            let r = self.book.track(t).map(|k| self.picked = Some(k));
            self.edit = None;
            self.say(r);
        }
    }

    /// All trades, then one row for each.
    fn list(&mut self, ui: &mut Ui) {
        let mut pick = None;
        let mut row = |ui: &mut Ui, key: Option<u32>, on: bool, name: &str, under: &str, count: &str, c: Color32| {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
            let p = ui.painter().with_clip_rect(r);
            let fill = if on { Color32::from_rgb(0x14, 0x26, 0x3a) } else if resp.hovered() { INSET } else { Color32::TRANSPARENT };
            p.rect_filled(r, 4.0, fill);
            if on {
                p.rect_filled(Rect::from_min_size(r.min, Vec2::new(3.0, r.height())), 0.0, BLUE_TXT);
            }
            let names = p.with_clip_rect(r.with_max_x(r.right() - 48.0));
            names.text(pos2(r.left() + 12.0, r.top() + 14.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), TEXT);
            names.text(pos2(r.left() + 12.0, r.top() + 30.0), Align2::LEFT_CENTER, under, FontId::proportional(11.5), DIM);
            p.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, count, FontId::monospace(12.5), c);
            if resp.on_hover_text(name).clicked() {
                pick = Some(key);
            }
        };
        let l = &self.book.lists;
        let here = self.picked.filter(|k| l.tracked.iter().any(|t| t.key == *k));
        row(ui, None, here.is_none(), "All trades", "Still to find", &l.tracked.len().to_string(), DIM);
        for t in &l.tracked {
            let name = l.name(t);
            let (a, b) = wk::trade(&t.trade).map(|d| split(d, &name)).unwrap_or((name.clone(), "Not in the game files any more".into()));
            let (done, all) = t.progress();
            row(ui, Some(t.key), here == Some(t.key), &a, &b, &format!("{done}/{all}"), if t.ready() { OK } else { DIM });
        }
        if let Some(k) = pick {
            self.picked = k;
            self.edit = None;
            self.note = None;
        }
    }

    /// One trade: item · Storage · have · need.
    fn checklist(&mut self, ui: &mut Ui, key: u32) {
        let Some(t) = self.book.lists.tracked.iter().find(|t| t.key == key).cloned() else { return };
        let name = self.book.lists.name(&t);
        let data = wk::trade(&t.trade);
        let (done, all) = t.progress();
        ui.horizontal(|ui| {
            ui.label(big(&name, 17.0, TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (text, c) = if t.ready() { ("Ready to turn in".to_string(), OK) } else { (format!("{done} of {all} complete"), DIM) };
                ui.label(RichText::new(text).size(12.5).color(c));
            });
        });
        let mut result = None;
        if let Some(d) = data {
            ui.add(Label::new(RichText::new(format!("In game: {}", d.title)).size(12.0).color(DIM)).wrap());
            self.reward(ui, d);
            if d.gives.len() > 1 {
                ui.add_space(6.0);
                let what: Vec<String> = d.gives.iter().map(|(n, c)| if *c > 1 { format!("{c} × {n}") } else { n.clone() }).collect();
                ui.add(Label::new(RichText::new(format!("You get: {}", what.join(", "))).size(12.0).color(DIM)).wrap());
            }
            ui.add_space(8.0);
            let w = ui.available_width();
            let cols = [24.0, w - 24.0 - 96.0 - 122.0 - 76.0, 96.0, 122.0, 76.0];
            let cell = |ui: &mut Ui, k: usize, h: f32| ui.allocate_exact_size(Vec2::new(cols[k], h), Sense::hover()).0;
            let small = || FontId::proportional(10.5);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                cell(ui, 0, 18.0);
                let r = cell(ui, 1, 18.0);
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "ITEM", small(), DIM);
                let r = cell(ui, 2, 18.0);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "STORAGE", small(), DIM);
                let r = cell(ui, 3, 18.0);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "HAVE", small(), DIM);
                let r = cell(ui, 4, 18.0);
                right(ui, r, "NEED", small(), DIM);
            });
            let stacks = st::stacks();
            for n in &d.needs {
                let full = t.complete(n);
                let have = t.have(&n.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // every cell first: a button moves where the next one would go
                    let cells = [0, 1, 2, 3, 4].map(|k| cell(ui, k, ROW));
                    let r = cells[0];
                    ui.painter().hline(r.left()..=r.left() + w, r.top(), Stroke::new(1.0_f32, LINE));
                    let b = Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), Vec2::splat(14.0));
                    ui.painter().rect_stroke(b, 2.0, Stroke::new(1.0_f32, if full { OK } else { LINE2 }), egui::StrokeKind::Inside);
                    if full {
                        ui.painter().line(vec![b.left_center() + Vec2::new(3.0, 0.5), b.center() + Vec2::new(-1.0, 3.5), b.right_top() + Vec2::new(-3.0, 4.0)], Stroke::new(1.8_f32, OK));
                    }
                    let r = cells[1];
                    item_name(ui, r, &n.0, if full { DIM } else { TEXT });
                    // what Storage could add
                    let r = cells[2];
                    let offer = t.from_storage(n, &stacks);
                    if !offer.is_empty() {
                        let v: f64 = offer.iter().map(|s| s.amount).sum();
                        let tip = format!("Move it from Storage to this trade: {}", offer.iter().map(|s| format!("{} of {}", st::amount_text(&s.material, s.amount), s.name())).collect::<Vec<_>>().join(", "));
                        let b = egui::Button::new(RichText::new(format!("Use {}", amount(v, n.scu()))).size(12.0).color(BLUE_TXT)).fill(INSET).stroke(Stroke::new(1.0_f32, BLUE_LINE));
                        if ui.put(Rect::from_center_size(r.center(), Vec2::new(72.0, 22.0)), b).on_hover_text(tip).clicked() {
                            result = Some(self.book.use_stored(key, n));
                            self.edit = None;
                        }
                    }
                    let r = cells[3];
                    if let Some(v) = self.counter(ui, r, n, have) {
                        result = Some(match v {
                            Ok(v) => self.book.set(key, n, v),
                            Err(e) => Err(e),
                        });
                    }
                    let r = cells[4];
                    right(ui, r, &format!("{}{}", amount(n.1, n.scu()), if n.scu() { " SCU" } else { "" }), FontId::monospace(13.0), if full { OK } else { TEXT });
                });
            }
        } else {
            ui.add(Label::new(RichText::new("This trade isn't in the game files any more. Stop tracking it to put back what came from Storage.").size(12.5).color(DIM)).wrap());
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = t.ready();
                if data.is_some() {
                    let b = egui::Button::new(RichText::new("Turned in").size(14.0).color(if ready { OK } else { DIM })).fill(if ready { Color32::from_rgb(0x10, 0x34, 0x28) } else { INSET }).min_size(Vec2::new(100.0, 28.0));
                    if ui.add(b).on_hover_text("You handed it in: its items are used up and it leaves the list").clicked() {
                        match self.book.turn_in(key) {
                            Ok(()) => {
                                self.picked = None;
                                self.note = Some((format!("{name} turned in."), OK));
                            }
                            Err(e) => result = Some(Err(e)),
                        }
                    }
                }
                if ui.add(egui::Button::new(RichText::new("Stop tracking").size(13.0)).min_size(Vec2::new(100.0, 28.0))).on_hover_text("Drops this checklist; what came from Storage goes back").clicked() {
                    match self.book.stop(key) {
                        Ok(()) => {
                            self.picked = None;
                            self.note = Some((format!("{name} is no longer tracked."), DIM));
                        }
                        Err(e) => result = Some(Err(e)),
                    }
                }
            });
        });
        if let Some(r) = result {
            self.say(r);
        }
    }

    /// What you get, as a picture, beside what Wikelo says about it. Either can be missing: the
    /// other then has the width.
    fn reward(&mut self, ui: &mut Ui, d: &Trade) {
        let pic = self.pictures.get(ui.ctx(), crate::pictures::WIKELO, &d.id);
        let says = d.says.trim();
        if pic.is_none() && says.is_empty() {
            return;
        }
        ui.add_space(10.0);
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            if let Some(t) = &pic {
                crate::pictures::show(ui, t, (w * 0.46).min(300.0), &d.name);
            }
            if !says.is_empty() {
                let qw = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(qw, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(qw);
                    let f = egui::Frame::new().inner_margin(Margin { left: 14, right: 0, top: 2, bottom: 4 }).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new("WIKELO SAYS").size(10.5).color(DIM));
                        ui.add(Label::new(RichText::new(says).size(13.0).color(QUOTE)).wrap());
                    });
                    let r = f.response.rect;
                    ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(3.0, r.height())), 0.0, QUOTE_BAR);
                });
            }
        });
    }

    /// − count +, or typed. The new count when it changed, or what's wrong with it.
    fn counter(&mut self, ui: &mut Ui, r: Rect, n: &Need, have: f64) -> Option<Result<f64, String>> {
        let mut out = None;
        let (h, y) = (24.0, r.center().y);
        let at = |x: f32, w: f32| Rect::from_min_size(pos2(r.center().x - 52.0 + x, y - h / 2.0), Vec2::new(w, h));
        let key = |t: &str| egui::Button::new(RichText::new(t).size(15.0)).corner_radius(CornerRadius::same(3));
        if ui.put(at(0.0, 24.0), key("−")).clicked() {
            out = Some(Ok((have - 1.0).max(0.0)));
        }
        if ui.put(at(80.0, 24.0), key("+")).clicked() {
            out = Some(Ok(have + 1.0));
        }
        if out.is_some() {
            self.edit = None;
        }
        let b = at(26.0, 52.0);
        ui.painter().rect(b, CornerRadius::same(3), Color32::from_rgb(0x08, 0x0c, 0x12), Stroke::new(1.0_f32, BLUE_TXT.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        let mut text = self.edit.as_ref().filter(|e| e.0 == n.0).map(|e| e.1.clone()).unwrap_or_else(|| amount(have, n.scu()));
        let edit = egui::TextEdit::singleline(&mut text).id_salt(("wikelo-have", &n.0)).frame(false).char_limit(6).margin(Margin::ZERO).horizontal_align(Align::Center).vertical_align(Align::Center).font(FontId::monospace(13.0));
        let resp = ui.put(b.shrink2(Vec2::new(4.0, 3.0)), edit).on_hover_text(if n.scu() { "How much you have for this trade, in SCU" } else { "How many you have for this trade" });
        if resp.changed() {
            self.edit = Some((n.0.clone(), text));
        }
        if resp.lost_focus() {
            if let Some((_, t)) = self.edit.take_if(|e| e.0 == n.0) {
                let v = t.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0 && (n.scu() || v.fract() == 0.0));
                out = Some(v.ok_or(if n.scu() { "Enter an amount in SCU.".into() } else { "Enter a whole number.".into() }));
            }
        }
        out
    }

    /// Everything missing, all trades together.
    fn all(&mut self, ui: &mut Ui) {
        ui.label(big("Still to find", 17.0, TEXT));
        let rows = self.book.lists.missing();
        if rows.is_empty() {
            ui.add_space(6.0);
            let t = if self.book.lists.tracked.is_empty() { "Pick a trade from the menu above to start its checklist." } else { "Nothing: every tracked trade is ready to turn in." };
            ui.add(Label::new(RichText::new(t).size(13.0).color(DIM)).wrap());
            return;
        }
        ui.label(RichText::new("All tracked trades together").size(12.0).color(DIM));
        ui.add_space(8.0);
        let w = ui.available_width();
        let cols = [w - 4.0 * 84.0, 84.0, 84.0, 84.0, 84.0];
        let cell = |ui: &mut Ui, k: usize, h: f32| ui.allocate_exact_size(Vec2::new(cols[k], h), Sense::hover()).0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let r = cell(ui, 0, 18.0);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "ITEM", FontId::proportional(10.5), DIM);
            for (k, t) in [(1, "STORAGE"), (2, "HAVE"), (3, "NEED"), (4, "MISSING")] {
                let r = cell(ui, k, 18.0);
                right(ui, r, t, FontId::proportional(10.5), DIM);
            }
        });
        let stacks = st::stacks();
        for (item, have, need, scu) in rows {
            let held: f64 = stacks.iter().filter(|s| s.material == item && st::counted(&item) != scu).map(|s| s.amount).sum();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let r = cell(ui, 0, 28.0);
                ui.painter().hline(r.left()..=r.left() + w, r.top(), Stroke::new(1.0_f32, LINE));
                item_name(ui, r, &item, TEXT);
                let unit = if scu { " SCU" } else { "" };
                for (k, t, c) in [
                    (1, if held > 0.0 { amount(held, scu) } else { "–".into() }, if held > 0.0 { BLUE_TXT } else { FAINT }),
                    (2, amount(have, scu), DIM),
                    (3, amount(need, scu), DIM),
                    (4, format!("{}{unit}", amount(need - have, scu)), TEXT),
                ] {
                    let r = cell(ui, k, 28.0);
                    right(ui, r, &t, FontId::monospace(13.0), c);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_split_for_the_list() {
        let t = wk::tests::named("Mirai Guardian Wikelo War Special");
        assert_eq!(split(t, &t.name), ("Mirai Guardian".into(), "Wikelo War Special".into()));
        assert_eq!(split(t, &format!("{} #2", t.name)), ("Mirai Guardian #2".into(), "Wikelo War Special".into()));
        let b = wk::tests::named("Polaris Bit");
        assert_eq!(split(b, &b.name).1, b.title);
        assert_eq!([amount(7.5, true), amount(24.0, true), amount(3.0, false)], ["7.5", "24", "3"]);
    }

    #[test]
    fn every_picture_is_a_trade_and_decodes() {
        assert!(crate::pictures::WIKELO.len() >= 70, "{}", crate::pictures::WIKELO.len());
        for (id, bytes) in crate::pictures::WIKELO {
            assert!(wk::trade(id).is_some(), "a picture for no trade: {id}");
            let img = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!((img.width(), img.height()), (768, 432), "{id}");
        }
        // every trade that gives something has Wikelo's words, and they're plain text
        for t in wk::trades() {
            assert!(!t.says.trim().is_empty(), "{}", t.name);
            assert!(!t.says.contains("<EM") && !t.says.contains("~mission") && !t.says.contains("\\n"), "{}: {}", t.name, t.says);
        }
    }

    #[test]
    fn the_card_shows_what_wikelo_says() {
        let t = wk::tests::named("Mirai Guardian Wikelo War Special");
        let mut w = WikeloUi { open: true, pictures: Default::default(), book: Book::open(), picked: None, edit: None, note: None };
        w.picked = Some(w.book.track(t).unwrap());
        let seen = super::super::clicks::Screen::new().read(&mut |u| w.page(u));
        assert!(seen.iter().any(|s| s == "WIKELO SAYS") && seen.iter().any(|s| s.starts_with("This ship look like insect")), "{seen:?}");
        assert!(w.pictures.shown(&t.id), "the Guardian's picture");
    }

    #[test]
    fn a_picture_opens_full_size_and_closes() {
        let screen = super::super::clicks::Screen::new();
        let mut pics = crate::pictures::Pictures::default();
        let t = wk::tests::named("Mirai Guardian Wikelo War Special");
        let mut draw = |ui: &mut Ui| {
            if let Some(tex) = pics.get(ui.ctx(), crate::pictures::WIKELO, &t.id) {
                crate::pictures::show(ui, &tex, 200.0, "The Guardian, full size");
            }
        };
        assert!(!screen.read(&mut draw).iter().any(|s| s == "The Guardian, full size"));
        screen.click_at(pos2(60.0, 40.0), &mut draw); // on the card's picture
        assert!(screen.read(&mut draw).iter().any(|s| s == "The Guardian, full size"), "opened");
        screen.click_at(pos2(500.0, 1200.0), &mut draw); // on the big one, in the screen's middle
        assert!(!screen.read(&mut draw).iter().any(|s| s == "The Guardian, full size"), "closed");
    }

    #[test]
    fn sample_codes_are_explained() {
        let tip = explained("RCMBNT-PWL-1").unwrap().1;
        assert!(tip.contains("CTLST-PWL") && tip.contains("REAGENT-01"), "{tip}");
        assert!(explained("Wikelo Favor").is_none());
        // all nine, and nothing else, in the trades
        let codes: std::collections::BTreeSet<&str> = wk::trades().iter().flat_map(|t| &t.needs).map(|n| n.0.as_str()).filter(|n| explained(n).is_some()).collect();
        assert_eq!(codes.len(), 9, "{codes:?}");
    }

    #[test]
    fn counting_and_turning_in_by_clicking() {
        let t = wk::tests::named("Aopoa Nox Wikelo Special");
        let mut w = WikeloUi { open: true, pictures: Default::default(), book: Book::open(), picked: None, edit: None, note: None };
        let key = w.book.track(t).unwrap();
        let other = w.book.track(t).unwrap();
        w.picked = Some(key);
        let screen = super::super::clicks::Screen::new();
        for _ in 0..3 {
            screen.click("+", &mut |u| w.page(u));
        }
        screen.click("Turned in", &mut |u| w.page(u));
        assert_eq!(w.note.as_ref().unwrap().0, "Some items are still missing.");
        screen.click("+", &mut |u| w.page(u));
        screen.click("+", &mut |u| w.page(u)); // one too many
        assert_eq!(w.book.lists.tracked.iter().map(|t| t.have("Wikelo Favor")).collect::<Vec<_>>(), [4.0, 0.0]);
        screen.click("Turned in", &mut |u| w.page(u));
        assert_eq!(w.book.lists.tracked.iter().map(|t| t.key).collect::<Vec<_>>(), [other]);
        // back on All trades, with the other's favors still to find
        let seen = screen.read(&mut |u| w.page(u));
        assert!(seen.iter().any(|t| t == "MISSING") && seen.iter().any(|t| t == "Aopoa Nox Wikelo Special #1 turned in."), "{seen:?}");
    }
}
