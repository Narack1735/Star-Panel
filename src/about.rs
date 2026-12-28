//! "About this ship": the ? beside the ship's name opens a popup with the ship you're sitting in,
//! its key figures and the equipment it's sold with, from the game files (data/ships.json,
//! tools/gen_ships.py). Telemetry doesn't say which parts are fitted, so it's always the stock fit.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use eframe::egui::{self, pos2, Align, Color32, CornerRadius, Frame, Label, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};
use serde::Deserialize;

use crate::app::{BLUE_BG, BLUE_LINE, BLUE_TXT, DIM, LINE, LINE2, TEXT};
use crate::session::thousands;

const FILL: Color32 = Color32::from_rgb(0x0e, 0x15, 0x1e);
const TILE: Color32 = Color32::from_rgb(0x11, 0x1a, 0x25);
const SOFT: Color32 = Color32::from_rgb(0xa8, 0xb6, 0xc8);

#[derive(Deserialize, Debug)]
pub struct Quantum {
    gm: f64,
    kms: i64,
    scu: f64,
}

/// count, name, detail, size
#[derive(Deserialize, Debug)]
struct Weapon(u32, String, String, u32);

/// count, name, type, class, size, grade
#[derive(Deserialize, Debug)]
struct Part(u32, String, String, String, u32, String);

#[derive(Deserialize, Debug, Default)]
#[serde(default)]
pub struct Ship {
    pub name: String,
    kind: String,
    career: String,
    role: String,
    text: String,
    crew: u32,
    /// length, width, height in metres
    size: Vec<u32>,
    hull: i64,
    /// health of each generator
    shields: Vec<i64>,
    scm: i64,
    boost: i64,
    nav: i64,
    dps: i64,
    guns: u32,
    /// guns whose damage can't be given as one number (charged, beam)
    uncounted: u32,
    h2: f64,
    qt: Option<Quantum>,
    /// SCU of each cargo grid
    cargo: Vec<i64>,
    weapons: Vec<Weapon>,
    parts: Vec<Part>,
}

#[derive(Deserialize, Default)]
struct Ships {
    game: String,
    ships: BTreeMap<String, Ship>,
}

fn ships() -> &'static Ships {
    static D: OnceLock<Ships> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str(crate::datapack::text("ships.json", crate::built_in!("ships.json"))).unwrap_or_default())
}

/// The ship of a class name. One the data names differently goes by the shortest record that starts
/// with it ("RSI_Constellation_Andromeda" is "..._Andromeda_GS"); a special version of a ship
/// ("..._PU_AI_CIV", a wreck you've claimed) by the ship it's made from.
pub fn ship(class: &str) -> Option<&'static Ship> {
    let all = &ships().ships;
    let low = class.trim().to_lowercase();
    if low.is_empty() {
        return None;
    }
    if let Some(s) = all.get(&low) {
        return Some(s);
    }
    let longer = format!("{low}_");
    if let Some((_, s)) = all.iter().filter(|(k, _)| k.starts_with(&longer)).min_by_key(|(k, _)| k.len()) {
        return Some(s);
    }
    all.iter().filter(|(k, _)| low.starts_with(&format!("{k}_"))).max_by_key(|(k, _)| k.len()).map(|(_, s)| s)
}

/// A key figure: its name, the number, the unit, and a line under it.
type Figure = (&'static str, String, &'static str, String);

fn number(v: f64) -> String {
    if v >= 100.0 { thousands(v.round() as i64) } else { format!("{:.1}", v).trim_end_matches(".0").to_string() }
}

