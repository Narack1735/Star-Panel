//! How deck keys are drawn, in every deck style.
//!
//! Picture keys are renders of real hardware (data/mfd*, from tools/blender) with the key's name
//! drawn live; information keys are round gauges, lit warning tiles and readouts on the style's
//! empty face. A `Theme` holds what differs between styles: lettering, colours, layout, glow.
//!
//! Colour always means state: green good / on, yellow moving / attention, red off / alert. A key
//! with no state has a plain name and no line under it.

use std::collections::HashMap;
use std::sync::OnceLock;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::{imageops::FilterType, RgbaImage};

use crate::mfd::Look;

pub type Rgb = [u8; 3];
pub const GREEN: Rgb = [61, 220, 151];
pub const YELLOW: Rgb = [250, 200, 60];
pub const RED: Rgb = [255, 72, 84];
pub const BLUE: Rgb = [84, 190, 245];
pub const VIOLET: Rgb = [178, 140, 255];
pub const WHITE: Rgb = [236, 240, 238];
pub const GREY: Rgb = [120, 131, 143];
const INK: Rgb = [18, 14, 12];

/// Everything is laid out on a 576-unit face and drawn at 288 px, then scaled to the key.
const UNITS: f32 = 576.0;
const PX: u32 = 288;
const K: f32 = PX as f32 / UNITS;

/// A drawn key's content.
#[derive(Clone, Debug, Default)]
pub enum Face {
    /// a level: a 270 degree ring with the value inside
    Gauge { name: String, value: String, sub: String, frac: f64, ring: Rgb, state: Option<Rgb> },
    /// a warning light or a word: `lit` fills the whole tile; otherwise the tile stays dark with the
    /// word in `quiet` (a calm state) or grey (off)
    Tile { name: String, word: String, lit: Option<Rgb>, quiet: Option<Rgb> },
    /// words, money, numbers: big text, a line under it, perhaps a graph (0..1) or a bar
    Readout { name: String, big: String, unit: String, sub: String, sub_col: Option<Rgb>, graph: Vec<f32>, bar: Option<(f64, Rgb)>, state: Option<Rgb> },
    #[default]
    Empty,
}

// ---------------------------------------------------------------- the styles

/// How a style shows a level (health, fuel, ping...).
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Level {
    /// a round gauge with the value inside
    Ring,
    /// the value over a row of lit blocks
    Blocks,
    /// the value over a level in a machined slot, with a scale
    Slot,
    /// an aircraft instrument: scale, needle on a hub, the value under it
    Needle,
}

/// What makes a style. Sizes and places are in face units; colours are looked up by the colour a
/// face asks for (see `tone`).
pub(crate) struct Theme {
    font: usize, // in fonts()
    pub(crate) level: Level,
    /// font size for a size asked for in Modern's terms
    pub(crate) text: f32,
    /// the name: size, middle, widest
    name: (f32, f32, f32),
    /// the line under it: middle, half width, half height
    lamp: (f32, f32, f32),
    /// the content area: scale, and where Modern's middle (258) goes
    area: (f32, f32),
    /// what dims when a function is off: left, top, right, bottom, corner; and to how much
    dim: ((f32, f32, f32, f32), f32, f32),
    /// where the "unbound" tag sits
    tag: f32,
    /// glow round the lettering, 0..1
    pub(crate) glow: f32,
    /// CRT scan lines over everything drawn
    scan: bool,
    /// how dark the picture gets behind the name, 0..1 (steel has a plate there instead)
    shade: f32,
    white: Rgb,
    grey: Rgb,
    blue: Rgb,
    violet: Rgb,
    states: [Rgb; 3],
    /// unlit parts: gauge track, tile edge, tile, tile highlight, an unlit tile's word
    pub(crate) dark: [Rgb; 5],
}

const STATES: [Rgb; 3] = [GREEN, YELLOW, RED];

