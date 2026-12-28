//! Polished steel look for the cockpit window: every card is a brushed-steel plate with a
//! light reflection, bevelled edges and four countersunk hex bolts, holding a sunken
//! glass-black well where the readings sit. Titles are etched silver nameplates.
//!
//! Everything is drawn with plain shapes plus one small brushed-grain texture made in code
//! (no image files). The plate is painted behind the content after the content is laid out,
//! so it always fits whatever the card holds.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use eframe::egui::{
    self, epaint::Vertex, pos2, Color32, ColorImage, FontId, Frame, Margin, Mesh, Pos2, Rect, Sense, Shape, Stroke, TextureHandle,
    TextureOptions, TextureWrapMode, Ui, Vec2,
};

// ---------------------------------------------------------------- the styles

/// How the window looks. The panels' layout is the same in all of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Steel,
    Hazard,
    Holo,
    Carbon,
}

pub const LOOKS: [(Look, &str, &str); 4] = [(Look::Steel, "steel", "Brushed steel"), (Look::Hazard, "hazard", "Hazard tape"), (Look::Holo, "holo", "Holographic"), (Look::Carbon, "carbon", "Carbon fibre")];

static NOW: AtomicUsize = AtomicUsize::new(0);

/// One of a style's colours, as the Options menu shows it.
pub struct Colour {
    key: &'static str,
    pub name: &'static str,
    pub swatch: Color32,
    /// what takes the place of the steel look's blue
    accent: [f32; 3],
    /// what the greys lean to
    grey: [f32; 3],
}

const fn colour(key: &'static str, name: &'static str, swatch: [u8; 3], accent: [f32; 3], grey: [f32; 3]) -> Colour {
    Colour { key, name, swatch: Color32::from_rgb(swatch[0], swatch[1], swatch[2]), accent, grey }
}

const HOLO: [Colour; 4] = [
    colour("cyan", "Cyan", [0x2c, 0xc9, 0xf1], [70.0, 214.0, 255.0], [0.62, 0.98, 1.16]),
    colour("ice", "Ice", [0xd3, 0xe6, 0xf7], [150.0, 205.0, 255.0], [0.90, 1.0, 1.12]),
    colour("amber", "Amber", [0xf3, 0xa5, 0x2b], [255.0, 184.0, 70.0], [1.14, 0.98, 0.76]),
    colour("neon", "Neon", [0xf7, 0x4f, 0xbd], [255.0, 110.0, 205.0], [1.06, 0.94, 1.14]),
];
/// The holographic light, from the top left to the bottom right, and the glass behind it.
const HOLO_LIGHT: [([[f32; 3]; 2], [[f32; 3]; 2]); 4] = [
    ([[0.10, 0.74, 1.0], [0.46, 0.30, 1.0]], [[9.0, 44.0, 66.0], [24.0, 20.0, 62.0]]),
    ([[0.72, 0.88, 1.0], [0.30, 0.52, 1.0]], [[22.0, 32.0, 46.0], [12.0, 22.0, 52.0]]),
    ([[1.0, 0.62, 0.12], [1.0, 0.25, 0.10]], [[52.0, 32.0, 10.0], [50.0, 14.0, 10.0]]),
    ([[1.0, 0.22, 0.74], [0.10, 0.74, 1.0]], [[52.0, 14.0, 46.0], [8.0, 34.0, 60.0]]),
];
const AMBER: usize = 2;

const CARBON: [Colour; 3] = [
    colour("black", "Black", [0x4b, 0x4e, 0x53], [96.0, 176.0, 255.0], [0.985, 1.0, 1.02]),
    // its readings are silver: red ones would look like warnings
    colour("red", "Red", [0x78, 0x16, 0x18], [236.0, 228.0, 222.0], [1.03, 0.995, 0.97]),
    colour("blue", "Blue", [0x18, 0x3a, 0x80], [96.0, 176.0, 255.0], [0.96, 1.0, 1.06]),
];
/// The dyed threads in the carbon weave.
const CARBON_DYE: [Option<[f32; 3]>; 3] = [None, Some([1.4, 0.15, 0.16]), Some([0.15, 0.42, 1.4])];

/// Which colour each style has (in LOOKS order).
static COLOUR: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

/// The colours a style comes in; none if it has only the one.
pub fn colours(l: Look) -> &'static [Colour] {
    match l {
        Look::Holo => &HOLO,
        Look::Carbon => &CARBON,
        _ => &[],
    }
}

pub fn colour_of(l: Look) -> usize {
    COLOUR[l as usize].load(Relaxed)
}

pub fn choose_colour(l: Look, i: usize) {
    COLOUR[l as usize].store(i, Relaxed);
    save();
}

fn file() -> std::path::PathBuf {
    crate::dirs::config().join("window-style")
}

/// The style and colours chosen last time (SC_NETMON_WINDOW="<style> <style>:<colour>": these, for
/// pictures of the window).
pub fn load() {
    let s = std::env::var("SC_NETMON_WINDOW").ok().or_else(|| std::fs::read_to_string(file()).ok()).unwrap_or_default();
    let (now, cols) = parse(&s);
    NOW.store(now, Relaxed);
    for (a, c) in COLOUR.iter().zip(cols) {
        a.store(c, Relaxed);
    }
}