/// The figures a ship has; what the game files don't say is left out.
fn figures(s: &Ship) -> Vec<Figure> {
    let mut f: Vec<Figure> = Vec::new();
    let cargo: i64 = s.cargo.iter().sum();
    if cargo > 0 {
        let note = match s.cargo.len() {
            1 => "1 cargo grid".into(),
            2..=4 => s.cargo.iter().map(|n| thousands(*n)).collect::<Vec<_>>().join(" + "),
            n => format!("{n} cargo grids"),
        };
        f.push(("Cargo", thousands(cargo), "SCU", note));
    }
    if let Some(q) = &s.qt {
        f.push(("Quantum range", number(q.gm), "Gm", format!("{} km/s · {} SCU tank", thousands(q.kms), number(q.scu))));
    }
    if let Some(first) = s.shields.first() {
        let note = match s.shields.len() {
            1 => "1 generator".into(),
            n if s.shields.iter().all(|x| x == first) => format!("{n} generators, {} each", thousands(*first)),
            n => format!("{n} generators"),
        };
        f.push(("Shields", thousands(s.shields.iter().sum()), "HP", note));
    }
    if s.hull > 0 {
        f.push(("Hull", thousands(s.hull), "HP", "main body".into()));
    }
    if s.scm > 0 {
        f.push(("Combat speed", thousands(s.scm), "m/s", if s.boost > 0 { format!("{} m/s with boost", thousands(s.boost)) } else { String::new() }));
    }
    if s.nav > 0 {
        f.push(("Top speed", thousands(s.nav), "m/s", "in navigation mode".into()));
    }
    if s.dps > 0 {
        let counted = s.guns.saturating_sub(s.uncounted);
        let note = match (counted, s.uncounted) {
            (1, 0) => "1 gun".into(),
            (n, 0) => format!("all {n} guns hitting"),
            (n, _) => format!("{n} of {} guns", s.guns),
        };
        f.push(("Gun damage", thousands(s.dps), "per sec", note));
    }
    if s.h2 > 0.0 {
        f.push(("Hydrogen", number(s.h2), "SCU", "tank size".into()));
    }
    f
}

/// The round ? beside the ship's name. True when it's clicked.
pub fn button(ui: &mut Ui) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    let on = resp.hovered();
    ui.painter().circle(r.center(), 9.5, if on { BLUE_LINE } else { BLUE_BG }, Stroke::new(1.0_f32, if on { BLUE_TXT } else { BLUE_LINE }));
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(13.0), BLUE_TXT);
    resp.on_hover_text("About this ship: its figures and stock equipment").on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn tag(ui: &mut Ui, text: &str, blue: bool) {
    let (fg, bg, line) = if blue { (BLUE_TXT, BLUE_BG, BLUE_LINE) } else { (SOFT, TILE, LINE2) };
    Frame::new().fill(bg).stroke(Stroke::new(1.0_f32, line)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(10, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).size(12.0).color(fg));
    });
}

/// A small outlined box in a row, its right edge at `right`. Returns where the next one goes.
fn mark(ui: &Ui, right: f32, y: f32, w: f32, text: &str) -> f32 {
    if !text.is_empty() {
        let r = Rect::from_center_size(pos2(right - w / 2.0, y), Vec2::new(w, 18.0));
        ui.painter().rect(r, 4.0, Color32::TRANSPARENT, Stroke::new(1.0_f32, LINE2), egui::StrokeKind::Inside);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(11.0), if w > 40.0 { TEXT } else { SOFT });
    }
    right - w - 5.0
}

/// One line of equipment; a detail too long for it is cut short, and whole on hover.
fn row(ui: &mut Ui, count: u32, name: &str, detail: &str, marks: &[(f32, &str)]) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.0), Sense::hover());
    let y = r.center().y;
    let mut right = r.right();
    for (w, t) in marks.iter().rev() {
        right = mark(ui, right, y, *w, t);
    }
    let p = ui.painter();
    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0_f32, Color32::from_rgb(0x14, 0x1e, 0x2a)));
    p.text(pos2(r.left(), y), egui::Align2::LEFT_CENTER, format!("{count}×"), egui::FontId::proportional(14.0), BLUE_TXT);
    let mut job = egui::text::LayoutJob::default();
    job.append(name, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: TEXT, valign: Align::Center, ..Default::default() });
    if !detail.is_empty() {
        job.append(detail, 8.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: DIM, valign: Align::Center, ..Default::default() });
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - r.left() - 34.0).max(20.0));
    let g = ui.fonts(|f| f.layout_job(job));
    let cut = g.elided;
    p.galley(pos2(r.left() + 30.0, y - g.size().y / 2.0), g, TEXT);
    if cut {
        resp.on_hover_text(format!("{count}× {name}\n{detail}"));
    }
}

fn list_head(ui: &mut Ui, title: &str, right: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title.to_uppercase()).size(11.0).strong().color(DIM));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(right).size(12.0).color(TEXT)));
    });
    let r = ui.cursor();
    ui.painter().hline(r.left()..=r.left() + ui.available_width(), r.top() + 1.0, Stroke::new(1.0_f32, LINE));
    ui.add_space(3.0);
}

