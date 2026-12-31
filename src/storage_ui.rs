//! The Storage card: every material you hold, with its quality. It's in the Refinery view (all of
//! it) and beside a recipe in the craft view (that recipe's materials). Amounts can be corrected,
//! lines removed, and what you already had added by hand: refined materials, gems counted in
//! pieces, and the few that are found or bought.

use super::*;
use crate::blueprints::Use;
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
    chosen: Option<String>,            // the material whose blueprints are shown
    window: Option<String>,            // the material whose picture was clicked: its own window
    place: String,                     // where what you add by hand is
    find: String,                      // the search in the list of places
    mv: Option<Move>,                  // the Move window
    moved: Option<(Vec<st::Stack>, String)>, // what was last moved (as it was) and where to, for Undo
}

/// The Move window: lines of one place, and where they are now. With no `from` it says where things
/// without a location are ("Where are these?").
#[derive(Default)]
struct Move {
    from: String,
    to: String,
    /// the lines there: ticked, and how much of it, as typed
    lines: Vec<(st::Stack, bool, String)>,
    wrong: Option<String>,
    said: bool, // some were just set from this window: say so in it
}

impl Move {
    /// What's at a place, with one line ticked (or none).
    fn from(place: &str, line: Option<&st::Stack>) -> Move {
        let lines = st::stacks().into_iter().filter(|s| s.place == place).map(|s| (s.clone(), line.is_some_and(|l| l.same(&s)), plain(&s.material, s.amount))).collect();
        Move { from: place.into(), lines, ..Default::default() }
    }

    /// The ticked lines with the amounts to move, or what's wrong.
    fn what(&self) -> Result<Vec<st::Stack>, String> {
        let setting = self.from.is_empty();
        let mut out = Vec::new();
        for (s, _, amount) in self.lines.iter().filter(|l| l.1) {
            let n = part(s, amount).ok_or(format!("Enter how much {} {}.", s.name(), if setting { "is there" } else { "you moved" }))?;
            if !st::enough(s.amount, n) {
                return Err(format!("There's only {} of {}.", st::amount_text(&s.material, s.amount), s.name()));
            }
            out.push(st::Stack { amount: n.min(s.amount), ..s.clone() });
        }
        if out.is_empty() {
            return Err(if setting { "Tick what's kept there." } else { "Tick what you moved." }.into());
        }
        if self.to.trim().is_empty() {
            return Err(if setting { "Choose where they are." } else { "Choose where it is now." }.into());
        }
        if self.to == self.from {
            return Err(format!("It's already at {}.", self.to));
        }
        Ok(out)
    }
}

/// How much of a line, as typed: more than nothing, and whole pieces.
fn part(s: &st::Stack, typed: &str) -> Option<f64> {
    num(typed).filter(|v| *v > 0.0 && (!st::counted(&s.material) || v.fract() == 0.0))
}

/// "42.95 SCU + 6 pieces": the load of the ticked lines, to hold against a ship's cargo space.
fn load_text(lines: &[(st::Stack, bool, String)]) -> String {
    let (mut scu, mut pieces) = (0.0, 0.0);
    for (s, _, amount) in lines.iter().filter(|l| l.1) {
        *(if st::counted(&s.material) { &mut pieces } else { &mut scu }) += part(s, amount).unwrap_or(0.0);
    }
    let pieces_text = format!("{pieces:.0} {}", if pieces == 1.0 { "piece" } else { "pieces" });
    match (scu > 0.0, pieces > 0.0) {
        (true, true) => format!("{} SCU + {pieces_text}", plain("", scu)),
        (false, true) => pieces_text,
        _ => format!("{} SCU", plain("", scu)),
    }
}

/// The box around an amount or a quality that can be typed in.
fn entry_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_rgb(0x08, 0x0c, 0x12))
        .stroke(Stroke::new(1.0_f32, BLUE_TXT.gamma_multiply(0.7)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(4, 1))
}

/// The places you keep something in, by name.
pub fn used_places() -> Vec<String> {
    let all: std::collections::BTreeSet<String> = st::stacks().into_iter().map(|s| s.place).filter(|p| !p.is_empty()).collect();
    all.into_iter().collect()
}