/// "carbon holo:amber carbon:red": the style, then each style's colour. What it doesn't know is the first.
fn parse(s: &str) -> (usize, [usize; 4]) {
    let (mut now, mut cols) = (0, [0; 4]);
    let style = |k: &str| LOOKS.iter().position(|l| l.1 == k);
    for w in s.split_whitespace() {
        match w.split_once(':') {
            None => now = style(w).unwrap_or(0),
            Some((k, c)) => {
                if let Some(i) = style(k) {
                    cols[i] = colours(LOOKS[i].0).iter().position(|x| x.key == c).unwrap_or(0);
                }
            }
        }
    }
    (now, cols)
}

fn written(now: usize, cols: [usize; 4]) -> String {
    let mut s = LOOKS[now].1.to_string();
    for (l, c) in LOOKS.iter().zip(cols) {
        if let Some(x) = colours(l.0).get(c) {
            s += &format!(" {}:{}", l.1, x.key);
        }
    }
    s
}

fn save() {
    let cols = std::array::from_fn(|i| COLOUR[i].load(Relaxed));
    let _ = crate::dirs::save(&file(), &written(NOW.load(Relaxed), cols));
}

pub fn look() -> Look {
    LOOKS[NOW.load(Relaxed)].0
}

pub fn choose(l: Look) {
    let i = LOOKS.iter().position(|x| x.0 == l).unwrap_or(0);
    NOW.store(i, Relaxed);
    save();
}

/// The hazard look's label tape: already in its colours.
const LABEL_TAPE: [Color32; 2] = [Color32::from_rgb(0xf6, 0xb8, 0x1e), Color32::from_rgb(0xd9, 0x98, 0x0c)];

/// A colour of the steel look in the style of now. The window is written in the steel look's colours;
/// this turns its cool greys and its blue into the style's own. Colours that mean something (green,
/// yellow, red, violet) stay, or shift together where the style's accent would look like them.
fn recolour(look: Look, c: Color32) -> Color32 {
    let [r, g, b, a] = c.to_array();
    let (max, min) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
    if look == Look::Steel || max == min || LABEL_TAPE.contains(&c) || HOLO.iter().chain(&CARBON).any(|x| x.swatch == c) {
        return c; // plain white, black and grey: pictures and shadows
    }
    let light = 0.3 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32;
    let cool = b >= g && g >= r; // the greys and the blue; violet has more red than green
    let accent = (max - min) / max > 0.45 && max > 60.0;
    let tint = |t: [f32; 3], k: f32| {
        let l = 0.3 * t[0] + 0.59 * t[1] + 0.11 * t[2];
        let f = |x: f32| (x / l * light * k).round().clamp(0.0, a.max(1) as f32) as u8;
        Color32::from_rgba_premultiplied(f(t[0]), f(t[1]), f(t[2]), a)
    };
    let own = colours(look).get(colour_of(look));
    match (look, cool, accent) {
        (Look::Hazard, true, true) => tint([255.0, 200.0, 40.0], 1.3),
        (Look::Hazard, true, false) => tint([1.0, 0.955, 0.88], 1.0),
        // its accent is yellow, so "attention" moves on to orange
        (Look::Hazard, false, _) if r > 80 && g as f32 > 0.6 * r as f32 && b < g / 2 => tint([255.0, 128.0, 30.0], 0.86),
        (Look::Holo, false, _) if colour_of(look) == AMBER && r > 80 && g as f32 > 0.6 * r as f32 && b < g / 2 => tint([255.0, 128.0, 30.0], 0.86),
        (_, true, _) if own.is_some() => {
            let own = own.unwrap();
            match (look, accent) {
                (Look::Holo, true) => tint(own.accent, 1.12),
                (Look::Holo, false) => tint(own.grey, if light < 60.0 { 1.35 } else { 1.04 }),
                (_, true) => tint(own.accent, 1.06),
                (_, false) => tint(own.grey, 1.05),
            }
        }
        _ => c,
    }
}

/// Last thing in a frame: everything that was drawn, in the style's colours.
pub fn restyle(ctx: &egui::Context) {
    let look = look();
    if look == Look::Steel {
        return;
    }
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    ctx.graphics_mut(|g| {
        for id in layers {
            if let Some(list) = g.get_mut(id) {
                for i in 0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |s| egui::epaint::shape_transform::adjust_colors(&mut s.shape, move |c| *c = recolour(look, *c)));
                }
            }
        }
    });
}

/// A see-through colour as the pictures have it. egui's own `from_rgba_unmultiplied` works in linear
/// light, which turns a faint glow milky.
fn sheer(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let f = |x: u8| (x as u32 * a as u32 / 255) as u8;
    Color32::from_rgba_premultiplied(f(r), f(g), f(b), a)
}

fn picture(img: &image::RgbaImage) -> ColorImage {
    ColorImage { size: [img.width() as usize, img.height() as usize], pixels: img.pixels().map(|p| sheer(p[0], p[1], p[2], p[3])).collect() }
}