const MODERN: Theme = Theme {
    level: Level::Needle, font: 0, text: 1.0, name: (88.0, 476.0, 480.0), lamp: (524.0, 92.0, 7.0), area: (1.0, 258.0), dim: ((35.0, 35.0, 541.0, 541.0), 31.0, 0.42), tag: 52.0, glow: 0.0, scan: false, shade: 0.75,
    white: WHITE, grey: GREY, blue: BLUE, violet: VIOLET, states: STATES,
    dark: [[26, 33, 41], [44, 51, 59], [20, 24, 29], [27, 32, 38], [74, 84, 95]],
};
/// Amber light in a hazard frame.
const INDUSTRIAL: Theme = Theme {
    level: Level::Blocks, font: 1, text: 0.76, name: (70.0, 450.0, 424.0), lamp: (494.0, 92.0, 6.0), area: (0.87, 236.0), dim: ((60.0, 60.0, 516.0, 416.0), 18.0, 0.42), tag: 88.0, glow: 0.4, scan: false, shade: 0.75,
    white: [255, 214, 160], grey: [208, 150, 90], blue: [255, 146, 36], violet: [255, 196, 120], states: STATES,
    dark: [[60, 37, 16], [92, 57, 25], [28, 18, 9], [38, 25, 13], [158, 108, 60]],
};
/// Bolted steel; the name is on a riveted plate.
const STEEL: Theme = Theme {
    level: Level::Slot, font: 0, text: 1.0, name: (79.0, 449.0, 352.0), lamp: (490.0, 70.0, 4.0), area: (0.84, 230.0), dim: ((60.0, 60.0, 516.0, 410.0), 2.0, 0.45), tag: 86.0, glow: 0.35, scan: false, shade: 0.0,
    white: [236, 240, 244], grey: [150, 158, 168], blue: BLUE, violet: VIOLET, states: STATES,
    dark: [[18, 20, 23], [96, 101, 108], [24, 26, 30], [34, 37, 41], [98, 106, 116]],
};
/// Light on glass.
const HUD: Theme = Theme {
    level: Level::Ring, font: 2, text: 0.96, name: (87.0, 474.0, 470.0), lamp: (525.0, 92.0, 5.0), area: (0.98, 252.0), dim: ((18.0, 18.0, 558.0, 426.0), 26.0, 0.55), tag: 50.0, glow: 0.9, scan: false, shade: 0.75,
    white: [214, 244, 255], grey: [104, 160, 190], blue: [84, 206, 255], violet: [190, 150, 255], states: STATES,
    dark: [[10, 44, 64], [30, 98, 132], [5, 22, 34], [8, 30, 46], [44, 100, 130]],
};
/// Green phosphor behind scan lines.
const CRT: Theme = Theme {
    level: Level::Ring, font: 3, text: 1.0, name: (87.0, 448.0, 420.0), lamp: (498.0, 92.0, 5.0), area: (0.88, 238.0), dim: ((46.0, 46.0, 530.0, 420.0), 58.0, 0.42), tag: 92.0, glow: 0.3, scan: true, shade: 0.88,
    white: [222, 255, 228], grey: [122, 204, 144], blue: [96, 240, 130], violet: [96, 240, 130], states: [[140, 255, 166], [255, 208, 96], [255, 122, 110]],
    dark: [[6, 48, 20], [20, 96, 42], [3, 22, 9], [5, 32, 14], [58, 146, 82]],
};

pub(crate) fn theme(style: &str) -> &'static Theme {
    match style {
        "steel" => &STEEL,
        "hud" => &HUD,
        "crt" => &CRT,
        "modern" => &MODERN,
        _ => &INDUSTRIAL, // "mfd"
    }
}

impl Theme {
    pub(crate) fn lettering(&self) -> &'static FontArc {
        &fonts()[self.font]
    }

    /// The style's version of a colour a face asks for. A colour at a third of its strength (the off
    /// beat of a blink) stays at a third.
    pub(crate) fn tone(&self, c: Rgb) -> Rgb {
        for (from, to) in [(GREEN, self.states[0]), (YELLOW, self.states[1]), (RED, self.states[2]), (WHITE, self.white), (GREY, self.grey), (BLUE, self.blue), (VIOLET, self.violet)] {
            if c == from {
                return to;
            }
            if c == from.map(|v| v / 3) {
                return to.map(|v| v / 3);
            }
        }
        c
    }
}

fn fonts() -> &'static [FontArc; 4] {
    static F: OnceLock<[FontArc; 4]> = OnceLock::new();
    F.get_or_init(|| {
        [
            FontArc::try_from_slice(include_bytes!("../data/fonts/modern-keys.ttf")).expect("modern-keys.ttf"),
            FontArc::try_from_slice(include_bytes!("../data/fonts/industrial-keys.ttf")).expect("industrial-keys.ttf"),
            FontArc::try_from_slice(include_bytes!("../data/fonts/hud-keys.ttf")).expect("hud-keys.ttf"),
            FontArc::try_from_slice(include_bytes!("../data/fonts/crt-keys.ttf")).expect("crt-keys.ttf"),
        ]
    })
}

/// The name on a picture key.
fn label(icon: &str) -> String {
    static L: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let l = L.get_or_init(|| include_str!("../data/mfd_modern/labels.tsv").lines().filter_map(|l| l.split_once('\t')).collect());
    l.get(icon).map(|s| s.to_string()).unwrap_or_else(|| icon.to_uppercase())
}

// ---------------------------------------------------------------- drawing (in face units)

type Area = (f32, f32, f32, f32);

struct Canvas {
    img: RgbaImage,
    t: &'static Theme,
    /// the current layout: scale, and where (288, 258) goes
    at: (f32, f32),
}

impl Canvas {
    fn new(base: &RgbaImage, style: &str) -> Self {
        Canvas { img: image::imageops::resize(base, PX, PX, FilterType::CatmullRom), t: theme(style), at: (1.0, 258.0) }
    }

