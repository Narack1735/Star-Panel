//! The Storage card: every material you hold, with its quality. It's in the Refinery view (all of
//! it) and beside a recipe in the craft view (that recipe's materials). Amounts can be corrected,
//! lines removed, and what you already had added by hand: refined materials, gems counted in
//! pieces, and the few that are found or bought.

use super::*;
use crate::storage as st;

#[derive(Default)]
pub struct StorageUi {
    pub open: bool, // the Storage page (the top bar's Storage pill); the cards elsewhere don't use it
    pictures: crate::pictures::Pictures,
    search: String,
    material: String,
    amount: String,
    quality: String,
    note: Option<(String, Color32)>,
    edit: Option<(st::Stack, String)>, // the line being corrected, as typed
    removed: Option<st::Stack>,        // the line just removed, for Undo
}

fn num(s: &str) -> Option<f64> {
    s.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && (0.0..=99_999.0).contains(v))
}

/// SCU with two decimals, up to four where a craft left them; pieces whole.
fn plain(material: &str, v: f64) -> String {
    if st::counted(material) {
        return format!("{v:.0}");
    }
    let s = format!("{v:.4}");
    let cut = s.trim_end_matches('0');
    let keep = s.len() - 2;
    s[..cut.len().max(keep)].to_string()
}

/// The form as a storage line, or what's wrong with it.
fn entered(material: &str, amount: &str, quality: &str) -> Result<st::Stack, String> {
    let n = num(amount).filter(|v| *v > 0.0);
    let n = if st::counted(material) {
        n.filter(|v| v.fract() == 0.0).ok_or(format!("Enter how many pieces of {material} you have."))?
    } else {
        n.ok_or(format!("Enter how much {material} you have, in SCU."))?
    };
    Ok(st::stack(material, st::quality_of(material, quality)?, n))
}

impl StorageUi {
    /// For the Storage page. SC_NETMON_VIEW=storage opens it (pictures of the window).
    pub fn page_ui() -> Self {
        StorageUi { open: std::env::var("SC_NETMON_VIEW").is_ok_and(|v| v == "storage"), ..Default::default() }
    }