/// The holographic frame is rendered in cyan and violet: its light, in the scheme's colours instead.
fn relight(img: &mut image::RgbaImage) {
    let i = colour_of(Look::Holo);
    if i == 0 {
        return;
    }
    let light = HOLO_LIGHT[i].0;
    for p in img.pixels_mut() {
        let [r, g, b] = [p[0] as f32, p[1] as f32, p[2] as f32];
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        if max - min < 1.0 {
            continue;
        }
        // cyan has no red and much green; violet the other way round
        let t = ((r - g) / (max - min) * 0.5 + 0.5).clamp(0.0, 1.0);
        for k in 0..3 {
            let c = light[0][k] + (light[1][k] - light[0][k]) * t;
            p[k] = (min + (max - min) * c).round() as u8;
        }
    }
}

/// The carbon frame with every other thread dyed: the light threads take the colour, the dark ones stay
/// black, and so does the silver of the bevels.
fn dye(img: &mut image::RgbaImage) {
    let Some(dye) = CARBON_DYE[colour_of(Look::Carbon)] else { return };
    let step = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    for p in img.pixels_mut() {
        let l = 0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32;
        let w = step(36.0, 52.0, l) * (1.0 - step(90.0, 150.0, l));
        // a thread gets no brighter than this; above it, only a dim shine without colour
        let (thread, shine) = (l.min(56.0), (l - 56.0).max(0.0) * 0.45);
        for k in 0..3 {
            p[k] = (p[k] as f32 * (1.0 - w) + (thread * dye[k] + shine) * w).round() as u8;
        }
    }
}

/// The other styles' frames (tools/blender/window_frames.py): four corners, and four edges that repeat.
fn window_texture(ctx: &egui::Context, look: Look) -> Option<TextureHandle> {
    let id = egui::Id::new(("window-frame", look as usize, colour_of(look)));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return t;
    }
    let png: &[u8] = match look {
        Look::Hazard => include_bytes!("../data/window/hazard.png"),
        Look::Holo => include_bytes!("../data/window/holo.png"),
        Look::Carbon => include_bytes!("../data/window/carbon.png"),
        Look::Steel => return None,
    };
    let t = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok().map(|img| {
        let mut img = img.to_rgba8();
        if look == Look::Holo {
            relight(&mut img);
        } else if look == Look::Carbon {
            dye(&mut img);
        }
        let ci = picture(&img);
        // repeats along the edges
        ctx.load_texture("window-frame", ci, TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR })
    });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A frame of corners and repeating edges. Each edge holds a whole number of the pattern's steps
/// (64 px), so stripes meet both corners the same way; the pattern gives by less than half a step.
fn edged(tex: &TextureHandle, look: Look, r: Rect) -> Shape {
    const E: f32 = 20.0; // an edge's depth, in points
    // the holographic corners reach further along; a panel too small for them gets less of them
    let px: f32 = if look == Look::Holo { 64.0 } else { 40.0 };
    let c = (px / 2.0).min(r.width() / 2.0).min(r.height() / 2.0);
    let size = tex.size_vec2();
    let uv = |x: f32, y: f32| pos2(x / size.x, y / size.y);
    let mut m = Mesh::with_texture(tex.id());
    let mut quad = |p: [Pos2; 4], t: [Pos2; 4]| {
        let i = m.vertices.len() as u32;
        for k in 0..4 {
            m.vertices.push(Vertex { pos: p[k], uv: t[k], color: Color32::WHITE });
        }
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i + 1, i + 3, i + 2);
    };
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    for (k, (x, y)) in [(l, t), (rt - c, t), (l, b - c), (rt - c, b - c)].into_iter().enumerate() {
        let u = k as f32 * px;
        let cut = c * 2.0; // of the picture
        let (ul, vt) = (if k % 2 == 0 { u } else { u + px - cut }, if k < 2 { 0.0 } else { px - cut });
        quad([pos2(x, y), pos2(x + c, y), pos2(x, y + c), pos2(x + c, y + c)], [uv(ul, vt), uv(ul + cut, vt), uv(ul, vt + cut), uv(ul + cut, vt + cut)]);
    }
    // half a texel in from the rows above and below, or they'd shine through
    let row = |k: usize| (px + 0.5 + 40.0 * k as f32, px + 39.5 + 40.0 * k as f32);
    for (k, along) in [(0, r.width()), (1, r.width()), (2, r.height()), (3, r.height())] {
        let along = along - 2.0 * c;
        if along <= 0.0 {
            continue;
        }
        let (out, inn) = row(k);
        let end = (along * 2.0 / 64.0).round().max(1.0) * 64.0;
        let (x0, x1, y0, y1) = (l + c, rt - c, t + c, b - c);
        let (o0, o1, i0, i1) = (uv(0.0, out), uv(end, out), uv(0.0, inn), uv(end, inn));
        match k {
            0 => quad([pos2(x0, t), pos2(x1, t), pos2(x0, t + E), pos2(x1, t + E)], [o0, o1, i0, i1]),
            1 => quad([pos2(x0, b), pos2(x1, b), pos2(x0, b - E), pos2(x1, b - E)], [o0, o1, i0, i1]),
            2 => quad([pos2(l, y0), pos2(l, y1), pos2(l + E, y0), pos2(l + E, y1)], [o0, o1, i0, i1]),
            _ => quad([pos2(rt, y0), pos2(rt, y1), pos2(rt - E, y0), pos2(rt - E, y1)], [o0, o1, i0, i1]),
        }
    }
    Shape::mesh(m)
}