/// Side by side in `n` columns of the same width, or one under another when `n` is 1.
fn columns(ui: &mut Ui, n: usize, gap: f32, cells: &mut [&mut dyn FnMut(&mut Ui)]) {
    let total = ui.available_width();
    let w = ((total - gap * (n as f32 - 1.0)) / n as f32).floor();
    for line in cells.chunks_mut(n) {
        let at = ui.cursor().min;
        let mut h: f32 = 0.0;
        for (k, cell) in line.iter_mut().enumerate() {
            let r = Rect::from_min_size(pos2(at.x + k as f32 * (w + gap), at.y), Vec2::new(w, 10_000.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min)));
            child.set_width(w);
            cell(&mut child);
            h = h.max(child.min_rect().height());
        }
        ui.advance_cursor_after_rect(Rect::from_min_size(at, Vec2::new(total, h)));
        ui.add_space(8.0);
    }
}

fn figure(ui: &mut Ui, (label, value, unit, note): &Figure) {
    Frame::new().fill(TILE).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = Vec2::new(5.0, 1.0);
        ui.label(RichText::new(label.to_uppercase()).size(11.0).strong().color(DIM));
        ui.horizontal(|ui| {
            ui.label(RichText::new(value).size(21.0).color(TEXT));
            ui.label(RichText::new(*unit).size(12.0).color(DIM));
        });
        ui.add(Label::new(RichText::new(if note.is_empty() { " " } else { note }).size(11.5).color(DIM)).truncate());
    });
}

/// The popup. False once it's closed (its ×, Escape, or a click outside).
pub fn popup(ctx: &egui::Context, s: &Ship, picture: Option<&egui::TextureHandle>) -> bool {
    let screen = ctx.screen_rect().size();
    let width = (screen.x - 60.0).min(900.0) - 44.0;
    let wide = width > 640.0;
    let modal = egui::Modal::new(egui::Id::new("about-ship"))
        .frame(Frame::new().fill(FILL).stroke(Stroke::new(1.0_f32, LINE2)).corner_radius(8).inner_margin(Margin::symmetric(22, 18)))
        .show(ctx, |ui| {
            ui.set_width(width);
            let closed = head(ui, s, picture, wide);
            ui.add_space(12.0);
            egui::ScrollArea::vertical().max_height((screen.y - ui.min_rect().height() - 120.0).max(120.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let figs = figures(s);
                let mut tiles: Vec<_> = figs.iter().map(|f| move |ui: &mut Ui| figure(ui, f)).collect();
                let mut tiles: Vec<&mut dyn FnMut(&mut Ui)> = tiles.iter_mut().map(|t| t as &mut dyn FnMut(&mut Ui)).collect();
                columns(ui, if wide { 4 } else { 2 }, 8.0, &mut tiles);
                ui.add_space(6.0);
                let mut weapons = |ui: &mut Ui| {
                    list_head(ui, "Weapons", "size");
                    for w in &s.weapons {
                        row(ui, w.0, &w.1, &w.2, &[(26.0, &format!("S{}", w.3))]);
                    }
                };
                let mut parts = |ui: &mut Ui| {
                    list_head(ui, "Components", "class · size · grade");
                    for p in &s.parts {
                        // made for this ship alone: no grade letter
                        let grade = if p.5.len() > 1 { "–" } else { &p.5 };
                        let what = if p.1.eq_ignore_ascii_case(&p.2) { "" } else { &p.2 };
                        row(ui, p.0, &p.1, what, &[(78.0, &p.3), (26.0, &format!("S{}", p.4)), (26.0, grade)]);
                    }
                };
                let mut lists: Vec<&mut dyn FnMut(&mut Ui)> = Vec::new();
                if !s.weapons.is_empty() {
                    lists.push(&mut weapons);
                }
                if !s.parts.is_empty() {
                    lists.push(&mut parts);
                }
                columns(ui, if wide { 2 } else { 1 }, 26.0, &mut lists);
            });
            ui.separator();
            ui.horizontal(|ui| {
                let what = match s.kind.as_str() {
                    "suit" => "suit",
                    "ground" => "vehicle",
                    _ => "ship",
                };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("Game data {}", ships().game)).size(12.0).color(DIM));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(format!("Stock equipment, as the {what} is sold. Parts you've changed aren't shown.")).size(12.0).color(DIM)).truncate());
                    });
                });
            });
            closed
        });
    !(modal.inner || modal.should_close())
}