    /// The Storage page: a card for each material you hold (its box, what the game says it is, and
    /// what you have of it at each quality), and the form to add more on the right.
    pub fn page(&mut self, ui: &mut Ui, full: Vec2) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
        // the whole width, so the search box and the side card sit on the window's right edge
        let w = full.x;
        column(ui, "storage-page", w, full.y, |ui| {
            let stacks = st::stacks();
            let mut by: std::collections::BTreeMap<String, Vec<st::Stack>> = std::collections::BTreeMap::new();
            for s in &stacks {
                by.entry(s.material.clone()).or_default().push(s.clone());
            }
            let scu: f64 = stacks.iter().filter(|s| !st::counted(&s.material)).map(|s| s.amount).sum();
            let pieces: f64 = stacks.iter().filter(|s| st::counted(&s.material)).map(|s| s.amount).sum();
            ui.horizontal(|ui| {
                ui.label(big("Storage", 19.0, TEXT));
                let n = by.len();
                ui.label(RichText::new(format!("{n} material{} · {} SCU · {:.0} pieces", if n == 1 { "" } else { "s" }, (scu * 100.0).round() / 100.0, pieces)).size(12.5).color(DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search").desired_width(240.0));
                });
            });
            ui.add_space(8.0);
            let side = 350.0;
            let gap = 14.0;
            let grid_w = (ui.available_width() - side - gap).max(320.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(Vec2::new(grid_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(grid_w);
                    let q = self.search.trim().to_lowercase();
                    let shown: Vec<(&String, &Vec<st::Stack>)> = by.iter().filter(|(m, _)| q.is_empty() || m.to_lowercase().contains(&q) || st::material_info(m).is_some_and(|i| i.kind.to_lowercase().contains(&q))).collect();
                    if shown.is_empty() {
                        let t = if by.is_empty() { "Nothing in storage yet. Add what you have on the right; a refinery job's yield can be saved here too." } else { "Nothing in storage matches." };
                        ui.add(Label::new(RichText::new(t).size(13.0).color(DIM)).wrap());
                    }
                    // a grid: as many columns as fit, cards in rows
                    let cols = ((grid_w + gap) / (300.0 + gap)).floor().max(1.0) as usize;
                    let card_w = (grid_w - gap * (cols as f32 - 1.0)) / cols as f32;
                    for row in shown.chunks(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (m, held) in row {
                                ui.allocate_ui_with_layout(Vec2::new(card_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_width(card_w);
                                    self.material_card(ui, m, held);
                                });
                            }
                        });
                        ui.add_space(gap);
                    }
                });
                ui.allocate_ui_with_layout(Vec2::new(side, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(side);
                    let all: Vec<String> = st::materials().iter().map(|m| m.0.clone()).collect();
                    if !all.contains(&self.material) {
                        self.material = all.first().cloned().unwrap_or_default();
                    }
                    card(ui, |ui| {
                        self.form(ui, &all, false);
                        if let Some((t, c)) = &self.note {
                            ui.add(Label::new(RichText::new(t).size(12.0).color(*c)).wrap());
                        }
                        if let Some(s) = self.removed.clone() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("Removed {}.", s.name())).size(12.0).color(DIM));
                                if ui.small_button("Undo").clicked() {
                                    match st::add(&[s]) {
                                        Ok(()) => self.removed = None,
                                        Err(e) => self.note = Some((e, BAD)),
                                    }
                                }
                            });
                        }
                        ui.add_space(4.0);
                        ui.add(Label::new(RichText::new("A refinery job's yield can be saved here, and the craft view takes off what a craft uses.").size(11.5).color(FAINT)).wrap());
                    });
                });
            });
        });
    }

    /// One material's card: its box, name, kind and how it's gathered, the total, the game's
    /// description, then a line for each quality you hold (the amount can be corrected; × removes it).
    fn material_card(&mut self, ui: &mut Ui, material: &str, held: &[st::Stack]) {
        let info = st::material_info(material);
        let total: f64 = held.iter().map(|s| s.amount).sum();
        card(ui, |ui| {
            let pic = info.and_then(|i| self.pictures.get(ui.ctx(), crate::pictures::STORAGE, &i.picture));
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if let Some(t) = &pic {
                    crate::pictures::show(ui, t, 120.0, material);
                }
                ui.vertical(|ui| {
                    ui.add(Label::new(big(material, 16.0, TEXT)).wrap());
                    let kind = info.map(|i| i.kind.clone()).unwrap_or_default();
                    let how = crate::crafting::method(material);
                    let sub = [kind.as_str(), how].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                    ui.add(Label::new(RichText::new(sub).size(11.5).color(DIM)).wrap());
                    ui.label(RichText::new(st::amount_text(material, total)).size(14.0).monospace().color(OK));
                });
            });
            if let Some(t) = info.and_then(|i| i.text.as_deref()) {
                ui.add_space(2.0);
                ui.add(Label::new(RichText::new(t).size(12.0).color(DIM)).wrap());
            }
            ui.add_space(4.0);
            for s in held {
                self.held_line(ui, s);
            }
        });
    }

    /// Quality · amount (click to correct) · ×.
    fn held_line(&mut self, ui: &mut Ui, s: &st::Stack) {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, _) = ui.allocate_exact_size(Vec2::new(w - 110.0, 24.0), Sense::hover());
            ui.painter().hline(r.left()..=r.left() + w, r.top(), Stroke::new(1.0_f32, LINE));
            let q = if s.quality == st::NO_QUALITY { "no quality".to_string() } else { format!("Quality {}", s.quality) };
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, q, FontId::proportional(12.5), TEXT);
            let (r, _) = ui.allocate_exact_size(Vec2::new(86.0, 24.0), Sense::hover());
            let mine = |e: &&(st::Stack, String)| e.0.material == s.material && e.0.quality == s.quality;
            let mut v = self.edit.as_ref().filter(mine).map(|e| e.1.clone()).unwrap_or_else(|| plain(&s.material, s.amount));
            let edit = egui::TextEdit::singleline(&mut v).id_salt(("stored-page", &s.material, s.quality)).frame(false).char_limit(9).margin(Margin::ZERO).horizontal_align(Align::Max).font(FontId::monospace(12.5));
            let resp = ui.put(r.shrink2(Vec2::new(0.0, 4.0)), edit).on_hover_text(if st::counted(&s.material) { "Pieces: click to correct" } else { "SCU: click to correct" });
            if resp.changed() {
                self.edit = Some((s.clone(), v));
            }
            if resp.lost_focus() {
                if let Some(n) = self.edit.take().and_then(|e| num(&e.1)).filter(|n| !st::counted(&s.material) || n.fract() == 0.0) {
                    if let Err(e) = st::set(&s.material, s.quality, n) {
                        self.note = Some((e, BAD));
                    }
                }
            }
            let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::hover());
            if ui.put(r, egui::Button::new(RichText::new("×").size(15.0).color(DIM)).frame(false)).on_hover_text("Remove from storage").clicked() {
                match st::set(&s.material, s.quality, 0.0) {
                    Ok(()) => self.removed = Some(s.clone()),
                    Err(e) => self.note = Some((e, BAD)),
                }
            }
        });
    }

    /// `only`: the recipe's materials (craft view); None for everything.
    pub fn card(&mut self, ui: &mut Ui, only: Option<&[String]>) {
        let all: Vec<String>;
        let names: &[String] = match only {
            Some(o) => o,
            None => {
                all = st::materials().iter().map(|m| m.0.clone()).collect();
                &all
            }
        };
        if names.is_empty() {
            return;
        }
        if !names.contains(&self.material) {
            self.material = names[0].clone();
            self.quality.clear();
        }
        card(ui, |ui| {
            header(ui, "Storage", |_| {});
            self.form(ui, names, only.is_some());
            if let Some((t, c)) = &self.note {
                ui.add(Label::new(RichText::new(t).size(12.0).color(*c)).wrap());
            }
            let stacks: Vec<st::Stack> = st::stacks().into_iter().filter(|s| only.is_none_or(|o| o.contains(&s.material))).collect();
            if stacks.is_empty() && self.removed.is_none() {
                ui.add(Label::new(RichText::new(if only.is_some() { "None of this item's materials are in storage yet." } else { "Nothing in storage yet." }).size(12.0).color(DIM)).wrap());
                return;
            }
            let (gems, refined): (Vec<&st::Stack>, Vec<&st::Stack>) = stacks.iter().partition(|s| st::counted(&s.material));
            self.lines(ui, "SCU", &refined);
            self.lines(ui, "PIECES", &gems);
            if let Some(s) = self.removed.clone() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Removed {}.", s.name())).size(12.0).color(DIM));
                    if ui.small_button("Undo").clicked() {
                        match st::add(&[s]) {
                            Ok(()) => self.removed = None,
                            Err(e) => self.note = Some((e, BAD)),
                        }
                    }
                });
            }
        });
    }

    /// Material · amount · quality · Add.
    fn form(&mut self, ui: &mut Ui, names: &[String], recipe: bool) {
        ui.label(label("Add what you have"));
        let w = ui.available_width();
        let before = self.material.clone();
        egui::ComboBox::from_id_salt(("storage-material", recipe)).selected_text(&self.material).width(w - 8.0).height(420.0).show_ui(ui, |ui| {
            for (title, counted) in [("Measured in SCU", false), ("Counted in pieces", true)] {
                let mut part = names.iter().filter(|n| st::counted(n) == counted).peekable();
                if part.peek().is_some() {
                    ui.label(RichText::new(title.to_uppercase()).size(11.0).strong().color(DIM));
                }
                for n in part {
                    ui.selectable_value(&mut self.material, n.clone(), n);
                }
            }
        });
        if self.material != before {
            self.amount.clear();
            self.quality.clear();
            self.note = None;
        }
        let counted = st::counted(&self.material);
        let mut go = false;
        ui.horizontal(|ui| {
            let mut field = |ui: &mut Ui, text: &mut String, chars: usize, wide: f32, tip: String| {
                let r = Frame::new()
                    .fill(Color32::from_rgb(0x08, 0x0c, 0x12))
                    .stroke(Stroke::new(1.0_f32, BLUE_TXT.gamma_multiply(0.7)))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(4, 1))
                    .show(ui, |ui| ui.add(egui::TextEdit::singleline(text).frame(false).char_limit(chars).desired_width(wide).horizontal_align(Align::Max).font(egui::TextStyle::Monospace)))
                    .inner
                    .on_hover_text(tip);
                go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            };
            field(ui, &mut self.amount, 8, 54.0, if counted { "How many pieces".into() } else { "How much, in SCU".into() });
            ui.label(RichText::new(if counted { "pieces" } else { "SCU" }).size(12.0).color(DIM));
            ui.add_space(4.0);
            match st::qualities(&self.material) {
                Some(q) => {
                    ui.label(RichText::new("Quality").size(12.0).color(DIM));
                    field(ui, &mut self.quality, 4, 34.0, format!("{} to {}", q.start(), q.end()));
                }
                None => {
                    ui.label(RichText::new("has no quality").size(12.0).color(FAINT));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| go |= ui.button("+ Add").clicked());
        });
        if go {
            self.note = Some(match entered(&self.material, &self.amount, &self.quality).and_then(|s| st::add(std::slice::from_ref(&s)).map(|()| s)) {
                Ok(s) => {
                    // ready for the next pile of the same material
                    self.amount.clear();
                    self.quality.clear();
                    (format!("Added {} of {}.", st::amount_text(&s.material, s.amount), s.name()), OK)
                }
                Err(e) => (e, BAD),
            });
        }
    }

    /// Stored lines: material · amount · quality · ×.
    fn lines(&mut self, ui: &mut Ui, unit: &str, stacks: &[&st::Stack]) {
        if stacks.is_empty() {
            return;
        }
        ui.add_space(4.0);
        let w = ui.available_width();
        let (wa, wq, wx) = (70.0, 48.0, 34.0);
        let cols = [w - wa - wq - wx, wa, wq, wx];
        let mono = || FontId::monospace(12.5);
        let cell = |ui: &mut Ui, k: usize, h: f32| ui.allocate_exact_size(Vec2::new(cols[k], h), Sense::hover()).0;
        let right = |ui: &Ui, r: Rect, t: &str, f: FontId, c: Color32| {
            ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, t, f, c);
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let r = cell(ui, 0, 16.0);
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "MATERIAL", FontId::proportional(10.0), DIM);
            for (k, t) in [(1, unit), (2, "QUALITY")] {
                let r = cell(ui, k, 16.0);
                right(ui, r, t, FontId::proportional(10.0), DIM);
            }
        })
        .response
        .on_hover_text(format!("Kept in {}", st::file().display()));
        for s in stacks {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let r = cell(ui, 0, 22.0);
                let long = s.material.len() > 18; // "Recycled Material Composite" also uses the start of the next column
                ui.painter().with_clip_rect(r.with_max_x(r.right() + if long { 20.0 } else { 0.0 })).text(r.left_center(), Align2::LEFT_CENTER, &s.material, FontId::proportional(if long { 11.0 } else { 13.0 }), TEXT);
                let r = cell(ui, 1, 22.0);
                let mine = |e: &&(st::Stack, String)| e.0.material == s.material && e.0.quality == s.quality;
                let mut v = self.edit.as_ref().filter(mine).map(|e| e.1.clone()).unwrap_or_else(|| plain(&s.material, s.amount));
                let r = r.with_min_x(r.left() + if long { 20.0 } else { 0.0 });
                let edit = egui::TextEdit::singleline(&mut v).id_salt(("stored", &s.material, s.quality)).frame(false).char_limit(9).margin(Margin::ZERO).horizontal_align(Align::Max).font(mono());
                let resp = ui.put(r.shrink2(Vec2::new(0.0, 3.0)), edit).on_hover_text("Click to correct the amount");
                if resp.changed() {
                    self.edit = Some(((*s).clone(), v));
                }
                if resp.lost_focus() {
                    // not a number (or part of a gem): back to what it was
                    if let Some(n) = self.edit.take().and_then(|e| num(&e.1)).filter(|n| !st::counted(&s.material) || n.fract() == 0.0) {
                        if let Err(e) = st::set(&s.material, s.quality, n) {
                            self.note = Some((e, BAD));
                        }
                    }
                }
                let r = cell(ui, 2, 22.0);
                if s.quality == st::NO_QUALITY {
                    right(ui, r, "–", mono(), FAINT);
                } else {
                    right(ui, r, &s.quality.to_string(), mono(), TEXT);
                }
                let r = cell(ui, 3, 22.0);
                let x = r.with_min_x(r.right() - 18.0);
                if ui.put(x, egui::Button::new(RichText::new("×").size(15.0).color(DIM)).frame(false)).on_hover_text("Remove from storage").clicked() {
                    match st::set(&s.material, s.quality, 0.0) {
                        Ok(()) => self.removed = Some((*s).clone()),
                        Err(e) => self.note = Some((e, BAD)),
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_show_two_to_four_decimals_and_pieces_whole() {
        assert_eq!([999.99, 4.0, 0.3, 1.878, 0.0078].map(|v| plain("Iron", v)), ["999.99", "4.00", "0.30", "1.878", "0.0078"]);
        assert_eq!(plain("Hadanite", 12.0), "12");
    }

    #[test]
    fn what_can_be_entered() {
        assert_eq!(entered("Iron", "1,94", "758"), Ok(st::stack("Iron", 758, 1.94)));
        assert_eq!(entered("Hadanite", "58", "1000"), Ok(st::stack("Hadanite", 1000, 58.0)));
        assert!(entered("Hadanite", "5.5", "700").is_err()); // half a gem
        assert!(entered("Iron", "0", "700").is_err() && entered("Iron", "", "700").is_err() && entered("Iron", "-1", "700").is_err());
        assert_eq!(entered("Iron", "1", "199").unwrap_err(), "Enter a quality from 200 to 1000 for Iron.");
        assert!(entered("Iron", "1", "1001").is_err() && entered("Iron", "1", "").is_err());
        // animal parts go down to 1; some materials have no quality, whatever was typed
        assert!(entered("Yormandi Eye", "1", "1").is_ok());
        assert_eq!(entered("Recycled Material Composite", "0.5", ""), Ok(st::stack("Recycled Material Composite", st::NO_QUALITY, 0.5)));
    }

    #[test]
    fn the_page_has_a_card_for_each_material_with_what_the_game_says() {
        let screen = super::super::clicks::Screen::new();
        let mut s = StorageUi { open: true, ..Default::default() };
        // (the tests' storage holds Iron at 521, as the demo's does)
        let seen = screen.read(&mut |u| s.page(u, Vec2::new(1300.0, 2000.0)));
        assert!(seen.iter().any(|t| t == "Iron") && seen.iter().any(|t| t.starts_with("Element Fe")), "{seen:?}");
        assert!(seen.iter().any(|t| t == "Quality 521"), "{seen:?}");
        // every material recipes use has what it is, and a box picture
        for (m, _) in st::materials() {
            let i = st::material_info(m).unwrap_or_else(|| panic!("no details for {m}"));
            assert!(crate::pictures::STORAGE.iter().any(|(k, _)| *k == i.picture), "{m}: no picture {}", i.picture);
        }
    }

    #[test]
    fn add_remove_and_undo_by_clicking() {
        let screen = super::super::clicks::Screen::new();
        let held = || st::held(&st::stacks(), "Dolivine", 640);
        let mut s = StorageUi { material: "Dolivine".into(), amount: "58".into(), quality: "640".into(), ..Default::default() };
        screen.click("+ Add", &mut |u| s.card(u, None));
        assert_eq!(held(), 58.0);
        assert_eq!(s.note.as_ref().unwrap().0, "Added 58 pieces of Dolivine at quality 640.");
        // the form is empty again: a second click adds nothing
        screen.click("+ Add", &mut |u| s.card(u, None));
        assert_eq!(held(), 58.0);
        // in the craft view only the recipe's materials are listed
        let only = ["Dolivine".to_string()];
        let seen = screen.read(&mut |u| s.card(u, Some(&only)));
        assert!(seen.iter().any(|t| t == "58") && !seen.iter().any(|t| t == "Iron"), "{seen:?}");
        screen.click("×", &mut |u| s.card(u, Some(&only)));
        assert_eq!(held(), 0.0);
        screen.click("Undo", &mut |u| s.card(u, Some(&only)));
        assert_eq!(held(), 58.0);
    }
}