    /// Half size, as a plain average: no bright edges from sharpening.
    fn done(self) -> RgbaImage {
        image::imageops::resize(&self.img, 144, 144, FilterType::Triangle)
    }

    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - UNITS / 2.0) * self.at.0 + UNITS / 2.0, (y - 258.0) * self.at.0 + self.at.1)
    }

    fn mix(&mut self, x: u32, y: u32, c: Rgb, a: f32) {
        self.mix_lines(x, y, c, a, 0.28);
    }

    /// `lines`: how much darker it gets between the scan lines, in a style that has them.
    fn mix_lines(&mut self, x: u32, y: u32, c: Rgb, a: f32, lines: f32) {
        if a <= 0.0 {
            return;
        }
        let k = if self.t.scan { 1.0 - lines + lines * (0.5 + 0.5 * (y as f32 / K * std::f32::consts::TAU / 8.0).cos()) } else { 1.0 };
        let p = self.img.get_pixel_mut(x, y);
        for j in 0..3 {
            p.0[j] = (p.0[j] as f32 * (1.0 - a) + c[j] as f32 * k * a).round() as u8;
        }
    }

    /// Paint a shape given by its distance function (on the key, negative inside), with a soft glow
    /// of `halo` units round it. `c` may depend on the height.
    fn shape(&mut self, b: Area, halo: f32, dist: impl Fn(f32, f32) -> f32, c: impl Fn(f32) -> Rgb) {
        let px = |v: f32| (v * K).clamp(0.0, PX as f32) as u32;
        let m = halo + 2.0;
        for y in px(b.1 - m)..px(b.3 + m) {
            for x in px(b.0 - m)..px(b.2 + m) {
                let (ux, uy) = ((x as f32 + 0.5) / K, (y as f32 + 0.5) / K);
                let d = dist(ux, uy);
                let a = (0.5 - d * K).clamp(0.0, 1.0);
                let g = if halo > 0.0 && d > 0.0 { (1.0 - d / halo).clamp(0.0, 1.0).powi(2) * 0.42 } else { 0.0 };
                self.mix(x, y, c(uy), a.max(g));
            }
        }
    }

    fn rrect(&mut self, r: Area, radius: f32, halo: f32, c: impl Fn(f32) -> Rgb) {
        let ((x0, y0), (x1, y1)) = (self.p(r.0, r.1), self.p(r.2, r.3));
        let d = rounded((x0, y0, x1, y1), radius * self.at.0);
        self.shape((x0, y0, x1, y1), halo, d, c);
    }

    /// Part of a ring, from `from` to `to` degrees (clockwise, 0 = right).
    fn arc(&mut self, (cx, cy): (f32, f32), r: f32, width: f32, (from, to): (f32, f32), halo: f32, c: Rgb) {
        if to <= from {
            return;
        }
        let (cx, cy) = self.p(cx, cy);
        let (r, width) = (r * self.at.0, width * self.at.0);
        let (mid, half) = (((from + to) / 2.0).to_radians(), ((to - from) / 2.0).to_radians());
        let dist = move |x: f32, y: f32| {
            // fold onto the arc's middle, then: within its angle the ring, outside it the nearer end
            let (dx, dy) = (x - cx, y - cy);
            let (c, s) = (mid.cos(), mid.sin());
            let (a, b) = (dx * c + dy * s, (dy * c - dx * s).abs());
            if b.atan2(a) <= half { (dx.hypot(dy) - r).abs() - width / 2.0 } else { (a - r * half.cos()).hypot(b - r * half.sin()) - width / 2.0 }
        };
        let m = r + width / 2.0;
        self.shape((cx - m, cy - m, cx + m, cy + m), halo, dist, |_| c);
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgb) {
        let (a, b, w) = (self.p(a.0, a.1), self.p(b.0, b.1), width * self.at.0 / 2.0);
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (vx * vx + vy * vy).max(1e-6);
        let dist = move |x: f32, y: f32| {
            let t = (((x - a.0) * vx + (y - a.1) * vy) / len2).clamp(0.0, 1.0);
            (x - a.0 - t * vx).hypot(y - a.1 - t * vy) - w
        };
        self.shape((a.0.min(b.0) - w, a.1.min(b.1) - w, a.0.max(b.0) + w, a.1.max(b.1) + w), 0.0, dist, |_| c);
    }

    /// A needle from `a` (wide end) to `b` (its tip).
    fn needle(&mut self, a: (f32, f32), b: (f32, f32), (wide, tip): (f32, f32), c: Rgb) {
        let (a, b, s) = (self.p(a.0, a.1), self.p(b.0, b.1), self.at.0 / 2.0);
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (vx * vx + vy * vy).max(1e-6);
        let dist = move |x: f32, y: f32| {
            let t = (((x - a.0) * vx + (y - a.1) * vy) / len2).clamp(0.0, 1.0);
            (x - a.0 - t * vx).hypot(y - a.1 - t * vy) - (wide + (tip - wide) * t) * s
        };
        let w = wide * s;
        self.shape((a.0.min(b.0) - w, a.1.min(b.1) - w, a.0.max(b.0) + w, a.1.max(b.1) + w), 0.0, dist, |_| c);
    }

    /// Width of some text, in the layout's units.
    fn width(&self, s: &str, size: f32) -> f32 {
        let f = &fonts()[self.t.font];
        let sf = f.as_scaled(PxScale::from(size * self.t.text));
        s.chars().map(|c| sf.h_advance(f.glyph_id(c))).sum()
    }

    /// The largest size up to `size` at which `s` fits `max`.
    fn fitting(&self, s: &str, size: f32, max: f32) -> f32 {
        let w = self.width(s, size);
        if w > max { size * max / w } else { size }
    }

    /// Text from x, its capitals centred on `cy`.
    fn text(&mut self, s: &str, size: f32, x: f32, cy: f32, c: Rgb, glow: f32) {
        let f = &fonts()[self.t.font];
        let px = PxScale::from(size * self.t.text * self.at.0 * K);
        let sf = f.as_scaled(px);
        let cap = f.outline_glyph(f.glyph_id('H').with_scale(px)).map(|g| g.px_bounds().height()).unwrap_or(px.y * 0.6);
        let (x0, y0) = self.p(x, cy);
        let (mut x, base) = (x0 * K, y0 * K + cap / 2.0);
        let n = PX as usize;
        let mut cover = vec![0f32; n * n];
        for ch in s.chars() {
            let id = f.glyph_id(ch);
            if let Some(g) = f.outline_glyph(id.with_scale_and_position(px, ab_glyph::point(x, base))) {
                let b = g.px_bounds();
                g.draw(|gx, gy, a| {
                    let (xx, yy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if (0..n as i32).contains(&xx) && (0..n as i32).contains(&yy) {
                        let p = &mut cover[yy as usize * n + xx as usize];
                        *p = p.max(a.min(1.0));
                    }
                });
            }
            x += sf.h_advance(id);
        }
        if glow > 0.0 {
            let (y0, y1) = (((base - cap - 14.0).max(0.0)) as usize, ((base + 14.0).clamp(0.0, n as f32)) as usize);
            let soft = blur(&cover, n, y0, y1);
            for y in y0..y1 {
                for x in 0..n {
                    self.mix(x as u32, y as u32, c, (soft[(y - y0) * n + x] * glow * 0.6).min(1.0));
                }
            }
        }
        for (k, a) in cover.iter().enumerate().filter(|(_, a)| **a > 0.0) {
            self.mix_lines((k % n) as u32, (k / n) as u32, c, *a, 0.10);
        }
    }

    fn centred(&mut self, s: &str, size: f32, cy: f32, max: f32, c: Rgb) {
        let size = self.fitting(s, size, max);
        self.text(s, size, UNITS / 2.0 - self.width(s, size) / 2.0, cy, c, 0.0);
    }

    /// Darken the picture softly where the name and its line go.
    fn shade(&mut self, s: &str) {
        let t = self.t;
        if t.shade <= 0.0 {
            return;
        }
        const SOFT: f32 = 34.0;
        let (size, cy, max) = t.name;
        let half = self.width(s, self.fitting(s, size / t.text, max)) / 2.0 + 10.0;
        let half = half.max(t.lamp.1 + 8.0);
        let d = rounded((UNITS / 2.0 - half, cy - size * 0.42, UNITS / 2.0 + half, t.lamp.0 + t.lamp.2 + 2.0), 16.0);
        let screen = rounded(t.dim.0, t.dim.1);
        for (x, y, p) in self.img.enumerate_pixels_mut() {
            let (ux, uy) = ((x as f32 + 0.5) / K, (y as f32 + 0.5) / K);
            // not on the frame: it ends with the screen (left, right and below)
            let k = (1.0 - d(ux, uy).max(0.0) / SOFT).clamp(0.0, 1.0);
            let inside = if uy > 300.0 { (1.0 - screen(ux, uy.min(360.0)).max(0.0) / 6.0).clamp(0.0, 1.0) } else { 1.0 };
            let a = k * k * (3.0 - 2.0 * k) * inside * t.shade;
            for j in 0..3 {
                p.0[j] = (p.0[j] as f32 * (1.0 - a) + t.dark[2][j] as f32 * 0.6 * a) as u8;
            }
        }
    }

    /// The key's name and, for a key with a state, the lit line under it.
    fn name(&mut self, s: &str, state: Option<Rgb>, plain: Rgb) {
        self.at = (1.0, 258.0);
        let t = self.t;
        let c = t.tone(state.unwrap_or(plain));
        let (size, cy, max) = t.name;
        let size = self.fitting(s, size / t.text, max);
        self.text(s, size, UNITS / 2.0 - self.width(s, size) / 2.0, cy, c, t.glow);
        if state.is_some() {
            let (y, hw, hh) = t.lamp;
            self.rrect((UNITS / 2.0 - hw, y - hh, UNITS / 2.0 + hw, y + hh), hh, 26.0, |_| c);
        }
    }
}