/// Steel border around the well (on screen, in points).
pub const BEZEL: i8 = 18;

/// The Blender-rendered frame (tools/blender/steel_frame.py): 512 x 512 px at 2x, bolts in the
/// corners, transparent centre. Drawn as a 9-slice: corners at full size, edges repeated (not
/// stretched, so the brushing and scratches keep their scale on long panels).
const FRAME_PNG: &[u8] = include_bytes!("../data/steel/frame@2x.png");
const FRAME_PX: f32 = 512.0;
const CORNER_PX: f32 = 40.0; // bezel (36 px) plus the lip

fn frame_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let id = egui::Id::new("steel-frame");
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return t;
    }
    let t = image::load_from_memory_with_format(FRAME_PNG, image::ImageFormat::Png).ok().map(|img| {
        let img = img.to_rgba8();
        let ci = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        ctx.load_texture("steel-frame", ci, TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// The rendered frame over a rect: corners at their size, edges repeated along the panel.
///
/// Long edges have no seams: edge tiles overlap and each one fades in over the one before it,
/// and the last tile is lined up with the far corner so both ends join the corners exactly.
fn nine_slice(tex: &TextureHandle, r: Rect) -> Shape {
    let c = CORNER_PX / 2.0; // 2x texture -> points
    let t = CORNER_PX / FRAME_PX;
    let seg = (FRAME_PX - 2.0 * CORNER_PX) / 2.0; // one edge tile, in points
    const BLEND: f32 = 40.0; // overlap between tiles, in points
    let mut m = Mesh::with_texture(tex.id());
    let (l, rt, tp, bt) = (r.left(), r.right(), r.top(), r.bottom());

    let quad = |m: &mut Mesh, p: [Pos2; 4], uv: [Pos2; 4], a: [u8; 4]| {
        let i = m.vertices.len() as u32;
        for k in 0..4 {
            m.vertices.push(Vertex { pos: p[k], uv: uv[k], color: Color32::from_white_alpha(a[k]) });
        }
        m.add_triangle(i, i + 1, i + 2);
        m.add_triangle(i + 1, i + 3, i + 2);
    };
    // corners
    for (x0, y0, u0, v0) in [(l, tp, 0.0, 0.0), (rt - c, tp, 1.0 - t, 0.0), (l, bt - c, 0.0, 1.0 - t), (rt - c, bt - c, 1.0 - t, 1.0 - t)] {
        quad(
            &mut m,
            [pos2(x0, y0), pos2(x0 + c, y0), pos2(x0, y0 + c), pos2(x0 + c, y0 + c)],
            [pos2(u0, v0), pos2(u0 + t, v0), pos2(u0, v0 + t), pos2(u0 + t, v0 + t)],
            [255; 4],
        );
    }

    // one edge from a0 to a1 along its length
    let edge = |m: &mut Mesh, a0: f32, a1: f32, horizontal: bool, near: bool| {
        if a1 - a0 <= 0.0 {
            return;
        }
        // tile starts: from the first corner, overlapping by BLEND; the last ends at the far corner
        let mut starts = vec![a0];
        while starts.last().unwrap() + seg < a1 {
            let next = starts.last().unwrap() + seg - BLEND;
            if next + seg >= a1 {
                break;
            }
            starts.push(next);
        }
        if a1 - seg > a0 + 0.01 {
            starts.push(a1 - seg);
        }
        let mut prev_end = a0;
        for (n, &s0) in starts.iter().enumerate() {
            let s1 = (s0 + seg).min(a1);
            let u = |s: f32| t + (1.0 - 2.0 * t) * ((s - s0) / seg);
            // fade in across the overlap with the tile before (the first tile is solid)
            let ramp_end = if n == 0 { s0 } else { prev_end.min(s1) };
            let pieces = [(s0.max(a0), ramp_end, true), (ramp_end, s1, false)];
            for (p0, p1, ramp) in pieces {
                if p1 - p0 <= 0.01 {
                    continue;
                }
                let (al0, al1) = if ramp { (0u8, 255u8) } else { (255, 255) };
                let (c0, c1) = (u(p0), u(p1));
                let (x0, x1, v0, v1) = if near { (0.0, c, 0.0, t) } else { (-c, 0.0, 1.0 - t, 1.0) };
                if horizontal {
                    let y = if near { tp } else { bt };
                    quad(
                        m,
                        [pos2(p0, y + x0), pos2(p1, y + x0), pos2(p0, y + x1), pos2(p1, y + x1)],
                        [pos2(c0, v0), pos2(c1, v0), pos2(c0, v1), pos2(c1, v1)],
                        [al0, al1, al0, al1],
                    );
                } else {
                    let x = if near { l } else { rt };
                    quad(
                        m,
                        [pos2(x + x0, p0), pos2(x + x1, p0), pos2(x + x0, p1), pos2(x + x1, p1)],
                        [pos2(v0, c0), pos2(v1, c0), pos2(v0, c1), pos2(v1, c1)],
                        [al0, al0, al1, al1],
                    );
                }
            }
            prev_end = s1;
        }
    };
    edge(&mut m, l + c, rt - c, true, true); // top
    edge(&mut m, l + c, rt - c, true, false); // bottom
    edge(&mut m, tp + c, bt - c, false, true); // left
    edge(&mut m, tp + c, bt - c, false, false); // right
    Shape::mesh(m)
}

const OUTLINE: Color32 = Color32::from_rgb(0x26, 0x2a, 0x30);
const STEEL_TOP: [f32; 3] = [0x9a as f32, 0xa1 as f32, 0xa9 as f32];
const STEEL_BOTTOM: [f32; 3] = [0x55 as f32, 0x5c as f32, 0x63 as f32];
const WELL_TOP: Color32 = Color32::from_rgb(0x0b, 0x0d, 0x10);
const WELL_BOTTOM: Color32 = Color32::from_rgb(0x17, 0x1a, 0x1e);

/// A small tileable brushed-steel grain (grey with partial alpha), made once per window.
fn grain(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::new("steel-grain");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    const W: usize = 256;
    const H: usize = 64;
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 1000) as f32 / 1000.0
    };
    let mut px = vec![Color32::TRANSPARENT; W * H];
    for y in 0..H {
        // each row: its own brightness, then long streaks smoothed along x
        let row = rnd() * 2.0 - 1.0;
        let mut streak = 0.0f32;
        for x in 0..W {
            // long, soft streaks: polished brushing rather than scratches
            streak = streak * 0.985 + (rnd() * 2.0 - 1.0) * 0.015;
            let v = (row * 0.7 + streak * 4.0).clamp(-1.0, 1.0);
            let (g, a) = if v >= 0.0 { (255u8, (v * 22.0) as u8) } else { (0u8, (-v * 18.0) as u8) };
            px[y * W + x] = Color32::from_rgba_unmultiplied(g, g, g, a);
        }
    }
    let img = ColorImage { size: [W, H], pixels: px };
    let opts = TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR };
    let t = ctx.load_texture("steel-grain", img, opts);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The steel face: a top-to-bottom gradient with a soft diagonal reflection, as one mesh.
fn face(r: Rect) -> Shape {
    const NX: usize = 24;
    const NY: usize = 10;
    let mut m = Mesh::default();
    let (w, h) = (r.width(), r.height());
    let diag = (w * w + h * h).sqrt().max(1.0);
    for j in 0..=NY {
        for i in 0..=NX {
            let (fx, fy) = (i as f32 / NX as f32, j as f32 / NY as f32);
            let p = pos2(r.left() + fx * w, r.top() + fy * h);
            let mut c = mix(STEEL_TOP, STEEL_BOTTOM, fy);
            // reflection band running across the plate at about 25 degrees from vertical
            let d = ((p.x - r.left()) * 0.9 + (p.y - r.top()) * 0.42) / diag;
            let band = (-((d - 0.42) / 0.09).powi(2)).exp() * 34.0 + (-((d - 0.62) / 0.05).powi(2)).exp() * 12.0;
            for k in &mut c {
                *k = (*k + band).min(255.0);
            }
            m.vertices.push(Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8) });
        }
    }
    for j in 0..NY {
        for i in 0..NX {
            let a = (j * (NX + 1) + i) as u32;
            let b = a + 1;
            let c = a + (NX + 1) as u32;
            let d = c + 1;
            m.add_triangle(a, b, c);
            m.add_triangle(b, d, c);
        }
    }
    Shape::mesh(m)
}