/// The picture, name, role and description. True when the × is clicked.
fn head(ui: &mut Ui, s: &Ship, picture: Option<&egui::TextureHandle>, wide: bool) -> bool {
    let mut closed = false;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        if let Some(t) = picture.filter(|_| wide) {
            let size = t.size_vec2();
            let k = (290.0 / size.x).min(230.0 / size.y);
            ui.add(egui::Image::new((t.id(), size * k)));
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    closed = ui.add(egui::Button::new(RichText::new("×").size(20.0).color(DIM)).frame(false)).on_hover_text("Close (Esc)").clicked();
                    ui.with_layout(Layout::left_to_right(Align::Min), |ui| ui.add(Label::new(RichText::new(&s.name).size(25.0).color(TEXT)).wrap()));
                });
            });
            ui.horizontal_wrapped(|ui| {
                for t in [&s.career, &s.role] {
                    if !t.is_empty() {
                        tag(ui, t, true);
                    }
                }
                if s.crew > 0 {
                    tag(ui, &format!("Crew {}", s.crew), false);
                }
                if let [l, w, h] = s.size[..] {
                    tag(ui, &format!("{l} × {w} × {h} m"), false);
                }
            });
            ui.add(Label::new(RichText::new(&s.text).size(13.5).line_height(Some(20.0)).color(SOFT)).wrap());
        });
    });
    closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ship_has_something_to_say() {
        let all = &ships().ships;
        assert!(all.len() > 300, "{}", all.len());
        for (class, s) in all {
            assert!(!s.name.is_empty() && !s.text.is_empty(), "{class}");
            assert!(s.kind == "suit" || (s.hull > 0 && !s.parts.is_empty()), "{class}");
            assert!(s.size.is_empty() || s.size.len() == 3, "{class}");
            assert!(s.parts.iter().all(|p| p.0 > 0 && !p.1.is_empty() && matches!(p.3.as_str(), "" | "Civilian" | "Military" | "Industrial" | "Competition" | "Stealth")), "{class}");
        }
    }

    #[test]
    fn found_by_the_class_the_game_sends() {
        assert_eq!(ship("ANVL_Liberator").unwrap().name, "Anvil Liberator");
        assert!(ship("RSI_Constellation_Andromeda").unwrap().name.contains("Andromeda"), "named longer in the data");
        assert_eq!(ship("ANVL_Liberator_PU_AI_CIV").unwrap().name, "Anvil Liberator", "a version of it");
        assert!(ship("").is_none() && ship("NOPE_Nothing").is_none());
    }

    #[test]
    fn every_ground_vehicle_and_suit_seat_has_one() {
        for l in crate::datapack::text("rides.tsv", crate::built_in!("rides.tsv")).lines().filter(|l| !l.starts_with('#')) {
            let class = l.split('\t').nth(1).unwrap();
            assert!(ship(class).is_some(), "{class}");
        }
    }

    #[test]
    fn the_popup_fits_the_window() {
        for size in [Vec2::new(1280.0, 820.0), Vec2::new(1000.0, 520.0), Vec2::new(560.0, 700.0)] {
            for class in ["RSI_Polaris", "GRIN_MTC", "ARGO_ATLS"] {
                let ctx = egui::Context::default();
                let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)), ..Default::default() };
                for _ in 0..4 {
                    let _ = ctx.run(input(), |ctx| assert!(popup(ctx, ship(class).unwrap(), None)));
                }
                let r = ctx.memory(|m| m.area_rect(egui::Id::new("about-ship"))).unwrap();
                assert!(r.top() >= 0.0 && r.left() >= 0.0 && r.right() <= size.x && r.bottom() <= size.y, "{class} in {size:?}: {r:?}");
            }
        }
    }

    #[test]
    fn the_figures() {
        let f = figures(ship("ANVL_Liberator").unwrap());
        assert_eq!(f[0], ("Cargo", "400".into(), "SCU", "192 + 128 + 80".into()));
        assert!(f.iter().any(|x| x.0 == "Quantum range" && x.1.starts_with("455")));
        assert_eq!(f.len(), 8);
        // a suit has none of what it isn't known for
        assert!(figures(ship("ARGO_ATLS").unwrap()).iter().all(|x| x.0 != "Quantum range"));
    }
}