fn rounded((x0, y0, x1, y1): Area, radius: f32) -> impl Fn(f32, f32) -> f32 {
    let (cx, cy, hw, hh) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
    move |x, y| {
        let (dx, dy) = ((x - cx).abs() - hw + radius, (y - cy).abs() - hh + radius);
        (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - radius
    }
}

/// Rows y0..y1 of a picture `n` wide, blurred (two passes of a running average each way).
fn blur(a: &[f32], n: usize, y0: usize, y1: usize) -> Vec<f32> {
    const R: usize = 4;
    let h = y1 - y0;
    let mut v = a[y0 * n..y1 * n].to_vec();
    let mut o = v.clone();
    let d = (2 * R + 1) as f32;
    for _ in 0..2 {
        for y in 0..h {
            for x in 0..n {
                o[y * n + x] = (x.saturating_sub(R)..=(x + R).min(n - 1)).map(|k| v[y * n + k]).sum::<f32>() / d;
            }
        }
        for y in 0..h {
            for x in 0..n {
                v[y * n + x] = (y.saturating_sub(R)..=(y + R).min(h - 1)).map(|k| o[k * n + x]).sum::<f32>() / d;
            }
        }
    }
    v
}

// ---------------------------------------------------------------- keys

/// A picture key in its state.
pub fn picture(style: &str, lit: &RgbaImage, icon: &str, look: Look) -> RgbaImage {
    let mut c = Canvas::new(lit, style);
    if matches!(look, Look::Unlit | Look::Dim) {
        // the picture dims, the frame and the name don't
        let (area, radius, to) = c.t.dim;
        let d = rounded(area, radius);
        for (x, y, p) in c.img.enumerate_pixels_mut() {
            let a = (0.5 - d((x as f32 + 0.5) / K, (y as f32 + 0.5) / K) * K).clamp(0.0, 1.0);
            for k in 0..3 {
                p.0[k] = (p.0[k] as f32 * (1.0 - a * (1.0 - to))) as u8;
            }
        }
    }
    let state = match look {
        Look::Lit | Look::Green => Some(GREEN),
        Look::Amber => Some(YELLOW),
        Look::Red | Look::Unlit => Some(RED),
        Look::Plain | Look::Dim => None,
    };
    c.shade(&label(icon));
    c.name(&label(icon), state, if look == Look::Dim { GREY } else { WHITE });
    c.done()
}

/// How many are left (countermeasures), top right on the picture.
pub fn count(style: &str, img: &RgbaImage, n: i64) -> RgbaImage {
    let mut c = Canvas::new(img, style);
    let t = c.t;
    c.at = t.area;
    let s = n.to_string();
    let w = c.width(&s, 120.0).max(60.0);
    c.rrect((510.0 - w - 32.0, 60.0, 512.0, 160.0), 22.0, 0.0, |_| [10, 13, 16]);
    let x = 511.0 - 16.0 - (w + c.width(&s, 120.0)) / 2.0;
    c.text(&s, 120.0, x, 110.0, t.tone(if n == 0 { RED } else { WHITE }), 0.0);
    c.done()
}

/// The game has no keyboard key for this: an amber tag across the top.
pub fn unbound(style: &str, img: &RgbaImage) -> RgbaImage {
    let mut c = Canvas::new(img, style);
    let y = c.t.tag;
    c.rrect((148.0, y - 30.0, 428.0, y + 30.0), 14.0, 0.0, |_| [10, 13, 16]);
    let yellow = c.t.tone(YELLOW);
    c.centred("UNBOUND", 60.0, y, 250.0, yellow);
    c.done()
}

/// An information key on the style's empty face.
pub fn draw(style: &str, blank: &RgbaImage, face: &Face) -> RgbaImage {
    let mut i = Canvas::new(blank, style);
    let t = i.t;
    let tone = |c: Rgb| t.tone(c);
    i.at = t.area;
    let mid = UNITS / 2.0;
    match face {
        Face::Empty => {}
        Face::Gauge { name: n, value, sub, frac, ring, state } if t.level == Level::Needle => {
            let frac = if frac.is_finite() { frac.clamp(0.0, 1.0) as f32 } else { 0.0 };
            let warn = state.filter(|s| *s != GREEN);
            let ((cx, cy), r) = ((mid, 246.0), 186.0);
            let angle = |f: f32| (135.0 + 270.0 * f).to_radians();
            let at = |a: f32, q: f32| (cx + q * a.cos(), cy + q * a.sin());
            // the dial: rim, dark face, and a lit band outside the scale up to the needle
            for (q, c) in [(r + 4.0, t.dark[1]), (r - 4.0, t.dark[2])] {
                i.rrect((cx - q, cy - q, cx + q, cy + q), q, 0.0, move |_| c);
            }
            i.arc((cx, cy), r - 16.0, 13.0, (135.0, 405.0), 0.0, t.dark[0]);
            if frac > 0.0 {
                i.arc((cx, cy), r - 16.0, 13.0, (135.0, 135.0 + 270.0 * frac.max(0.01)), 12.0, tone(*ring));
            }
            for k in 0..=20 {
                let (a, big) = (angle(k as f32 / 20.0), k % 5 == 0);
                let end = k == 0 || k == 20; // short: the value sits between them
                i.line(at(a, r - 30.0), at(a, r - if end { 40.0 } else if big { 62.0 } else { 44.0 }), if big { 9.0 } else { 5.0 }, if big { t.white } else { t.grey });
            }
            // the value in the gap under the hub, its unit beside it or the longer text below
            let (colour, small) = (tone(warn.unwrap_or(WHITE)), tone(warn.unwrap_or(GREY)));
            let unit = if sub.chars().count() <= 2 { sub.as_str() } else { "" };
            let uw = if unit.is_empty() { 0.0 } else { i.width(unit, 66.0) + 5.0 };
            let size = i.fitting(value, if unit.is_empty() { 124.0 } else { 142.0 }, 192.0 - uw);
            let w = i.width(value, size);
            let (x, y) = (mid - (w + uw) / 2.0, if unit.is_empty() { 328.0 } else { 356.0 });
            i.text(value, size, x, y, colour, 0.0);
            if unit.is_empty() {
                i.centred(sub, 58.0, 388.0, 150.0, small);
            } else {
                i.text(unit, 66.0, x + w + 5.0, y + size * 0.12, small, 0.0);
            }
            // needle, its shadow and its counterweight, then the hub
            let a = angle(frac);
            let (tail, tip) = (at(a, -34.0), at(a, r - 36.0));
            i.needle((tail.0 + 6.0, tail.1 + 8.0), (tip.0 + 6.0, tip.1 + 8.0), (25.0, 7.0), [6, 8, 10]);
            i.needle(tail, tip, (24.0, 6.0), if warn.is_some() { colour } else { [255, 138, 40] });
            for (q, c) in [(30.0, [6, 8, 10]), (27.0, t.dark[4]), (21.0, t.dark[1])] {
                i.rrect((cx - q, cy - q, cx + q, cy + q), q, 0.0, move |_| c);
            }
            i.name(n, *state, WHITE);
        }
        Face::Gauge { name: n, value, sub, frac, ring, state } if t.level != Level::Ring => {
            let frac = if frac.is_finite() { frac.clamp(0.0, 1.0) as f32 } else { 0.0 };
            let warn = state.filter(|s| *s != GREEN);
            let (colour, small) = (tone(warn.unwrap_or(WHITE)), tone(warn.unwrap_or(GREY)));
            // a unit goes beside the value; anything longer (time left, frame time) on its own line
            let unit = if sub.chars().count() <= 2 { sub.as_str() } else { "" };
            let (cy, y0, y1) = if unit.is_empty() { (138.0, 232.0, 306.0) } else { (168.0, 290.0, 374.0) };
            let uw = if unit.is_empty() { 0.0 } else { i.width(unit, 108.0) + 10.0 };
            let size = i.fitting(value, 236.0, 440.0 - uw);
            let w = i.width(value, size);
            let x = mid - (w + uw) / 2.0;
            i.text(value, size, x, cy, colour, 0.0);
            if unit.is_empty() {
                i.centred(sub, 84.0, 372.0, 440.0, small);
            } else {
                i.text(unit, 108.0, x + w + 10.0, cy + size * 0.14, small, 0.0);
            }
            let (x0, x1, c) = (66.0, 510.0, tone(*ring));
            if t.level == Level::Blocks {
                const N: usize = 10;
                let step = (x1 - x0 + 10.0) / N as f32;
                // at least one while there's anything left, all of them only when it's full
                let on = match frac {
                    f if f <= 0.0 => 0,
                    f if f >= 0.98 => N,
                    f => ((f * N as f32).round() as usize).clamp(1, N - 1),
                };
                for k in 0..N {
                    let b = (x0 + k as f32 * step, y0, x0 + k as f32 * step + step - 10.0, y1);
                    if k < on {
                        i.rrect(b, 5.0, 16.0, |_| c);
                    } else {
                        i.rrect(b, 5.0, 0.0, |_| t.dark[0]);
                    }
                }
            } else {
                // the slot: a bright lower lip, a dark bed, the level lit along it, marks at the quarters
                i.rrect((x0 - 4.0, y0 - 4.0, x1 + 4.0, y1 + 6.0), 16.0, 0.0, |_| t.dark[1]);
                i.rrect((x0, y0, x1, y1), 13.0, 0.0, |_| t.dark[0]);
                if frac > 0.0 {
                    let (top, bottom) = (i.p(0.0, y0).1, i.p(0.0, y1).1);
                    let shade = move |y: f32| {
                        let k = 1.12 - 0.50 * ((y - top) / (bottom - top)).clamp(0.0, 1.0);
                        c.map(|v| (v as f32 * k).min(255.0) as u8)
                    };
                    i.rrect((x0 + 6.0, y0 + 6.0, x0 + 6.0 + (x1 - x0 - 12.0) * frac.max(0.05), y1 - 6.0), 9.0, 14.0, shade);
                }
                for k in 1..4 {
                    let x = x0 + (x1 - x0) * k as f32 / 4.0;
                    i.line((x, y1 - 26.0), (x, y1 - 4.0), 5.0, t.dark[1]);
                }
            }
            i.name(n, *state, WHITE);
        }
        Face::Gauge { name: n, value, sub, frac, ring, state } => {
            let (c, r) = ((mid, 258.0), 172.0);
            let frac = if frac.is_finite() { frac.clamp(0.0, 1.0) as f32 } else { 0.0 };
            i.arc(c, r, 32.0, (135.0, 405.0), 0.0, t.dark[0]);
            for k in 0..=10 {
                let a = (135.0 + 27.0 * k as f32).to_radians();
                let (q, e) = (r - 30.0, r - if k % 5 == 0 { 50.0 } else { 40.0 });
                i.line((c.0 + q * a.cos(), c.1 + q * a.sin()), (c.0 + e * a.cos(), c.1 + e * a.sin()), 5.0, t.grey);
            }
            if frac > 0.0 {
                i.arc(c, r, 32.0, (135.0, 135.0 + 270.0 * frac.max(0.01)), 26.0, tone(*ring));
            }
            let warn = state.filter(|s| *s != GREEN);
            i.centred(value, 190.0, 252.0, 226.0, tone(warn.unwrap_or(WHITE)));
            i.centred(sub, 72.0, 366.0, 196.0, tone(warn.unwrap_or(GREY)));
            i.name(n, *state, WHITE);
        }
        Face::Tile { name: n, word, lit, quiet } => {
            let r = (64.0, 74.0, 512.0, 418.0);
            match lit.map(tone) {
                Some(c) => {
                    // a lit lens: brighter towards the top, a highlight band, dark lettering
                    let shade = |k: f32| [0, 1, 2].map(|j| (c[j] as f32 * k).min(255.0) as u8);
                    let (top, bottom) = (i.p(0.0, r.1).1, i.p(0.0, r.3).1);
                    i.rrect(r, 30.0, 58.0, |y| shade(1.05 - 0.42 * ((y - top) / (bottom - top)).clamp(0.0, 1.0)));
                    i.rrect((80.0, 90.0, 496.0, 168.0), 20.0, 0.0, |_| [0, 1, 2].map(|j| (c[j] as f32 * 1.1 + 18.0).min(255.0) as u8));
                    i.centred(word, 220.0, 254.0, 392.0, INK);
                }
                None => {
                    i.rrect(r, 30.0, 0.0, |_| t.dark[1]);
                    i.rrect((70.0, 80.0, 506.0, 412.0), 25.0, 0.0, |_| t.dark[2]);
                    i.rrect((80.0, 90.0, 496.0, 168.0), 20.0, 0.0, |_| t.dark[3]);
                    i.centred(word, 220.0, 254.0, 392.0, quiet.map(tone).unwrap_or(t.dark[4]));
                }
            }
            i.name(n, lit.or(*quiet), GREY);
        }
        Face::Readout { name: n, big, unit, sub, sub_col, graph, bar, state } => {
            let extra = !graph.is_empty() || bar.is_some();
            let warn = state.filter(|s| *s != GREEN && extra);
            let no_data = big == "—";
            let colour = tone(warn.unwrap_or(if no_data { GREY } else { WHITE }));
            let (cy, max) = (if extra && !sub.is_empty() { 160.0 } else if extra || !sub.is_empty() { 196.0 } else { 242.0 }, 456.0);
            let size = if unit.is_empty() && big.chars().any(|c| c.is_alphabetic()) { 170.0 } else { 236.0 };
            let uw = if unit.is_empty() { 0.0 } else { i.width(unit, 104.0) + 10.0 };
            let one = i.fitting(big, size, max - uw);
            match big.split_once(' ').filter(|_| one < 104.0) {
                // a long name reads better on two lines than small on one
                Some((a, b)) => {
                    let s = i.fitting(a, 124.0, max).min(i.fitting(b, 124.0, max));
                    i.centred(a, s, cy - 54.0, max, colour);
                    i.centred(b, s, cy + 48.0, max, colour);
                }
                None => {
                    let w = i.width(big, one);
                    let x = mid - (w + uw) / 2.0;
                    i.text(big, one, x, cy, colour, 0.0);
                    if !unit.is_empty() {
                        i.text(unit, 104.0, x + w + 10.0, cy + one * 0.14, t.grey, 0.0);
                    }
                }
            }
            if !sub.is_empty() {
                i.centred(sub, 82.0, if extra { 280.0 } else { 350.0 }, max, tone(sub_col.unwrap_or(GREY)));
            }
            if graph.len() > 1 {
                let c = tone(state.unwrap_or(BLUE));
                let at = |k: usize| (80.0 + 416.0 * k as f32 / (graph.len() - 1) as f32, 412.0 - 84.0 * graph[k].clamp(0.0, 1.0));
                for k in 1..graph.len() {
                    i.line(at(k - 1), at(k), 7.0, c);
                }
            }
            if let Some((x, c)) = bar {
                i.rrect((78.0, 356.0, 498.0, 388.0), 16.0, 0.0, |_| t.dark[0]);
                if *x > 0.0 {
                    let c = tone(*c);
                    i.rrect((78.0, 356.0, 78.0 + 420.0 * (*x as f32).clamp(0.08, 1.0), 388.0), 16.0, 18.0, |_| c);
                }
            }
            i.name(n, *state, if no_data { GREY } else { WHITE });
        }
    }
    i.done()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(&str, &str); 5] = [("mfd", "mfd"), ("steel", "mfd_steel"), ("hud", "mfd_hud"), ("crt", "mfd_crt"), ("modern", "mfd_modern")];

    fn load(folder: &str, name: &str) -> RgbaImage {
        image::open(format!("{}/data/{folder}/{name}.webp", env!("CARGO_MANIFEST_DIR"))).unwrap().to_rgba8()
    }

    /// How many pixels where the name is are close to a colour.
    fn near(img: &RgbaImage, c: Rgb) -> usize {
        (104..134).flat_map(|y| (14..130).map(move |x| (x, y))).filter(|&(x, y)| (0..3).all(|k| (img.get_pixel(x, y).0[k] as i32 - c[k] as i32).abs() < 60)).count()
    }

    #[test]
    fn names_take_the_colour_of_the_state_in_every_style() {
        for (st, folder) in ALL {
            let (pic, t) = (load(folder, "lights"), theme(st));
            for (look, c) in [(Look::Lit, GREEN), (Look::Amber, YELLOW), (Look::Red, RED), (Look::Unlit, RED), (Look::Plain, WHITE), (Look::Dim, GREY)] {
                let k = picture(st, &pic, "lights", look);
                assert_eq!(k.dimensions(), (144, 144));
                assert!(near(&k, t.tone(c)) > 60, "{st} {look:?}: {}", near(&k, t.tone(c)));
                if look == Look::Plain {
                    assert_eq!(near(&k, t.tone(RED)), 0, "{st}: a press-only key shows no state");
                }
            }
            // off and "no data" dim the picture; a state that isn't off doesn't
            let light = |l| picture(st, &pic, "lights", l).get_pixel(72, 50).0.iter().map(|v| *v as u32).sum::<u32>();
            assert!(light(Look::Unlit) < light(Look::Lit) && light(Look::Red) == light(Look::Lit), "{st}");
        }
    }

    fn luminance(c: Rgb) -> f32 {
        let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }

    /// Contrast (as WCAG counts it) of a colour with the brightest twentieth of what's behind the name.
    fn contrast(c: &Canvas, name: &str, ink: Rgb) -> f32 {
        let (size, cy, max) = c.t.name;
        let half = c.width(name, c.fitting(name, size / c.t.text, max)) / 2.0;
        let mut l: Vec<f32> = c.img.enumerate_pixels().filter(|(x, y, _)| (*x as f32 / K - UNITS / 2.0).abs() < half && (*y as f32 / K - cy).abs() < size * 0.36)
            .map(|(_, _, p)| luminance([p.0[0], p.0[1], p.0[2]])).collect();
        l.sort_by(f32::total_cmp);
        (luminance(ink) + 0.05) / (l[l.len() * 95 / 100] + 0.05)
    }

    /// Every name has to stand out from its picture, in every style and every state.
    #[test]
    fn names_stand_out_from_their_pictures() {
        for (st, folder) in ALL {
            let t = theme(st);
            for icon in crate::opendeck::all_icons() {
                let (name, mut c) = (label(&icon), Canvas::new(&load(folder, &icon), st));
                c.shade(&name);
                for s in [GREEN, YELLOW, RED, WHITE, GREY] {
                    let k = contrast(&c, &name, t.tone(s));
                    assert!(k >= 4.5, "{st}: {name} in {:?}: {k:.1}", t.tone(s));
                }
            }
            let blank = Canvas::new(&load(folder, "_blank"), st);
            assert!(contrast(&blank, "ARMISTICE", t.grey) >= 4.5, "{st}: the small print");
        }
    }

    /// cargo test --release -- --ignored --nocapture contrast_of_every_name
    #[test]
    #[ignore]
    fn contrast_of_every_name() {
        for (st, folder) in ALL {
            let t = theme(st);
            let mut all: Vec<(f32, String, &str)> = vec![];
            for icon in crate::opendeck::all_icons() {
                let (name, mut c) = (label(&icon), Canvas::new(&load(folder, &icon), st));
                c.shade(&name);
                for (s, w) in [(GREEN, "green"), (YELLOW, "yellow"), (RED, "red"), (WHITE, "plain"), (GREY, "no data")] {
                    all.push((contrast(&c, &name, t.tone(s)), name.clone(), w));
                }
            }
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            println!("== {st}: {} of {} under 4.5", all.iter().filter(|a| a.0 < 4.5).count(), all.len());
            for w in ["green", "yellow", "red", "plain", "no data"] {
                let v: Vec<_> = all.iter().filter(|a| a.2 == w).collect();
                println!("  {w:8} under 4.5: {:3}   lowest: {}", v.iter().filter(|a| a.0 < 4.5).count(), v.iter().take(6).map(|a| format!("{} {:.1}", a.1, a.0)).collect::<Vec<_>>().join(", "));
            }
            let blank = Canvas::new(&load(folder, "_blank"), st);
            println!("  small print {:.1}, unlit tile word {:.1}", contrast(&blank, "ARMISTICE", t.grey), (luminance(t.dark[4]) + 0.05) / (luminance(t.dark[2]) + 0.05));
        }
    }

    /// Every ship and on-foot function has its picture in every style, and a name each font can write.
    #[test]
    fn every_function_has_a_picture_and_a_name() {
        let labels: Vec<(&str, &str)> = include_str!("../data/mfd_modern/labels.tsv").lines().filter_map(|l| l.split_once('\t')).collect();
        for icon in crate::opendeck::all_icons() {
            for (_, folder) in ALL {
                assert!(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data").join(folder).join(format!("{icon}.webp")).exists(), "{icon}: no picture in {folder}");
            }
            assert!(labels.iter().any(|(k, _)| *k == icon), "{icon}: no name");
        }
        for f in fonts() {
            for c in labels.iter().flat_map(|(_, l)| l.chars()).chain("0123456789.,%°·—−~+/…".chars()) {
                assert_ne!(f.glyph_id(c).0, 0, "{c}");
            }
        }
    }

    /// cargo test --release -- --ignored --nocapture drawing_speed
    #[test]
    #[ignore]
    fn drawing_speed() {
        for (st, folder) in ALL {
            let blank = load(folder, "_blank");
            let t = std::time::Instant::now();
            for k in 0..100 {
                let f = Face::Gauge { name: "HYDROGEN".into(), value: k.to_string(), sub: "~22 min".into(), frac: k as f64 / 100.0, ring: BLUE, state: Some(GREEN) };
                std::hint::black_box(draw(st, &blank, &f));
            }
            println!("{st}: a gauge takes {:.2} ms", t.elapsed().as_secs_f64() * 10.0);
        }
    }

    #[test]
    fn faces_draw_whatever_they_are_given() {
        for (st, folder) in ALL {
            let blank = load(folder, "_blank");
            let g = |frac: f64| Face::Gauge { name: "HEALTH".into(), value: "82".into(), sub: "%".into(), frac, ring: BLUE, state: Some(GREEN) };
            for frac in [0.0, 0.5, 1.0, 7.0, -1.0, f64::NAN] {
                assert_eq!(draw(st, &blank, &g(frac)).dimensions(), (144, 144));
            }
            assert_ne!(draw(st, &blank, &g(1.0)), draw(st, &blank, &g(0.3)));
            for big in ["", "Daymar", "Everus Harbor Space Station With A Long Name", "1,234,567,890", "日本"] {
                let r = Face::Readout { name: "LOCATION".into(), big: big.into(), unit: "ms".into(), sub: "x".repeat(60), sub_col: None, graph: vec![0.2, f32::NAN, 9.0], bar: Some((f64::NAN, BLUE)), state: None };
                assert_eq!(draw(st, &blank, &r).dimensions(), (144, 144));
            }
            let tile = |lit, quiet| draw(st, &blank, &Face::Tile { name: "THREAT".into(), word: "CALM".into(), lit, quiet }).get_pixel(34, 82).0[1];
            assert!(tile(Some(GREEN), None) > 110 && tile(None, Some(GREEN)) < 60, "{st}: calm stays dark");
        }
    }
}