fn vgrad(r: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut m = Mesh::default();
    let i = m.vertices.len() as u32;
    for (p, c) in [(r.left_top(), top), (r.right_top(), top), (r.left_bottom(), bottom), (r.right_bottom(), bottom)] {
        m.vertices.push(Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: c });
    }
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i + 1, i + 3, i + 2);
    Shape::mesh(m)
}

fn line(a: Pos2, b: Pos2, c: Color32) -> Shape {
    Shape::line_segment([a, b], Stroke::new(1.0_f32, c))
}

/// A countersunk hex bolt.
fn bolt(c: Pos2) -> Vec<Shape> {
    let mut s = vec![
        Shape::circle_filled(c + Vec2::new(0.6, 0.8), 4.4, Color32::from_black_alpha(110)), // seat shadow
        Shape::circle_filled(c, 4.0, Color32::from_rgb(0x9e, 0xa6, 0xae)),
        Shape::circle_stroke(c, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(0x3c, 0x42, 0x48))),
        Shape::circle_filled(c + Vec2::new(-1.3, -1.4), 1.9, Color32::from_rgba_unmultiplied(0xf4, 0xf6, 0xf8, 170)),
    ];
    let hex: Vec<Pos2> = (0..6).map(|k| {
        let a = std::f32::consts::FRAC_PI_3 * k as f32 + 0.3;
        c + Vec2::new(a.cos(), a.sin()) * 1.9
    }).collect();
    s.push(Shape::convex_polygon(hex, Color32::from_rgb(0x3e, 0x45, 0x4c), Stroke::NONE));
    s
}