/// A list of places with a search: yours first, then each system's cities and stations. Anything else
/// can be typed: a ship, a friend's hangar. `not`: a place to leave out (where it was).
fn place_menu(ui: &mut Ui, id: impl std::hash::Hash, place: &mut String, find: &mut String, none: &str, not: &str, w: f32) {
    let shown = if place.is_empty() { RichText::new(none).color(DIM) } else { RichText::new(place.as_str()).color(TEXT) };
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(w).height(380.0).truncate().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        let field = ui.add(egui::TextEdit::singleline(find).hint_text("Search, or type your own").char_limit(40).desired_width(w - 24.0));
        field.request_focus();
        let q = find.trim().to_lowercase();
        let mut pick = None;
        let yours = used_places();
        let mine: Vec<&String> = yours.iter().filter(|p| *p != not && p.to_lowercase().contains(&q)).collect();
        let known = |p: &str| yours.iter().chain(st::places().iter().flat_map(|s| &s.1)).any(|x| x.eq_ignore_ascii_case(p));
        if !q.is_empty() && !known(find.trim()) && ui.selectable_label(false, format!("Use \"{}\"", find.trim())).clicked() {
            pick = Some(find.trim().to_string());
        }
        let title = |ui: &mut Ui, t: &str| ui.label(RichText::new(t.to_uppercase()).size(11.0).strong().color(DIM));
        if !mine.is_empty() {
            title(ui, "Where you have things");
            for p in &mine {
                if ui.selectable_label(place == *p, p.as_str()).clicked() {
                    pick = Some(p.to_string());
                }
            }
        }
        for (system, all) in st::places() {
            let mut part = all.iter().filter(|p| *p != not && !yours.contains(p) && p.to_lowercase().contains(&q)).peekable();
            if part.peek().is_some() {
                title(ui, system);
            }
            for p in part {
                if ui.selectable_label(place == p, p).clicked() {
                    pick = Some(p.clone());
                }
            }
        }
        if let Some(p) = pick {
            *place = p;
            find.clear();
            ui.memory_mut(|m| m.close_popup()); // (close_menu does nothing in a combo box)
        }
    });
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

/// The line that opens a card's blueprints: "Blueprints" and an arrow.
fn uses_line(ui: &mut Ui, open: bool) -> Rect {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter();
    p.hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
    p.text(r.left_center(), Align2::LEFT_CENTER, "Blueprints", FontId::proportional(12.5), BLUE_TXT);
    let c = pos2(r.right() - 11.0, r.center().y);
    let k = if open { -2.5 } else { 2.5 }; // up when open, else down
    p.line(vec![c + Vec2::new(-5.0, -k), c + Vec2::new(0.0, k), c + Vec2::new(5.0, -k)], Stroke::new(1.5_f32, BLUE_TXT));
    r
}

/// "Used in 73 blueprints" and "You own 14 blueprints that use it".
fn uses_head(ui: &mut Ui, uses: &[Use]) {
    let n: usize = uses.iter().map(|u| u.used).sum();
    let own: usize = uses.iter().map(|u| u.owned).sum();
    let s = |n: usize| if n == 1 { "" } else { "s" };
    if n == 0 {
        ui.label(RichText::new("No blueprint you can get uses it").size(13.0).strong().color(TEXT));
        return;
    }
    ui.label(RichText::new(format!("Used in {n} blueprint{}", s(n))).size(13.0).strong().color(TEXT));
    ui.label(RichText::new(format!("You own {own} blueprint{} that use{} it", s(own), if own == 1 { "s" } else { "" })).size(12.5).color(if own > 0 { OK } else { DIM }));
}

/// How many blueprints use a material and how many of them you own, in all and by type.
fn uses_table(ui: &mut Ui, uses: &[Use]) {
    uses_head(ui, uses);
    if uses.iter().all(|u| u.used == 0) {
        return;
    }
    let w = ui.available_width();
    let row = |ui: &mut Ui, h: f32, line: bool, cells: [(&str, FontId, Color32); 3]| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
        let p = ui.painter();
        if line {
            p.hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
        }
        for ((t, f, c), (x, a)) in cells.into_iter().zip([(r.left(), Align2::LEFT_CENTER), (r.right() - 58.0, Align2::RIGHT_CENTER), (r.right(), Align2::RIGHT_CENTER)]) {
            p.text(pos2(x, r.center().y), a, t, f, c);
        }
    };
    let small = || FontId::proportional(10.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        row(ui, 18.0, false, [("TYPE", small(), DIM), ("USED IN", small(), DIM), ("YOU OWN", small(), DIM)]);
        for u in uses.iter().filter(|u| u.used > 0) {
            row(ui, 21.0, true, [(u.group, FontId::proportional(12.5), TEXT), (&u.used.to_string(), FontId::monospace(12.5), TEXT), (&u.owned.to_string(), FontId::monospace(12.5), if u.owned > 0 { OK } else { FAINT })]);
        }
    });
}

/// A bar for each type, used or not: how many of all its blueprints use the material. A full bar = every
/// one of them.
fn uses_bars(ui: &mut Ui, uses: &[Use]) {
    let w = ui.available_width();
    for u in uses {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, BAR_ROW), Sense::hover());
        let p = ui.painter();
        let y = r.top() + 9.0;
        let share = u.used as f32 / u.of.max(1) as f32;
        let none = u.used == 0;
        let pct = if !none && share < 0.01 { "<1%".to_string() } else { format!("{:.0}%", share * 100.0) };
        p.text(pos2(r.left(), y), Align2::LEFT_CENTER, u.group, FontId::proportional(13.0), if none { DIM } else { TEXT });
        p.text(pos2(r.right(), y), Align2::RIGHT_CENTER, pct, FontId::monospace(12.5), if none { FAINT } else { DIM });
        p.text(pos2(r.right() - 70.0, y), Align2::RIGHT_CENTER, format!("{} of {}", u.used, u.of), FontId::monospace(12.5), if none { FAINT } else { TEXT });
        let bar = Rect::from_min_size(pos2(r.left(), r.top() + 20.0), Vec2::new(w, 10.0));
        p.rect_filled(bar, CornerRadius::same(3), LINE);
        if !none {
            p.rect_filled(bar.with_max_x(bar.left() + (w * share).max(3.0)), CornerRadius::same(3), BLUE_TXT);
        }
        resp.on_hover_text(format!("{}: {} of {} blueprints use it. You own {} of those.", u.group, u.used, u.of, u.owned));
    }
}
const BAR_ROW: f32 = 38.0;