/// The plate: the Blender-rendered frame, or the code-drawn one if the image is missing.
fn plate_shapes(ctx: &egui::Context, r: Rect) -> Shape {
    if let Some(tex) = window_texture(ctx, look()) {
        return edged(&tex, look(), r);
    }
    if let Some(tex) = frame_texture(ctx) {
        return Shape::Vec(vec![Shape::rect_filled(r.shrink(2.0), 0.0, Color32::from_rgb(0x30, 0x34, 0x39)), nine_slice(&tex, r)]);
    }
    drawn_plate_shapes(ctx, r)
}

/// The code-drawn plate (fallback): outline, face, grain, bevel, bolts.
fn drawn_plate_shapes(ctx: &egui::Context, r: Rect) -> Shape {
    let tex = grain(ctx);
    let mut s = vec![Shape::rect_filled(r.expand(1.0), 2.0, OUTLINE), face(r)];
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(r.width() / 256.0, r.height() / 64.0));
    s.push(Shape::image(tex.id(), r, uv, Color32::WHITE));
    // bevel: light catches the top and left edges, the bottom and right fall into shadow
    s.push(line(r.left_top() + Vec2::new(0.5, 0.5), r.right_top() + Vec2::new(-0.5, 0.5), Color32::from_white_alpha(150)));
    s.push(line(r.left_top() + Vec2::new(0.5, 0.5), r.left_bottom() + Vec2::new(0.5, -0.5), Color32::from_white_alpha(110)));
    s.push(line(r.left_bottom() + Vec2::new(0.5, -0.5), r.right_bottom() + Vec2::new(-0.5, -0.5), Color32::from_black_alpha(130)));
    s.push(line(r.right_top() + Vec2::new(-0.5, 0.5), r.right_bottom() + Vec2::new(-0.5, -0.5), Color32::from_black_alpha(115)));
    let k = BEZEL as f32 / 2.0;
    for c in [r.left_top() + Vec2::new(k, k), r.right_top() + Vec2::new(-k, k), r.left_bottom() + Vec2::new(k, -k), r.right_bottom() + Vec2::new(-k, -k)] {
        s.extend(bolt(c));
    }
    Shape::Vec(s)
}

/// A sunken glass-black well with a faked inner shadow and a lit lip.
pub fn well_shapes(w: Rect) -> Shape {
    let rgb = Color32::from_rgb;
    match look() {
        Look::Steel => {}
        Look::Hazard => return Shape::Vec(vec![vgrad(w, rgb(0x0e, 0x0d, 0x0b), rgb(0x1a, 0x18, 0x14))]),
        // black glass, with the light from above in it
        Look::Carbon => {
            let top = Rect::from_min_max(w.min, pos2(w.right(), w.top() + (w.height() * 0.45).min(90.0)));
            return Shape::Vec(vec![vgrad(w, rgb(0x0c, 0x0d, 0x0e), rgb(0x10, 0x11, 0x13)), vgrad(top, sheer(255, 255, 255, 22), Color32::TRANSPARENT)]);
        }
        // (its glass and frame are one piece: panel_shapes)
        Look::Holo => {
            let g = HOLO_LIGHT[colour_of(Look::Holo)].1;
            let c = |i: usize, a: u8| sheer(g[i][0] as u8, g[i][1] as u8, g[i][2] as u8, a);
            return vgrad(w, c(0, 205), c(1, 215));
        }
    }
    let mut s = vec![vgrad(w, WELL_TOP, WELL_BOTTOM)];
    for i in 0..4 {
        let a = [120u8, 70, 38, 16][i];
        let o = i as f32 + 0.5;
        s.push(line(pos2(w.left(), w.top() + o), pos2(w.right(), w.top() + o), Color32::from_black_alpha(a)));
        s.push(line(pos2(w.left() + o, w.top()), pos2(w.left() + o, w.bottom()), Color32::from_black_alpha(a / 2)));
    }
    s.push(Shape::rect_stroke(w, 2.0, Stroke::new(1.0_f32, Color32::from_black_alpha(170)), egui::StrokeKind::Outside));
    s.push(line(pos2(w.left(), w.bottom() + 1.5), pos2(w.right() + 1.0, w.bottom() + 1.5), Color32::from_white_alpha(70)));
    s.push(line(pos2(w.right() + 1.5, w.top()), pos2(w.right() + 1.5, w.bottom() + 1.0), Color32::from_white_alpha(45)));
    Shape::Vec(s)
}