impl StorageUi {
    /// For the Storage page. SC_NETMON_VIEW=storage opens it, storage:Iron with that card open,
    /// storage:window:Iron with its window (pictures of the window).
    pub fn page_ui() -> Self {
        let view = std::env::var("SC_NETMON_VIEW").unwrap_or_default();
        let window = view.strip_prefix("storage:window:").map(String::from);
        let chosen = view.strip_prefix("storage:").filter(|_| window.is_none()).map(String::from);
        // storage:move:MIC-L1: the Move window, all of it ticked
        let mv = view.strip_prefix("storage:move:").map(|p| {
            let mut m = Move::from(p, None);
            m.lines.iter_mut().for_each(|l| l.1 = true);
            m
        });
        StorageUi { open: view == "storage" || view.starts_with("storage:"), chosen, window, mv, ..Default::default() }
    }

    /// The Storage page: a card for each material you hold (its box, what the game says it is, and
    /// what you have of it at each quality), and the form to add more on the right. `owned` = the ids of
    /// the blueprints you own.
    pub fn page(&mut self, ui: &mut Ui, full: Vec2, owned: &dyn Fn() -> std::collections::BTreeSet<String>) {
        if self.mv.is_some() {
            self.move_window(ui.ctx());
        } else if self.window.is_some() {
            self.material_window(ui.ctx(), owned); // (Escape closes it, not the page)
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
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
            let scu: f64 = stacks.iter().filter(|s| !st::counted(&s.material)).map(|s| s.amount).sum::<f64>() + 0.0; // (nothing adds up to -0)
            let pieces: f64 = stacks.iter().filter(|s| st::counted(&s.material)).map(|s| s.amount).sum::<f64>() + 0.0;
            ui.horizontal(|ui| {
                ui.label(big("Storage", 19.0, TEXT));
                let n = by.len();
                ui.label(RichText::new(format!("{n} material{} · {} SCU · {:.0} pieces", if n == 1 { "" } else { "s" }, (scu * 100.0).round() / 100.0, pieces)).size(12.5).color(DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search materials and places").desired_width(240.0));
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
                    let shown: Vec<(&String, &Vec<st::Stack>)> = by.iter().filter(|(m, held)| q.is_empty() || m.to_lowercase().contains(&q) || held.iter().any(|s| s.place.to_lowercase().contains(&q)) || st::material_info(m).is_some_and(|i| i.kind.to_lowercase().contains(&q))).collect();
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
                                    self.material_card(ui, m, held, owned);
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
                    if !stacks.is_empty() {
                        card(ui, |ui| self.move_card(ui));
                        ui.add_space(gap);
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
    /// A click on it (not its amounts) shows how many blueprints use it, by type; one on its picture
    /// opens its window.
    fn material_card(&mut self, ui: &mut Ui, material: &str, held: &[st::Stack], owned: &dyn Fn() -> std::collections::BTreeSet<String>) {
        let info = st::material_info(material);
        let total: f64 = held.iter().map(|s| s.amount).sum();
        card(ui, |ui| {
            let mut heads: Vec<Rect> = Vec::new(); // what a click opens it by
            let right = ui.max_rect().right();
            let pic = info.and_then(|i| self.pictures.get(ui.ctx(), crate::pictures::STORAGE, &i.picture));
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if let Some(t) = &pic {
                    let tip = format!("{material}\nClick to see how much of each blueprint type uses it");
                    if crate::pictures::framed(ui, t, 120.0).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.window = Some(material.to_string());
                    }
                }
                let r = ui.vertical(|ui| {
                    ui.add(Label::new(big(material, 16.0, TEXT)).wrap());
                    let kind = info.map(|i| i.kind.clone()).unwrap_or_default();
                    let how = crate::crafting::method(material);
                    let sub = [kind.as_str(), how].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                    ui.add(Label::new(RichText::new(sub).size(11.5).color(DIM)).wrap());
                    ui.label(RichText::new(st::amount_text(material, total)).size(14.0).monospace().color(OK));
                });
                heads.push(r.response.rect.with_max_x(right));
            });
            if let Some(t) = info.and_then(|i| i.text.as_deref()) {
                ui.add_space(2.0);
                heads.push(ui.add(Label::new(RichText::new(t).size(12.0).color(DIM)).wrap()).rect.with_max_x(right));
            }
            ui.add_space(4.0);
            for s in held {
                self.held_line(ui, s);
            }
            let open = self.chosen.as_deref() == Some(material);
            heads.push(uses_line(ui, open));
            let mut clicked = false;
            for (k, r) in heads.into_iter().enumerate() {
                let tip = if open { "Click to close" } else { "Click to see which types of blueprint use it" };
                clicked |= ui.interact(r, ui.id().with(("uses", material, k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked();
            }
            if clicked {
                self.chosen = (!open).then(|| material.to_string());
            }
            if open {
                uses_table(ui, &crate::blueprints::uses(material, &owned()));
            }
        });
    }

    /// Beside the materials: record a move, say where things without a location are, undo the last one.
    fn move_card(&mut self, ui: &mut Ui) {
        ui.label(label("Where things are"));
        let stacks = st::stacks();
        let button = |ui: &mut Ui, t: String| ui.add(egui::Button::new(RichText::new(t).size(13.0).color(BLUE_TXT)).min_size(Vec2::new(ui.available_width(), 28.0))).clicked();
        // from where the most lines are
        let n = |p: &str| stacks.iter().filter(|s| s.place == p).count();
        let from = stacks.iter().map(|s| s.place.as_str()).filter(|p| !p.is_empty()).max_by_key(|p| n(p));
        if let Some(from) = from {
            if button(ui, "I moved something…".into()) {
                self.mv = Some(Move::from(from, None));
            }
            ui.add(Label::new(RichText::new("Hauled it in the game? Record it here, or click its location on a card.").size(11.5).color(FAINT)).wrap());
        }
        let missing = n("");
        if missing > 0 && button(ui, format!("Set missing locations ({missing})…")) {
            self.mv = Some(Move::from("", None));
        }
        self.moved_line(ui);
    }

    /// What was last recorded, with Undo; true when that was clicked and it's back.
    fn moved_line(&mut self, ui: &mut Ui) -> bool {
        let Some((what, to)) = self.moved.clone() else { return false };
        let mut undone = false;
        ui.horizontal_wrapped(|ui| {
            let n = what.len();
            let t = if n == 1 { format!("{} is", what[0].name()) } else { format!("{n} materials are") };
            ui.label(RichText::new(format!("Recorded: {t} now at {to}.")).size(12.0).color(OK));
            let from = &what[0].place;
            let tip = if from.is_empty() { "Back to no location".to_string() } else { format!("Back to {from}") };
            if ui.small_button("Undo").on_hover_text(tip).clicked() {
                let back: Vec<st::Stack> = what.iter().map(|s| s.clone().at(&to)).collect();
                match st::relocate(&back, from) {
                    Ok(()) => {
                        (self.moved, self.note) = (None, None);
                        undone = true;
                    }
                    Err(e) => self.note = Some((format!("Can't undo, some of it has been used or moved. {e}"), BAD)),
                }
            }
        });
        undone
    }

    /// After a haul: where from, where it is now, and what, all of a line or part of it. For things
    /// without a location: what's kept in one place, and where; it stays open for the next group.
    fn move_window(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.mv.take() else { return };
        let setting = m.from.is_empty();
        let screen = ctx.screen_rect().size();
        let w = (screen.x - 80.0).min(500.0);
        let (mut close, mut go, mut undone) = (false, false, false);
        let modal = egui::Modal::new(egui::Id::new("storage-move"))
            .frame(Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE2)).corner_radius(8).inner_margin(Margin::symmetric(20, 16)))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.label(big(if setting { "Where are these?" } else { "Record a move" }, 19.0, TEXT));
                let how = if setting { "Tick everything kept in one place, then choose the place." } else { "Do this after you unload, so your list matches what you've done in the game." };
                ui.add(Label::new(RichText::new(how).size(12.5).color(DIM)).wrap());
                ui.add_space(6.0);
                let mut from = m.from.clone();
                egui::Grid::new("move-places").num_columns(2).spacing(Vec2::new(12.0, 8.0)).show(ui, |ui| {
                    if !setting {
                        ui.label(RichText::new("Moved from").size(13.0).color(DIM));
                        egui::ComboBox::from_id_salt("move-from").selected_text(&from).width(w - 100.0).height(380.0).truncate().show_ui(ui, |ui| {
                            for p in used_places() {
                                ui.selectable_value(&mut from, p.clone(), p);
                            }
                        });
                        ui.end_row();
                    }
                    let (name, none) = if setting { ("They are at", "Choose the place") } else { ("Moved to", "Choose where it is now") };
                    ui.label(RichText::new(name).size(13.0).color(DIM));
                    place_menu(ui, "move-to", &mut m.to, &mut self.find, none, &m.from, w - 100.0);
                    ui.end_row();
                });
                if from != m.from {
                    m = Move { to: std::mem::take(&mut m.to), ..Move::from(&from, None) };
                }
                ui.add_space(6.0);
                let mut all = m.lines.iter().all(|l| l.1);
                if ui.checkbox(&mut all, RichText::new("Select all").size(12.5).color(DIM)).changed() {
                    m.lines.iter_mut().for_each(|l| l.1 = all);
                }
                let tall = (screen.y - 400.0).max(120.0); // (all of it at once: else the window grows a bit each frame)
                egui::ScrollArea::vertical().max_height(tall).min_scrolled_height(tall).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (s, on, amount) in &mut m.lines {
                        let counted = st::counted(&s.material);
                        let unit = if counted { "" } else { " SCU" };
                        ui.horizontal(|ui| {
                            ui.set_min_height(32.0);
                            let r = ui.max_rect();
                            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, LINE));
                            ui.checkbox(on, RichText::new(&s.material).size(13.0).color(if *on { TEXT } else { DIM }));
                            if s.quality != st::NO_QUALITY {
                                ui.label(RichText::new(format!("Quality {}", s.quality)).size(12.0).color(DIM));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(10.0); // (the scroll bar)
                                ui.allocate_ui_with_layout(Vec2::new(90.0, 16.0), Layout::right_to_left(Align::Center), |ui| {
                                    ui.set_min_width(90.0);
                                    ui.add(Label::new(RichText::new(format!("of {}{unit}", plain(&s.material, s.amount))).size(11.5).color(DIM)).truncate());
                                });
                                let edit = egui::TextEdit::singleline(amount).id_salt(("move", &s.material, s.quality)).frame(false).char_limit(9).margin(Margin::ZERO).horizontal_align(Align::Max).font(FontId::monospace(12.5));
                                let tip = match (setting, counted) {
                                    (true, true) => "How many pieces are there",
                                    (true, false) => "How much is there, in SCU",
                                    (false, true) => "How many pieces you moved",
                                    (false, false) => "How much you moved, in SCU",
                                };
                                // (a box of its own size: a frame would fill the row)
                                let (b, _) = ui.allocate_exact_size(Vec2::new(76.0, 24.0), Sense::hover());
                                ui.painter().add(entry_frame().paint(b));
                                if ui.put(b.shrink2(Vec2::new(6.0, 4.0)), edit).on_hover_text(tip).changed() {
                                    *on = true;
                                }
                            });
                        });
                        // part of it: what's left behind
                        let left = part(s, amount).map_or(0.0, |n| s.amount - n);
                        if *on && left > 0.000_05 {
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                ui.add_space(10.0);
                                let end = if setting { "still without a location".to_string() } else { format!("stays at {}", s.place) };
                                ui.label(RichText::new(format!("{}{} {end}", plain(&s.material, left), if counted { " pieces" } else { unit })).size(11.5).color(DIM));
                            });
                            ui.add_space(6.0);
                        }
                    }
                });
                ui.add_space(8.0);
                if m.lines.iter().any(|l| l.1) {
                    ui.label(RichText::new(format!("Selected: {}", load_text(&m.lines))).size(13.0).strong().color(TEXT));
                } else {
                    ui.label(RichText::new("Nothing selected").size(13.0).color(DIM));
                }
                if let Some(e) = &m.wrong {
                    ui.add(Label::new(RichText::new(e).size(12.0).color(BAD)).wrap());
                }
                if m.said {
                    undone = self.moved_line(ui);
                    if let Some((e, c)) = &self.note {
                        ui.add(Label::new(RichText::new(e).size(12.0).color(*c)).wrap());
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let t = if setting { "Set location" } else { "Record move" };
                    go = ui.add(egui::Button::new(RichText::new(t).size(13.0).color(OK)).fill(Color32::from_rgb(0x10, 0x34, 0x28)).min_size(Vec2::new(100.0, 26.0))).clicked();
                    close = ui.add(egui::Button::new(RichText::new(if m.said { "Done" } else { "Cancel" }).size(13.0).color(DIM)).frame(false)).clicked();
                });
            });
        if go {
            match m.what().and_then(|what| st::relocate(&what, &m.to).map(|()| what)) {
                Ok(what) => {
                    self.moved = Some((what, m.to));
                    self.note = None;
                    let next = Move { said: true, ..Move::from("", None) };
                    self.mv = (setting && !next.lines.is_empty()).then_some(next);
                    return;
                }
                Err(e) => m.wrong = Some(e),
            }
        }
        if undone {
            m = Move::from("", None); // (they're in the list again)
        }
        if !(close || modal.should_close()) {
            self.mv = Some(m);
        }
    }

    /// A material's own window: its picture, and a bar for each blueprint type that uses it. Closed by ×,
    /// Escape or a click outside.
    fn material_window(&mut self, ctx: &egui::Context, owned: &dyn Fn() -> std::collections::BTreeSet<String>) {
        let Some(material) = self.window.clone() else { return };
        let uses = crate::blueprints::uses(&material, &owned());
        let info = st::material_info(&material);
        let pic = info.and_then(|i| self.pictures.get(ctx, crate::pictures::STORAGE, &i.picture));
        let screen = ctx.screen_rect().size();
        let w = (screen.x - 80.0).min(600.0);
        // the bars come first: the picture gets the height that's left
        let left = screen.y * 0.94 - 175.0 - uses.len() as f32 * (BAR_ROW + 4.0);
        let pic_w = (left * 16.0 / 9.0).clamp(160.0, w);
        let modal = egui::Modal::new(egui::Id::new("storage-material"))
            .frame(Frame::new().fill(INSET).stroke(Stroke::new(1.0_f32, LINE2)).corner_radius(8).inner_margin(Margin::symmetric(20, 16)))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 4.0;
                let mut close = false;
                ui.horizontal(|ui| {
                    ui.label(big(&material, 19.0, TEXT));
                    ui.label(RichText::new(info.map(|i| i.kind.as_str()).unwrap_or_default()).size(12.5).color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.add(egui::Button::new(RichText::new("×").size(18.0).color(DIM)).frame(false)).on_hover_text("Close").clicked());
                });
                if let Some(t) = &pic {
                    ui.vertical_centered(|ui| crate::pictures::framed(ui, t, pic_w));
                }
                ui.add_space(4.0);
                uses_head(ui, &uses);
                ui.add_space(6.0);
                ui.label(label("Used in, out of all blueprints of the type"));
                uses_bars(ui, &uses);
                close
            });
        if modal.inner || modal.should_close() {
            self.window = None;
        }
    }

    /// Quality · where it is (click to move it; a long name takes a second line) · amount (click to
    /// correct) · ×.
    fn held_line(&mut self, ui: &mut Ui, s: &st::Stack) {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let place = if s.place.is_empty() { "Set location" } else { &s.place };
            let place = ui.painter().layout(place.to_string(), FontId::proportional(12.0), BLUE_TXT, w - 110.0 - 84.0 - 6.0);
            let h = (place.size().y + 8.0).max(24.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(w - 110.0, h), Sense::hover());
            ui.painter().hline(r.left()..=r.left() + w, r.top(), Stroke::new(1.0_f32, LINE));
            let q = if s.quality == st::NO_QUALITY { "no quality".to_string() } else { format!("Quality {}", s.quality) };
            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, q, FontId::proportional(12.5), TEXT);
            let at = r.with_min_x(r.left() + 84.0);
            let text = Label::new(place).selectable(false).sense(Sense::click());
            let tip = if s.place.is_empty() { "Click to say where it is".to_string() } else { format!("{}\nMoved it in the game? Click to record where it is now", s.place) };
            // (a child of its own: the amount stays where it is)
            let resp = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center))).add(text);
            if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.mv = Some(Move::from(&s.place, Some(s)));
            }
            let (r, _) = ui.allocate_exact_size(Vec2::new(86.0, h), Sense::hover());
            let r = Rect::from_center_size(r.center(), Vec2::new(r.width(), 24.0));
            let mine = |e: &&(st::Stack, String)| e.0.same(s);
            let mut v = self.edit.as_ref().filter(mine).map(|e| e.1.clone()).unwrap_or_else(|| plain(&s.material, s.amount));
            let edit = egui::TextEdit::singleline(&mut v).id_salt(("stored-page", &s.material, s.quality, &s.place)).frame(false).char_limit(9).margin(Margin::ZERO).horizontal_align(Align::Max).font(FontId::monospace(12.5));
            let resp = ui.put(r.shrink2(Vec2::new(0.0, 4.0)), edit).on_hover_text(if st::counted(&s.material) { "Pieces: click to correct" } else { "SCU: click to correct" });
            if resp.changed() {
                self.edit = Some((s.clone(), v));
            }
            if resp.lost_focus() {
                if let Some(n) = self.edit.take().and_then(|e| num(&e.1)).filter(|n| !st::counted(&s.material) || n.fract() == 0.0) {
                    if let Err(e) = st::set(s, n) {
                        self.note = Some((e, BAD));
                    }
                }
            }
            let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, h), Sense::hover());
            if ui.put(r, egui::Button::new(RichText::new("×").size(15.0).color(DIM)).frame(false)).on_hover_text("Remove from storage").clicked() {
                match st::set(s, 0.0) {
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
                let r = entry_frame()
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
        place_menu(ui, ("storage-place", recipe), &mut self.place, &mut self.find, "Where is it? (optional)", "", w - 8.0);
        if go {
            let place = self.place.clone();
            self.note = Some(match entered(&self.material, &self.amount, &self.quality).map(|s| s.at(&place)).and_then(|s| st::add(std::slice::from_ref(&s)).map(|()| s)) {
                Ok(s) => {
                    // ready for the next pile of the same material
                    self.amount.clear();
                    self.quality.clear();
                    let at = if s.place.is_empty() { String::new() } else { format!(" at {}", s.place) };
                    (format!("Added {} of {}{at}.", st::amount_text(&s.material, s.amount), s.name()), OK)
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
                let h = if s.place.is_empty() { 22.0 } else { 34.0 }; // (its place below)
                let r = cell(ui, 0, h);
                if !s.place.is_empty() {
                    let p = ui.painter().with_clip_rect(Rect::from_min_size(r.min, Vec2::new(w, h)));
                    p.text(pos2(r.left(), r.bottom() - 8.0), Align2::LEFT_CENTER, &s.place, FontId::proportional(10.5), DIM);
                }
                let r = r.with_max_y(r.top() + 22.0);
                let long = s.material.len() > 18; // "Recycled Material Composite" also uses the start of the next column
                ui.painter().with_clip_rect(r.with_max_x(r.right() + if long { 20.0 } else { 0.0 })).text(r.left_center(), Align2::LEFT_CENTER, &s.material, FontId::proportional(if long { 11.0 } else { 13.0 }), TEXT);
                let r = cell(ui, 1, h).with_max_y(r.bottom());
                let mine = |e: &&(st::Stack, String)| e.0.same(s);
                let mut v = self.edit.as_ref().filter(mine).map(|e| e.1.clone()).unwrap_or_else(|| plain(&s.material, s.amount));
                let r = r.with_min_x(r.left() + if long { 20.0 } else { 0.0 });
                let edit = egui::TextEdit::singleline(&mut v).id_salt(("stored", &s.material, s.quality, &s.place)).frame(false).char_limit(9).margin(Margin::ZERO).horizontal_align(Align::Max).font(mono());
                let resp = ui.put(r.shrink2(Vec2::new(0.0, 3.0)), edit).on_hover_text("Click to correct the amount");
                if resp.changed() {
                    self.edit = Some(((*s).clone(), v));
                }
                if resp.lost_focus() {
                    // not a number (or part of a gem): back to what it was
                    if let Some(n) = self.edit.take().and_then(|e| num(&e.1)).filter(|n| !st::counted(&s.material) || n.fract() == 0.0) {
                        if let Err(e) = st::set(s, n) {
                            self.note = Some((e, BAD));
                        }
                    }
                }
                let r = cell(ui, 2, h).with_max_y(r.bottom());
                if s.quality == st::NO_QUALITY {
                    right(ui, r, "–", mono(), FAINT);
                } else {
                    right(ui, r, &s.quality.to_string(), mono(), TEXT);
                }
                let r = cell(ui, 3, h).with_max_y(r.bottom());
                let x = r.with_min_x(r.right() - 18.0);
                if ui.put(x, egui::Button::new(RichText::new("×").size(15.0).color(DIM)).frame(false)).on_hover_text("Remove from storage").clicked() {
                    match st::set(s, 0.0) {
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
        let seen = screen.read(&mut |u| s.page(u, Vec2::new(1300.0, 2000.0), &Default::default));
        assert!(seen.iter().any(|t| t == "Iron") && seen.iter().any(|t| t.starts_with("Element Fe")), "{seen:?}");
        assert!(seen.iter().any(|t| t == "Quality 521"), "{seen:?}");
        // every material recipes use has what it is, and a box picture
        for (m, _) in st::materials() {
            let i = st::material_info(m).unwrap_or_else(|| panic!("no details for {m}"));
            assert!(crate::pictures::STORAGE.iter().any(|(k, _)| *k == i.picture), "{m}: no picture {}", i.picture);
        }
    }

    #[test]
    fn a_click_shows_the_blueprints_that_use_it() {
        let screen = super::super::clicks::Screen::new();
        let iron = crate::blueprints::catalog().iter().find(|b| b.receivable && b.recipe.contains("=Iron ")).unwrap();
        let mine: std::collections::BTreeSet<String> = [iron.id.clone()].into();
        let mut s = StorageUi { open: true, search: "Iron".into(), ..Default::default() };
        let full = Vec2::new(900.0, 2000.0);
        let used = format!("Used in {} blueprints", crate::blueprints::uses("Iron", &mine).iter().map(|u| u.used).sum::<usize>());
        let own = "You own 1 blueprint that uses it";
        let has = |seen: &[String], t: &str| seen.iter().any(|x| x == t);
        let seen = screen.read(&mut |u| s.page(u, full, &|| mine.clone()));
        assert!(has(&seen, "Blueprints") && !has(&seen, &used), "{seen:?}");
        // its description, or the line below
        for click in ["Element Fe", "Blueprints"] {
            screen.click(click, &mut |u| s.page(u, full, &|| mine.clone()));
            let seen = screen.read(&mut |u| s.page(u, full, &|| mine.clone()));
            assert!(has(&seen, &used) && has(&seen, own) && has(&seen, &iron.group), "{click}: {seen:?}");
            screen.click(click, &mut |u| s.page(u, full, &|| mine.clone()));
            assert_eq!(s.chosen, None, "a second click closes it");
        }
        // the picture (at the card's left, beside the name) opens its window: each type out of all of it
        screen.click_at(pos2(80.0, 100.0), &mut |u| s.page(u, full, &|| mine.clone()));
        assert_eq!((s.window.as_deref(), s.chosen.as_deref()), (Some("Iron"), None));
        let seen = screen.read(&mut |u| s.page(u, full, &|| mine.clone()));
        for g in crate::blueprints::uses("Iron", &mine) {
            assert!(has(&seen, &format!("{} of {}", g.used, g.of)), "{g:?} {seen:?}");
        }
        assert!(has(&seen, &used) && has(&seen, own));
        // Escape closes the window and leaves the page
        screen.key(egui::Key::Escape, &mut |u| s.page(u, full, &|| mine.clone()));
        assert_eq!((s.window.as_deref(), s.open), (None, true));
    }

    #[test]
    fn moving_part_of_a_line_and_back_by_clicking() {
        let screen = super::super::clicks::Screen::new();
        let full = Vec2::new(900.0, 2000.0);
        st::add(&[st::stack("Taranite", 700, 4.0).at("MIC-L2")]).unwrap();
        let at = |p: &str| st::stacks().iter().filter(|s| s.material == "Taranite" && s.place == p).map(|s| s.amount).sum::<f64>();
        let mut s = StorageUi { open: true, search: "Taranite".into(), ..Default::default() };
        // the line's place opens the window with that line ticked
        screen.click("MIC-L2", &mut |u| s.page(u, full, &Default::default));
        let m = s.mv.as_mut().expect("the window");
        assert_eq!((m.from.as_str(), m.lines.iter().filter(|l| l.1).count()), ("MIC-L2", 1));
        // nowhere chosen, then too much: nothing moves and it says why
        screen.click_last("Record move", &mut |u| s.page(u, full, &Default::default));
        assert_eq!(s.mv.as_ref().unwrap().wrong.as_deref(), Some("Choose where it is now."));
        // from the list of places, or typed
        screen.click("Choose where it is now", &mut |u| s.page(u, full, &Default::default));
        s.find = "lorv".into();
        screen.click_last("Lorville", &mut |u| s.page(u, full, &Default::default));
        assert_eq!((s.mv.as_ref().unwrap().to.as_str(), s.find.as_str()), ("Lorville", ""));
        screen.click_last("Lorville", &mut |u| s.page(u, full, &Default::default));
        s.find = "My Caterpillar".into();
        screen.click("Use \"My Caterpillar\"", &mut |u| s.page(u, full, &Default::default));
        let m = s.mv.as_mut().expect("a pick leaves the window open");
        assert_eq!(m.to, "My Caterpillar");
        m.to = "Lorville".into();
        m.lines.iter_mut().find(|l| l.1).unwrap().2 = "4.5".into();
        assert_eq!(m.what().unwrap_err(), "There's only 4 SCU of Taranite at quality 700.");
        m.lines.iter_mut().find(|l| l.1).unwrap().2 = "1.5".into();
        let seen = screen.read(&mut |u| s.page(u, full, &Default::default));
        assert!(["Selected: 1.50 SCU", "2.50 SCU stays at MIC-L2"].iter().all(|w| seen.iter().any(|t| t == w)), "{seen:?}");
        screen.click_last("Record move", &mut |u| s.page(u, full, &Default::default));
        assert!(s.mv.is_none());
        assert_eq!((at("MIC-L2"), at("Lorville")), (2.5, 1.5));
        let seen = screen.read(&mut |u| s.page(u, full, &Default::default));
        assert!(seen.iter().any(|t| t == "Recorded: Taranite at quality 700 is now at Lorville."), "{seen:?}");
        screen.click("Undo", &mut |u| s.page(u, full, &Default::default));
        assert_eq!((at("MIC-L2"), at("Lorville")), (4.0, 0.0));
        st::take(&[st::stack("Taranite", 700, 4.0)]).unwrap();
    }

    #[test]
    fn missing_locations_are_set_a_group_at_a_time() {
        let screen = super::super::clicks::Screen::new();
        let full = Vec2::new(900.0, 2000.0);
        // (a long list: the window has its full height at once, so its buttons stay put)
        let mut all: Vec<st::Stack> = (300..320).map(|q| st::stack("Laranite", q, 1.0)).collect();
        all.extend([st::stack("Laranite", 700, 4.0), st::stack("Laranite", 600, 1.0)]);
        st::add(&all).unwrap();
        let at = |p: &str| st::stacks().iter().filter(|s| s.material == "Laranite" && s.quality >= 600 && s.place == p).map(|s| s.amount).sum::<f64>();
        let mut s = StorageUi { open: true, search: "Laranite".into(), ..Default::default() };
        // from the side card: nothing ticked
        screen.click("Set missing locations (", &mut |u| s.page(u, full, &Default::default));
        let m = s.mv.as_mut().expect("the window");
        assert!(m.from.is_empty() && m.lines.len() > 1 && m.lines.iter().all(|l| !l.1));
        screen.click_last("Set location", &mut |u| s.page(u, full, &Default::default));
        let m = s.mv.as_mut().unwrap();
        assert_eq!(m.wrong.as_deref(), Some("Tick what's kept there."));
        m.lines.iter_mut().find(|l| l.0.material == "Laranite" && l.0.quality == 700).unwrap().1 = true;
        m.to = "Orison".into();
        screen.click_last("Set location", &mut |u| s.page(u, full, &Default::default));
        assert_eq!((at("Orison"), at("")), (4.0, 1.0));
        // it stays open for the next group, says what it did, and can undo it there
        let m = s.mv.as_ref().expect("still open");
        assert!(m.to.is_empty() && !m.lines.iter().any(|l| l.0.material == "Laranite" && l.0.quality == 700));
        let seen = screen.read(&mut |u| s.page(u, full, &Default::default));
        assert!(seen.iter().any(|t| t == "Where are these?") && seen.iter().any(|t| t == "Recorded: Laranite at quality 700 is now at Orison."), "{seen:?}");
        screen.click_last("Undo", &mut |u| s.page(u, full, &Default::default));
        assert_eq!((at("Orison"), at("")), (0.0, 5.0));
        assert!(s.mv.as_ref().unwrap().lines.iter().any(|l| l.0.material == "Laranite" && l.0.quality == 700), "back in the list");
        st::take(&all).unwrap();
    }

    #[test]
    fn the_load_adds_up_what_is_ticked() {
        let l = |m: &str, on: bool, v: &str| (st::stack(m, 700, 50.0), on, v.to_string());
        assert_eq!(load_text(&[l("Iron", true, "4.3"), l("Gold", true, "10"), l("Tin", false, "9")]), "14.30 SCU");
        assert_eq!(load_text(&[l("Iron", true, "1"), l("Hadanite", true, "6")]), "1.00 SCU + 6 pieces");
        assert_eq!(load_text(&[l("Hadanite", true, "1")]), "1 piece");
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