fn panel_shapes(ctx: &egui::Context, outer: Rect, well: Rect) -> Shape {
    if look() != Look::Holo {
        return Shape::Vec(vec![plate_shapes(ctx, outer), well_shapes(well)]);
    }
    // the glass reaches out to the light line, its two cut corners with it; hexagons fade in towards
    // the top right, and the frame lies over it all
    let g = outer.shrink(8.5);
    let (big, small) = (15.0f32.min(g.height() / 3.0), 6.0);
    let pts = [
        (g.left_top() + Vec2::new(big, 0.0)), (g.right_top() - Vec2::new(small, 0.0)), (g.right_top() + Vec2::new(0.0, small)), (g.right_bottom() - Vec2::new(0.0, big)),
        (g.right_bottom() - Vec2::new(big, 0.0)), (g.left_bottom() + Vec2::new(small, 0.0)), (g.left_bottom() - Vec2::new(0.0, small)), (g.left_top() + Vec2::new(0.0, big)),
    ];
    let at = |p: Pos2| ((p.x - g.left()) / g.width(), (p.y - g.top()) / g.height());
    let mix = |a: [f32; 4], b: [f32; 4], t: f32| sheer((a[0] + (b[0] - a[0]) * t) as u8, (a[1] + (b[1] - a[1]) * t) as u8, (a[2] + (b[2] - a[2]) * t) as u8, (a[3] + (b[3] - a[3]) * t) as u8);
    let [ga, gb] = HOLO_LIGHT[colour_of(Look::Holo)].1;
    let mut glass = Mesh::default();
    let mut hex = hex_texture(ctx).map(|t| Mesh::with_texture(t.id()));
    let c = g.center();
    for p in std::iter::once(c).chain(pts) {
        let (x, y) = at(p);
        // (deep teal, violet towards the bottom right)
        glass.vertices.push(Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: mix([ga[0], ga[1], ga[2], 205.0], [gb[0], gb[1], gb[2], 215.0], (x * 0.45 + y * 0.55).clamp(0.0, 1.0)) });
        if let Some(h) = &mut hex {
            let a = 14.0 + 62.0 * (x * 0.6 + (1.0 - y) * 0.4).powi(2);
            h.vertices.push(Vertex { pos: p, uv: pos2((p.x - g.left()) / 21.0, (p.y - g.top()) / 36.5), color: sheer(110, 214, 255, a as u8) });
        }
    }
    let n = pts.len() as u32;
    for m in std::iter::once(&mut glass).chain(hex.as_mut()) {
        for k in 0..n {
            m.add_triangle(0, k + 1, (k + 1) % n + 1);
        }
    }
    let mut s = vec![Shape::mesh(glass)];
    s.extend(hex.map(Shape::mesh));
    s.push(plate_shapes(ctx, outer));
    Shape::Vec(s)
}

fn hex_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let id = egui::Id::new("window-hex");
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return t;
    }
    let t = image::load_from_memory_with_format(include_bytes!("../data/window/hex.png"), image::ImageFormat::Png).ok().map(|img| {
        let img = img.to_rgba8();
        let ci = picture(&img);
        ctx.load_texture("window-hex", ci, TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR })
    });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A steel plate around a well; the card's content goes in the well.
pub fn plate<R>(ui: &mut Ui, inner: Margin, body: impl FnOnce(&mut Ui) -> R) -> R {
    let back = ui.painter().add(Shape::Noop);
    let r = Frame::new().inner_margin(Margin::same(BEZEL)).show(ui, |ui| {
        Frame::new().inner_margin(inner).show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
    });
    let outer = r.response.rect;
    let well = outer.shrink(BEZEL as f32);
    ui.painter().set(back, panel_shapes(ui.ctx(), outer, well));
    r.inner.inner
}

/// Paint a steel plate and its well into a rect laid out by hand (the ship view).
pub fn panel(ui: &Ui, r: Rect) {
    ui.painter().add(panel_shapes(ui.ctx(), r, r.shrink(BEZEL as f32)));
}

/// An etched silver nameplate for a card title.
pub fn nameplate(ui: &mut Ui, text: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_uppercase(), FontId::monospace(10.5), Color32::from_rgb(0x26, 0x2b, 0x31));
    let size = galley.size() + Vec2::new(14.0, 5.0);
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    draw_nameplate(ui.painter(), r, galley);
}

/// The same, its top centre at a position.
pub fn nameplate_centred(ui: &Ui, top: Pos2, text: &str) {
    let w = ui.painter().layout_no_wrap(text.to_uppercase(), FontId::monospace(10.5), Color32::WHITE).size().x + 14.0;
    nameplate_at(ui, pos2(top.x - w / 2.0, top.y), text);
}

/// A nameplate drawn at a position without taking layout space (e.g. over the character bay).
pub fn nameplate_at(ui: &Ui, at: Pos2, text: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_uppercase(), FontId::monospace(10.5), Color32::from_rgb(0x26, 0x2b, 0x31));
    let r = Rect::from_min_size(at, galley.size() + Vec2::new(14.0, 5.0));
    draw_nameplate(ui.painter(), r, galley);
}

fn draw_nameplate(p: &egui::Painter, r: Rect, galley: std::sync::Arc<egui::Galley>) {
    let at = r.left_top() + Vec2::new(7.0, 2.5);
    let rgb = Color32::from_rgb;
    match look() {
        Look::Steel => {}
        // a strip of yellow label tape
        Look::Hazard => {
            p.rect_filled(r.expand(1.0), 1.0, Color32::from_black_alpha(150));
            p.add(vgrad(r, LABEL_TAPE[0], LABEL_TAPE[1]));
            p.galley_with_override_text_color(at, galley, rgb(0x17, 0x14, 0x0c));
            return;
        }
        // a slanted tab of light, with two slashes running off it
        Look::Holo => {
            let (s, h) = (5.0, r.height());
            let slant = |x0: f32, x1: f32| vec![pos2(x0 + s, r.top()), pos2(x1 + s, r.top()), pos2(x1, r.top() + h), pos2(x0, r.top() + h)];
            p.add(Shape::convex_polygon(slant(r.left() - 1.0, r.right() + 1.0), sheer(50, 190, 255, 62), Stroke::NONE));
            p.add(Shape::convex_polygon(slant(r.left() - 1.0, r.left() + 1.5), rgb(0x8c, 0xf0, 0xff), Stroke::NONE));
            for (k, a) in [(0.0, 120u8), (1.0, 60)] {
                let x = r.right() + 4.0 + k * 5.0;
                p.add(Shape::convex_polygon(slant(x, x + 2.5), sheer(110, 225, 255, a), Stroke::NONE));
            }
            p.galley_with_override_text_color(at + Vec2::new(1.5, 0.0), galley, rgb(0xe2, 0xfb, 0xff));
            return;
        }
        // black anodised, engraved, with a machined edge
        Look::Carbon => {
            let i = colour_of(Look::Carbon);
            p.rect_filled(r.expand(1.0), 2.0, if i == 0 { rgb(0x8d, 0x90, 0x94) } else { CARBON[i].swatch });
            p.add(vgrad(r, rgb(0x2b, 0x2d, 0x30), rgb(0x15, 0x16, 0x18)));
            p.galley_with_override_text_color(at, galley, rgb(0xea, 0xec, 0xee));
            return;
        }
    }
    p.rect_filled(r.expand(1.0), 2.0, Color32::from_black_alpha(140));
    p.add(vgrad(r, Color32::from_rgb(0xe2, 0xe6, 0xea), Color32::from_rgb(0xa0, 0xa7, 0xaf)));
    p.add(line(r.left_top() + Vec2::new(0.0, 0.5), r.right_top() + Vec2::new(0.0, 0.5), Color32::from_white_alpha(220)));
    p.add(line(r.left_bottom() + Vec2::new(0.0, -0.5), r.right_bottom() + Vec2::new(0.0, -0.5), Color32::from_black_alpha(90)));
    // engraved: a light line under the dark letters
    p.galley_with_override_text_color(at + Vec2::new(0.0, 0.8), galley.clone(), Color32::from_white_alpha(150));
    p.galley(at, galley, Color32::from_rgb(0x26, 0x2b, 0x31));
}

/// Faint scan lines and a glass reflection over the character bay.
pub fn bay_glass(ui: &Ui, r: Rect) {
    let p = ui.painter_at(r);
    let mut y = r.top() + 1.0;
    while y < r.bottom() {
        p.add(line(pos2(r.left(), y), pos2(r.right(), y), Color32::from_white_alpha(5)));
        y += 4.0;
    }
    // soft reflection from the top-left corner of the glass
    let tri = vec![r.left_top(), pos2(r.left() + r.width() * 0.3, r.top()), pos2(r.left(), r.top() + r.height() * 0.18)];
    let mut m = Mesh::default();
    for (pt, a) in tri.iter().zip([9u8, 0, 0]) {
        m.vertices.push(Vertex { pos: *pt, uv: egui::epaint::WHITE_UV, color: Color32::from_white_alpha(a) });
    }
    m.add_triangle(0, 1, 2);
    p.add(Shape::mesh(m));
}

/// A thin orange hazard stripe (for Alert / Danger).
pub fn hazard(ui: &mut Ui, height: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 1.0, Color32::from_rgb(0x15, 0x18, 0x1c));
    let mut x = r.left() - height;
    while x < r.right() + height {
        let poly = vec![pos2(x, r.bottom()), pos2(x + height, r.top()), pos2(x + height + 7.0, r.top()), pos2(x + 7.0, r.bottom())];
        p.add(Shape::convex_polygon(poly, Color32::from_rgb(0xff, 0x87, 0x16), Stroke::NONE));
        x += 14.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_file_round_trip() {
        assert_eq!(parse("holo"), (2, [0; 4])); // as first written, without colours
        assert_eq!(parse("carbon holo:amber carbon:red"), (3, [0, 0, 2, 1]));
        assert_eq!(parse("what holo:plaid steel:red"), (0, [0; 4]));
        assert_eq!(parse(&written(3, [0, 0, 3, 2])), (3, [0, 0, 3, 2]));
    }
}
