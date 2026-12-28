//! Reads a refinery terminal from a screenshot: the order panel's ores, amounts, qualities, method,
//! cost and time. Nothing is sent anywhere and nothing is read off the screen by itself: it works on
//! the pictures the user gives it, or the one it takes of the game's window at their click (Refinery
//! page, "Read a screenshot" and "Read the terminal"; capture.rs).
//!
//! How: ocrs (a small neural text reader, in Rust) reads the whole picture once. The terminal's fixed
//! labels (WORK ORDER, QUALITY, TIME REMAINING...) are matched to their places on a flat panel, which
//! gives the panel's position and tilt. The panel is straightened to W x H, read again and fitted
//! again. On the flat panel every column has a fixed place, so each value is found by its ink and read
//! alone. The refinery's own rules (refinery_calc.rs) then check the figures against each other;
//! what doesn't add up is marked for the user to look at.
//!
//! The two models (12 MB, by the author of ocrs) are downloaded when first asked for, and used only
//! if they're exactly the files named here.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::RgbImage;
use ocrs::{ImageSource, OcrEngine, OcrEngineParams, TextItem};
use rten_imageproc::{Rect, RotatedRect};

use crate::refinery_calc as rc;

/// The straightened panel.
const W: f64 = 1000.0;
const H: f64 = 1900.0;

// ---------------------------------------------------------------- the models

struct ModelFile {
    name: &'static str,
    url: &'static str,
    sha256: &'static str,
    size: u64,
}
const DETECT: ModelFile = ModelFile {
    name: "text-detection.onnx",
    url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx",
    sha256: "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
    size: 2_499_479,
};
const RECOGNISE: ModelFile = ModelFile {
    name: "text-recognition.onnx",
    url: "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx",
    sha256: "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
    size: 9_713_177,
};

fn models_folder() -> PathBuf {
    crate::dirs::data().join("text-reader")
}

/// Are the models here already?
pub fn ready() -> bool {
    [DETECT, RECOGNISE].iter().all(|m| std::fs::metadata(models_folder().join(m.name)).is_ok_and(|f| f.len() == m.size))
}

fn sha256(b: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, b).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn get_models(folder: &Path) -> Result<(), String> {
    for m in [DETECT, RECOGNISE] {
        let file = folder.join(m.name);
        if std::fs::metadata(&file).is_ok_and(|f| f.len() == m.size) {
            continue;
        }
        let r = ureq::get(m.url).set("User-Agent", "star-panel").timeout(Duration::from_secs(300)).call().map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("The text reader's site answered {code}. Try again later."),
            ureq::Error::Transport(_) => "Couldn't reach the text reader's site. Check your connection and try again.".to_string(),
        })?;
        let mut b = Vec::new();
        r.into_reader().take(m.size + 1).read_to_end(&mut b).map_err(|_| "The text reader's download broke off. Try again.".to_string())?;
        if (b.len() as u64) < m.size {
            return Err("The text reader's download broke off. Try again.".into());
        }
        if sha256(&b) != m.sha256 {
            return Err("The text reader's file isn't the expected one, so it wasn't used.".into());
        }
        crate::dirs::save(&file, &b).map_err(|e| format!("Couldn't save the text reader: {e}"))?;
    }
    Ok(())
}

// ---------------------------------------------------------------- what was read

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// an order being set up
    Setup,
    /// an order the refinery is working on
    Processing,
    /// one that's done and waits to be collected
    Completed,
}

/// One line of the order. Amounts in cSCU, as the terminal shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// the ore's data id; None = a name that isn't known
    pub ore: Option<String>,
    pub name: String,
    pub inert: bool,
    pub quality: Option<u32>,
    /// what goes in (setup only)
    pub amount: Option<u32>,
    pub yields: Option<u32>,
    /// the Refine switch (setup only)
    pub refine: bool,
    /// something about this line doesn't add up, or was read differently each time
    pub doubt: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub kind: Kind,
    pub station: Option<String>, // data id
    pub method: Option<String>,  // data id
    pub usage: Option<u32>,      // %
    pub rows: Vec<Row>,
    pub cost: Option<f64>,
    pub seconds: Option<u64>,
    /// what to look at, in words
    pub notes: Vec<String>,
    /// when the picture was taken (its file's time)
    pub taken: u64,
    /// the terminal's own total, in cSCU: what's to be refined (setup), what came out (completed)
    total: Option<u32>,
}

// ---------------------------------------------------------------- geometry

type M3 = [f64; 9];
type P2 = (f64, f64);

fn map(h: &M3, (x, y): P2) -> P2 {
    let w = h[6] * x + h[7] * y + h[8];
    ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w)
}

fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|k| (0..3).map(|j| a[k / 3 * 3 + j] * b[j * 3 + k % 3]).sum())
}

fn invert(m: &M3) -> Option<M3> {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
    let r = [c(4, 5, 7, 8), -c(1, 2, 7, 8), c(1, 2, 4, 5), -c(3, 5, 6, 8), c(0, 2, 6, 8), -c(0, 2, 3, 5), c(3, 4, 6, 7), -c(0, 1, 6, 7), c(0, 1, 3, 4)];
    let det = m[0] * r[0] + m[1] * r[3] + m[2] * r[6];
    (det.abs() > 1e-15 && det.is_finite()).then(|| r.map(|v| v / det))
}

/// The projection that takes each pair's first point to its second, by least squares (4 or more).
fn solve(pairs: &[(P2, P2)]) -> Option<M3> {
    const S: f64 = 1000.0; // keeps the numbers near 1
    let mut a = [[0.0f64; 9]; 8];
    for ((x, y), (u, v)) in pairs {
        let (x, y, u, v) = (x / S, y / S, u / S, v / S);
        for row in [[x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u], [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v]] {
            for i in 0..8 {
                for j in 0..9 {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
    }
    for i in 0..8 {
        let p = (i..8).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-13 {
            return None;
        }
        let pivot = a[i];
        for (r, row) in a.iter_mut().enumerate() {
            if r != i {
                let f = row[i] / pivot[i];
                for j in i..9 {
                    row[j] -= f * pivot[j];
                }
            }
        }
    }
    let h: [f64; 8] = std::array::from_fn(|i| a[i][8] / a[i][i]);
    Some([h[0], h[1], h[2] * S, h[3], h[4], h[5] * S, h[6] / S, h[7] / S, 1.0])
}

/// The panel's corners in the picture, if they make a believable panel: four-sided, upright, seen
/// from the front, taller than wide.
fn corners(h: &M3) -> Option<[P2; 4]> {
    let inv = invert(h)?;
    let c = [(0.0, 0.0), (W, 0.0), (W, H), (0.0, H)].map(|p| map(&inv, p));
    if c.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
        return None;
    }
    let e: [P2; 4] = std::array::from_fn(|k| (c[(k + 1) % 4].0 - c[k].0, c[(k + 1) % 4].1 - c[k].1));
    if (0..4).any(|k| e[k].0 * e[(k + 1) % 4].1 - e[k].1 * e[(k + 1) % 4].0 <= 0.0) {
        return None;
    }
    let l = e.map(|(x, y)| x.hypot(y));
    let near = |a: f64, b: f64| a.max(b) <= 1.6 * a.min(b);
    let shape = (l[1] + l[3]) / (l[0] + l[2]);
    let ok = e[0].0 > 0.0 && e[1].1 > 0.0 && e[0].1.abs() <= 0.7 * e[0].0 && near(l[0], l[2]) && near(l[1], l[3]) && (1.1..4.5).contains(&shape) && l[0] >= 100.0;
    ok.then_some(c)
}

/// A part of the flat panel's plane (x, y, width, height), straightened out of the picture.
fn flatten(img: &RgbImage, h: &M3, (x0, y0, w, ht): (f64, f64, u32, u32)) -> Option<RgbImage> {
    let inv = invert(h)?;
    let (iw, ih) = (img.width() as i64, img.height() as i64);
    let raw = img.as_raw();
    let at = |x: i64, y: i64, c: usize| raw[((y.clamp(0, ih - 1) * iw + x.clamp(0, iw - 1)) * 3) as usize + c] as f64;
    let cubic = |t: f64| [((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t];
    Some(RgbImage::from_fn(w, ht, |px, py| {
        let (x, y) = map(&inv, (x0 + px as f64 + 0.5, y0 + py as f64 + 0.5));
        let (x, y) = (x - 0.5, y - 0.5);
        if !(x > -2.0 && y > -2.0 && x < iw as f64 + 1.0 && y < ih as f64 + 1.0) {
            return image::Rgb([0, 0, 0]);
        }
        let (fx, fy) = (x.floor(), y.floor());
        let (wx, wy) = (cubic(x - fx), cubic(y - fy));
        image::Rgb(std::array::from_fn(|c| {
            let mut s = 0.0;
            for (j, wj) in wy.iter().enumerate() {
                for (i, wi) in wx.iter().enumerate() {
                    s += wi * wj * at(fx as i64 + i as i64 - 1, fy as i64 + j as i64 - 1, c);
                }
            }
            s.clamp(0.0, 255.0).round() as u8
        }))
    }))
}

// ---------------------------------------------------------------- finding the panel

type Labels = &'static [(&'static str, f64, f64)];
/// Where each fixed label's middle sits on the flat panel.
const SETUP: Labels = &[
    ("SETUP", 858.0, 53.0), ("WORK", 67.0, 131.0), ("ORDER", 170.0, 131.0), ("RAW", 99.0, 201.0), ("MATERIALS", 221.0, 200.0), ("MANIFEST", 222.0, 281.0),
    ("REFINE", 677.0, 279.0), ("PROCESSING", 157.0, 451.0), ("SELECTION", 344.0, 452.0), ("YIELD", 478.0, 452.0), ("AND", 557.0, 452.0), ("COSTS", 644.0, 452.0),
    ("MATERIALS", 104.0, 782.0), ("SELECTED", 273.0, 782.0), ("QUALITY", 505.0, 782.0), ("QTY", 637.0, 782.0), ("YIELD", 769.0, 781.0), ("REFINE", 899.0, 782.0),
    ("TOTAL", 80.0, 1528.0), ("COST", 195.0, 1528.0), ("PROCESSING", 156.0, 1616.0), ("PROCESSING", 139.0, 1679.0), ("TIME", 306.0, 1679.0), ("CANCEL", 253.0, 1826.0),
];
const PROCESSING: Labels = &[
    ("PROCESSING", 746.0, 52.0), ("WORK", 66.0, 131.0), ("ORDER", 171.0, 130.0), ("DETAILS", 124.0, 192.0), ("MATERIALS", 107.0, 259.0), ("YIELDED", 259.0, 261.0),
    ("CSCU", 379.0, 260.0), ("QUALITY", 546.0, 259.0), ("YIELD", 671.0, 259.0), ("DONE", 914.0, 260.0), ("YIELD", 70.0, 1195.0), ("CSCU", 908.0, 1194.0),
    ("PROCESSING", 156.0, 1332.0), ("TIME", 64.0, 1412.0), ("REMAINING", 214.0, 1412.0), ("SELECT", 96.0, 1676.0), ("STORAGE", 212.0, 1677.0), ("OPTION", 326.0, 1676.0),
    ("STOP", 639.0, 1825.0), ("COLLECT", 811.0, 1825.0),
];

const COMPLETED: Labels = &[
    ("COMPLETED", 763.0, 52.0), ("WORK", 66.0, 131.0), ("ORDER", 171.0, 130.0), ("DETAILS", 124.0, 192.0), ("MATERIALS", 107.0, 259.0), ("YIELDED", 259.0, 261.0),
    ("CSCU", 379.0, 260.0), ("QUALITY", 640.0, 259.0), ("YIELD", 825.0, 259.0), ("YIELD", 70.0, 1195.0), ("CSCU", 908.0, 1194.0), ("RESULTS", 127.0, 1331.0),
    ("WORK", 249.0, 1421.0), ("ORDER", 439.0, 1421.0), ("COMPLETE", 686.0, 1421.0), ("SELECT", 96.0, 1676.0), ("STORAGE", 212.0, 1677.0), ("OPTION", 326.0, 1676.0),
    ("COLLECT", 739.0, 1833.0),
];

const PANELS: [(Kind, Labels); 3] = [(Kind::Setup, SETUP), (Kind::Processing, PROCESSING), (Kind::Completed, COMPLETED)];
const NONE: &str = "No refinery order panel found in this picture. The whole SETUP, PROCESSING or COMPLETED panel has to be in view, not too small.";

/// Letters and digits only, with the ones the reader mixes up made the same.
fn plain(s: &str) -> String {
    s.to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c {
            '0' | 'Q' => 'O',
            '1' | 'L' => 'I',
            '5' => 'S',
            c => c,
        })
        .collect()
}

/// How alike two words are, 0 to 1.
fn alike(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let v = (last + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            last = std::mem::replace(&mut row[j + 1], v);
        }
    }
    1.0 - row[b.len()] as f64 / a.len().max(b.len()).max(1) as f64
}

fn pairs(words: &[(String, P2)], labels: Labels, near: Option<f64>) -> Vec<(P2, P2)> {
    let mut out = Vec::new();
    for (t, p) in words.iter().filter(|w| w.0.len() >= 3) {
        for &(l, u, v) in labels {
            let l = plain(l);
            let need = if l.len() <= 4 { 0.99 } else { 0.7 };
            if near.is_none_or(|n| (p.0 - u).hypot(p.1 - v) < n) && alike(t, &l) >= need {
                out.push((*p, (u, v)));
            }
        }
    }
    out
}

/// How many different labels these pairs cover.
fn covered(p: &[(P2, P2)]) -> usize {
    let mut l: Vec<(i64, i64)> = p.iter().map(|q| (q.1.0 as i64, q.1.1 as i64)).collect();
    l.sort_unstable();
    l.dedup();
    l.len()
}

/// The projection most of the pairs agree on (the others are the same words elsewhere on the
/// terminal), and how many labels that is.
fn fit(p: &[(P2, P2)], tol: f64, tries: usize) -> Option<(M3, usize)> {
    if covered(p) < 4 {
        return None;
    }
    let off = |h: &M3, q: &(P2, P2)| {
        let m = map(h, q.0);
        (m.0 - q.1.0).hypot(m.1 - q.1.1)
    };
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % n
    };
    let mut best: Option<(f64, Vec<(P2, P2)>)> = None;
    for _ in 0..tries {
        let four: Vec<(P2, P2)> = (0..4).map(|_| p[next(p.len())]).collect();
        if covered(&four) < 4 {
            continue;
        }
        let Some(h) = solve(&four).filter(|h| corners(h).is_some()) else { continue };
        let ok: Vec<(P2, P2)> = p.iter().filter(|q| off(&h, q) < tol).copied().collect();
        let mean = ok.iter().map(|q| off(&h, q)).sum::<f64>() / ok.len().max(1) as f64;
        let score = covered(&ok) as f64 - mean / tol;
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, ok));
        }
    }
    let mut ok = best?.1;
    let mut found = None;
    for _ in 0..3 {
        let Some(h) = solve(&ok).filter(|h| corners(h).is_some()) else { break };
        found = Some((h, covered(&ok)));
        ok = p.iter().filter(|q| off(&h, q) < tol).copied().collect();
    }
    found
}

/// How far from a panel (whose place is `h`) another of these labels is, on the same screen, and how many
/// of them are there.
fn moved(words: &[(String, P2)], labels: Labels, h: &M3) -> Option<(P2, usize)> {
    let flat: Vec<(String, P2)> = words.iter().map(|(t, p)| (t.clone(), map(h, *p))).filter(|w| w.1.0.is_finite() && w.1.1.is_finite()).collect();
    let by: Vec<(P2, P2)> = pairs(&flat, labels, None).into_iter().map(|(p, l)| ((p.0 - l.0, p.1 - l.1), l)).filter(|(d, _)| d.0.abs() > 0.8 * W || d.1.abs() > 0.8 * H).collect();
    by.iter()
        .map(|(c, _)| {
            let with: Vec<(P2, P2)> = by.iter().filter(|(d, _)| (d.0 - c.0).hypot(d.1 - c.1) < 60.0).copied().collect();
            let n = with.len() as f64;
            ((with.iter().map(|w| w.0.0).sum::<f64>() / n, with.iter().map(|w| w.0.1).sum::<f64>() / n), covered(&with))
        })
        .max_by_key(|m| m.1)
}

struct Reader {
    any: OcrEngine,
    number: OcrEngine,
    time: OcrEngine,
}

impl Reader {
    fn load(folder: &Path) -> Result<Self, String> {
        let bad = |e: String| format!("The text reader didn't load: {e}");
        let model = |m: &ModelFile| rten::Model::load_file(folder.join(m.name)).map_err(|e| bad(e.to_string()));
        let engine = |detect: bool, chars: Option<&str>| -> Result<OcrEngine, String> {
            let p = OcrEngineParams {
                detection_model: if detect { Some(model(&DETECT)?) } else { None },
                recognition_model: Some(model(&RECOGNISE)?),
                allowed_chars: chars.map(String::from),
                ..Default::default()
            };
            OcrEngine::new(p).map_err(|e| bad(e.to_string()))
        };
        Ok(Reader { any: engine(true, None)?, number: engine(false, Some("0123456789.,"))?, time: engine(false, Some("0123456789dhms "))? })
    }

    /// Every word in the picture and its middle.
    fn words(&self, img: &RgbImage) -> Result<Vec<(String, P2)>, String> {
        let e = |e: ocrs::OcrError| e.to_string();
        let src = ImageSource::from_bytes(img.as_raw(), img.dimensions()).map_err(|e| e.to_string())?;
        let input = self.any.prepare_input(src).map_err(e)?;
        let words = self.any.detect_words(&input).map_err(e)?;
        let lines = self.any.find_text_lines(&input, &words);
        let mut out = Vec::new();
        for l in self.any.recognize_text(&input, &lines).map_err(e)?.into_iter().flatten() {
            for w in l.words() {
                let c = w.rotated_rect().center();
                out.push((plain(&w.to_string()), (c.x as f64, c.y as f64)));
            }
        }
        Ok(out)
    }

    /// The text in each box, with a little room around it.
    fn boxes(engine: &OcrEngine, img: &RgbImage, boxes: &[Ink], pad: i32) -> Result<Vec<String>, String> {
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        let src = ImageSource::from_bytes(img.as_raw(), img.dimensions()).map_err(|e| e.to_string())?;
        let input = engine.prepare_input(src).map_err(|e| e.to_string())?;
        let lines: Vec<Vec<RotatedRect>> = boxes
            .iter()
            .map(|b| {
                let r = Rect::from_tlbr((b.y0 - pad).max(0), (b.x0 - 2 * pad).max(0), (b.y1 + pad).min(img.height() as i32), (b.x1 + 2 * pad).min(img.width() as i32));
                vec![RotatedRect::from_rect(r.to_f32())]
            })
            .collect();
        Ok(engine.recognize_text(&input, &lines).map_err(|e| e.to_string())?.into_iter().map(|l| l.map(|l| l.to_string().trim().to_string()).unwrap_or_default()).collect())
    }

    /// The panels in a picture, the clearest first, and how many more there are that can't be read.
    fn find(&self, img: &RgbImage) -> Result<(Vec<(Kind, M3)>, usize), String> {
        let words = self.words(img)?;
        let mut best: Option<(f64, (Kind, Labels), M3, usize)> = None;
        for (kind, labels) in PANELS {
            if let Some((h, n)) = fit(&pairs(&words, labels, None), 25.0, 12_000) {
                let share = n as f64 / labels.len() as f64;
                if best.as_ref().is_none_or(|b| share > b.0) {
                    best = Some((share, (kind, labels), h, n));
                }
            }
        }
        let (_, panel, h, _) = best.filter(|b| b.3 >= 6).ok_or(NONE)?;
        let mut found = vec![self.settle(img, panel, h, 60.0)?];
        // the terminal's other orders are on the same screen, moved along: look for the labels there
        let mut lost: Vec<M3> = Vec::new();
        for _ in 0..12 {
            let taken = |p: P2| {
                found.iter().map(|f| &f.1).chain(&lost).any(|h| {
                    let q = map(h, p);
                    q.0 > -20.0 && q.0 < W + 20.0 && q.1 > -20.0 && q.1 < H + 20.0
                })
            };
            let free: Vec<(String, P2)> = words.iter().filter(|w| !taken(w.1)).cloned().collect();
            let next = found
                .iter()
                .flat_map(|(_, h)| PANELS.iter().filter_map(|p| moved(&free, p.1, h).map(|(by, n)| (n as f64 / p.1.len() as f64, n, *p, mul(&[1.0, 0.0, -by.0, 0.0, 1.0, -by.1, 0.0, 0.0, 1.0], h)))))
                .filter(|c| c.1 >= 5)
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, _, panel, h)) = next else { break };
            match self.settle(img, panel, h, 90.0) {
                Ok(f) => found.push(f),
                Err(_) => lost.push(h),
            }
        }
        Ok((found, lost.len()))
    }

    /// Put a panel that's been found roughly exactly in its place, and see which kind it is.
    fn settle(&self, img: &RgbImage, (mut kind, mut labels): (Kind, Labels), mut h: M3, near: f64) -> Result<(Kind, M3), String> {
        let mut seen = 0;
        for (k, (near, tol)) in [(near, 14.0), (25.0, 7.0)].into_iter().enumerate() {
            let words = self.words(&flatten(img, &h, (0.0, 0.0, W as u32, H as u32)).ok_or(NONE)?)?;
            if k == 1 {
                // (the kinds share many labels: now that it's straight, the rest tell them apart)
                let share = |l: Labels| covered(&pairs(&words, l, Some(near))) as f64 / l.len() as f64;
                for (k, l) in PANELS {
                    if share(l) > share(labels) {
                        (kind, labels) = (k, l);
                    }
                }
            }
            let (g, m) = fit(&pairs(&words, labels, Some(near)), tol, 600).ok_or(NONE)?;
            h = mul(&g, &h);
            seen = m;
        }
        if seen < 9 {
            return Err(NONE.into());
        }
        let c = corners(&h).ok_or(NONE)?;
        let (w, t) = (img.width() as f64, img.height() as f64);
        if c.iter().any(|p| p.0 < -6.0 || p.1 < -6.0 || p.0 > w + 6.0 || p.1 > t + 6.0) {
            return Err("The order panel is partly out of the picture. Take it with the whole panel in view.".into());
        }
        Ok((kind, h))
    }
}

// ---------------------------------------------------------------- the ink in a cell

/// A box around the writing in a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    Empty,
    /// "--": nothing there yet
    Dash,
    Ink(Ink),
}

struct Grey {
    w: i32,
    d: Vec<u8>,
}

impl Grey {
    fn of(img: &RgbImage) -> Self {
        Grey { w: img.width() as i32, d: img.pixels().map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect() }
    }

    /// Halfway between a part's background and its brightest marks.
    fn level(&self, (x0, y0, x1, y1): (i32, i32, i32, i32), bright: usize) -> f64 {
        let mut v: Vec<u8> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| self.d[(y * self.w + x) as usize]).collect();
        v.sort_unstable();
        let (lo, hi) = (v[v.len() / 2] as f64, v[v.len() - 1 - (v.len() / bright).max(3).min(v.len() - 1)] as f64);
        lo + (hi - lo).max(24.0) * 0.5
    }

    /// The writing in a cell: the joined-up marks tall enough to be letters (not the screen's dots
    /// and lines), or a dash.
    fn cell(&self, b: (i32, i32, i32, i32), number: bool) -> Cell {
        let (x0, y0, x1, y1) = b;
        let (w, h) = (x1 - x0, y1 - y0);
        let level = self.level(b, 400);
        let mut on: Vec<bool> = (0..w * h).map(|k| self.d[((y0 + k / w) * self.w + x0 + k % w) as usize] as f64 > level).collect();
        let mut marks: Vec<Ink> = Vec::new();
        for start in 0..(w * h) as usize {
            if !on[start] {
                continue;
            }
            on[start] = false;
            let (mut todo, mut n) = (vec![start as i32], 0);
            let mut m = Ink { x0: w, y0: h, x1: 0, y1: 0 };
            while let Some(k) = todo.pop() {
                let (x, y) = (k % w, k / w);
                n += 1;
                m = Ink { x0: m.x0.min(x), y0: m.y0.min(y), x1: m.x1.max(x + 1), y1: m.y1.max(y + 1) };
                for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                    let (a, b) = (x + dx, y + dy);
                    if a >= 0 && b >= 0 && a < w && b < h && on[(b * w + a) as usize] {
                        on[(b * w + a) as usize] = false;
                        todo.push(b * w + a);
                    }
                }
            }
            if n >= 12 {
                marks.push(m);
            }
        }
        let tall: Vec<Ink> = marks.iter().filter(|m| m.y1 - m.y0 >= 14).copied().collect();
        if tall.is_empty() {
            let dash = marks.iter().any(|m| m.y1 - m.y0 <= 9 && m.x1 - m.x0 >= 8 && m.y0 > h * 3 / 10 && m.y0 < h * 8 / 10);
            return if dash { Cell::Dash } else { Cell::Empty };
        }
        let wide = if number { &tall } else { &marks };
        let f = |it: &[Ink], g: fn(&Ink) -> i32, max: bool| if max { it.iter().map(g).max() } else { it.iter().map(g).min() }.unwrap_or(0);
        Cell::Ink(Ink { x0: x0 + f(wide, |m| m.x0, false), y0: y0 + f(&tall, |m| m.y0, false), x1: x0 + f(wide, |m| m.x1, true), y1: y0 + f(&tall, |m| m.y1, true) })
    }

    /// The middles of the lines of writing in a column (the list can be scrolled by any amount).
    /// One cut off at the list's edge isn't counted.
    fn lines(&self, (x0, y0, x1, y1): (i32, i32, i32, i32)) -> Vec<i32> {
        let level = self.level((x0, y0, x1, y1), 100);
        let dark = |y: i32| (x0..x1).filter(|x| self.d[(y * self.w + x) as usize] as f64 > level).count() < 4;
        let (mut out, mut from) = (Vec::new(), None);
        for y in y0..=y1 {
            match (from, y == y1 || dark(y)) {
                (None, false) => from = Some(y),
                (Some(a), true) => {
                    if a > y0 && y < y1 && (16..=46).contains(&(y - a)) {
                        out.push((a + y) / 2);
                    }
                    from = None;
                }
                _ => {}
            }
        }
        out
    }
}

// ---------------------------------------------------------------- making sense of it

/// A name that came out right, or almost.
fn closest<'a>(read: &str, known: impl Iterator<Item = (&'a str, String)>) -> Option<&'a str> {
    let read = plain(read);
    let mut all: Vec<(f64, &str)> = known.map(|(id, n)| (alike(&read, &plain(&n)), id)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, id) = *all.first()?;
    let second = all.iter().find(|x| x.1 != id).map_or(0.0, |x| x.0);
    (best >= 0.7 && best - second >= 0.08).then_some(id)
}

/// The ore a line is about: "CORUNDUM ORE" going in, "CORUNDUM" coming out ("PRESSURIZED ICE").
fn ore_of(read: &str) -> Option<String> {
    let known = rc::data().ores.iter().flat_map(|o| {
        let mut n = vec![o.name.clone(), format!("{} ORE", o.name)];
        if let Some(m) = crate::storage::material_of(&o.id) {
            n.push(format!("{m} ORE"));
            n.push(m);
        }
        n.push(format!("RAW {}", o.name));
        n.into_iter().map(move |n| (o.id.as_str(), n))
    });
    closest(read, known).map(String::from)
}

/// "MIC-L1 SHALLOW FRONTIER STATION" -> mic-l1. None if it could be more than one.
fn station_of(title: &str) -> Option<String> {
    let t = plain(title);
    let words: Vec<String> = title.split_whitespace().map(plain).filter(|w| w.len() >= 4).collect();
    let mut hits = rc::data().refineries.iter().filter(|r| {
        if r.id.contains("-l") && r.id.len() == 6 {
            return t.starts_with(&plain(&r.id));
        }
        // the gateways share their words, so their whole name has to be there in order
        let n: Vec<String> = r.name.split([' ', '-']).map(plain).filter(|w| w.len() >= 3 && w != "STATION").collect();
        if n.iter().any(|w| w == &plain("GATEWAY")) {
            return alike(&t, &plain(&r.name)) >= 0.85;
        }
        n.iter().all(|w| words.iter().any(|x| alike(x, w) >= 0.8))
    });
    let one = hits.next()?;
    hits.next().is_none().then(|| one.id.clone())
}

/// "4h 41m" in seconds.
fn seconds_of(t: &str) -> Option<u64> {
    let (mut total, mut n, mut any) = (0, None::<u64>, false);
    for c in t.chars() {
        match c {
            '0'..='9' => n = Some(n.unwrap_or(0).checked_mul(10)? + c as u64 - 48),
            'd' | 'h' | 'm' | 's' => {
                let unit = match c {
                    'd' => 86_400,
                    'h' => 3600,
                    'm' => 60,
                    _ => 1,
                };
                total += n.take()?.checked_mul(unit)?;
                any = true;
            }
            _ => {}
        }
    }
    (any && n.is_none() && total > 0 && total < 40 * 86_400).then_some(total)
}

/// The readings of one number (one for each box size), the likeliest first; empty for a blank.
type Votes = Vec<u32>;

/// The likeliest reading that passes the check, and whether there's any doubt about it.
fn choose(v: &Votes, check: Option<&dyn Fn(u32) -> bool>) -> (Option<u32>, bool) {
    let mut seen: Vec<(usize, u32)> = Vec::new();
    for x in v {
        match seen.iter_mut().find(|s| s.1 == *x) {
            Some(s) => s.0 += 1,
            None => seen.push((1, *x)),
        }
    }
    seen.sort_by_key(|s| std::cmp::Reverse(s.0));
    let Some(first) = seen.first().map(|s| s.1) else { return (None, true) };
    match check {
        Some(ok) => match seen.iter().find(|s| ok(s.1)) {
            Some(s) => (Some(s.1), false),
            None => (Some(first), true),
        },
        None => (Some(first), seen[0].0 * 2 <= v.len()),
    }
}

impl Reader {
    /// Every order in the picture, from left to right.
    fn read(&self, img: &RgbImage, taken: u64) -> Result<Orders, String> {
        let (mut panels, mut unread) = self.find(img)?;
        let left = |h: &M3| corners(h).map_or(0.0, |c| c[0].0);
        panels.sort_by(|a, b| left(&a.1).total_cmp(&left(&b.1)));
        let (mut list, mut why) = (Vec::new(), None);
        for (kind, h) in panels {
            match self.read_panel(img, kind, h, taken) {
                Ok(r) => list.push(r),
                Err(e) => {
                    unread += 1;
                    why = Some(e);
                }
            }
        }
        if list.is_empty() {
            return Err(why.unwrap_or(NONE.into()));
        }
        // the station and how busy it is are beside the first one only
        let station = list.iter().find_map(|r| r.station.clone());
        let usage = list.iter().find_map(|r| r.usage);
        for r in &mut list {
            (r.station, r.usage) = (station.clone(), usage);
            r.check();
        }
        Ok(Orders { list, unread })
    }

    fn read_panel(&self, img: &RgbImage, kind: Kind, h: M3, taken: u64) -> Result<Reading, String> {
        let flat = flatten(img, &h, (0.0, 0.0, W as u32, H as u32)).ok_or("The panel couldn't be straightened.")?;
        let grey = Grey::of(&flat);
        let (setup, completed) = (kind == Kind::Setup, kind == Kind::Completed);
        let ys = if setup { grey.lines((105, 812, 430, 1490)) } else { grey.lines((115, 296, 470, 1155)) };
        // names, method, station and capacity, in one go each
        let name_x = if setup { (98, 436) } else { (110, 474) };
        let names: Vec<Ink> = ys
            .iter()
            .filter_map(|y| match grey.cell((name_x.0, y - 30, name_x.1, y + 30), false) {
                Cell::Ink(i) => Some(i),
                _ => None,
            })
            .collect();
        let read_names = Self::boxes(&self.any, &flat, &names, 3)?;
        // numbers: every column of every line, with three sizes of box
        let cols: &[(i32, i32)] = if setup { &[(448, 562), (578, 694), (712, 824)] } else if completed { &[(582, 700), (764, 888)] } else { &[(488, 602), (613, 724), (733, 852), (872, 952)] };
        let mid = |i: &Ink| (i.y0 + i.y1) / 2;
        let cells: Vec<Cell> = names.iter().flat_map(|i| cols.iter().map(move |c| (c, mid(i)))).map(|(c, y)| grey.cell((c.0, y - 30, c.1, y + 30), true)).collect();
        let mut extra: Vec<Cell> = Vec::new();
        if setup {
            extra.push(grey.cell((650, 318, 850, 380), true)); // TO REFINE
            extra.push(grey.cell((420, 1495, 884, 1575), false)); // total cost
        } else if completed {
            extra.push(grey.cell((480, 1168, 866, 1246), true)); // YIELD, all of it
        }
        let inks: Vec<Ink> = cells.iter().chain(&extra).filter_map(|c| if let Cell::Ink(i) = c { Some(*i) } else { None }).collect();
        let mut tries = Vec::new();
        for pad in 1..=3 {
            tries.push(Self::boxes(&self.number, &flat, &inks, pad)?);
        }
        let mut next = 0;
        let mut texts: Vec<Option<Vec<String>>> = cells
            .iter()
            .chain(&extra)
            .map(|c| {
                matches!(c, Cell::Ink(_)).then(|| {
                    next += 1;
                    tries.iter().rev().map(|t| t[next - 1].clone()).collect()
                })
            })
            .collect();
        let whole = |v: &Option<Vec<String>>| -> Votes { v.iter().flatten().filter_map(|t| t.trim_matches(['.', ',']).parse().ok()).collect() };
        let (cost, total) = if setup {
            let cost = texts.pop().flatten();
            let to = texts.pop().flatten();
            let c = cost.iter().flatten().find_map(|t| t.replace(',', "").parse::<f64>().ok().filter(|c| *c > 0.0));
            (c, choose(&whole(&to), None).0)
        } else if completed {
            let all = texts.pop().flatten().map(|v| v.iter().map(|t| t.replace([',', '.'], "")).collect());
            (None, choose(&whole(&all), None).0)
        } else {
            (None, None)
        };
        let time_at = if setup { (560, 1650, 990, 1742) } else { (560, 1385, 990, 1472) };
        let seconds = match grey.cell(time_at, false) {
            Cell::Ink(i) if !completed => Self::boxes(&self.time, &flat, &[i], 3)?.first().and_then(|t| seconds_of(t)),
            _ => None,
        };
        let method = if setup {
            match grey.cell((40, 528, 800, 600), false) {
                Cell::Ink(i) => Self::boxes(&self.any, &flat, &[i], 3)?.first().and_then(|t| closest(t, rc::data().methods.iter().map(|m| (m.id.as_str(), m.name.clone()))).map(String::from)),
                _ => None,
            }
        } else {
            None
        };
        // the station's name and how busy it is are beside the panel, on the same screen
        let beside = |x: f64, y: f64, w: u32, ht: u32| -> Result<String, String> {
            let Some(p) = flatten(img, &h, (x, y, w, ht)) else { return Ok(String::new()) };
            match Grey::of(&p).cell((0, 0, w as i32, ht as i32), false) {
                Cell::Ink(i) => Ok(Self::boxes(&self.any, &p, &[i], 3)?.pop().unwrap_or_default()),
                _ => Ok(String::new()),
            }
        };
        let station = station_of(&beside(-800.0, -168.0, 1500, 96)?);
        let usage = beside(-262.0, 850.0, 196, 90)?;
        let usage = usage.trim().strip_suffix('%').and_then(|u| u.trim().parse::<u32>().ok()).filter(|u| *u < 10_000);

        let mut rows = Vec::new();
        for (k, name) in read_names.iter().enumerate() {
            let at = |c: usize| k * cols.len() + c;
            let inert = alike(&plain(name), &plain("INERT MATERIALS")) >= 0.7;
            let ore = if inert { None } else { ore_of(name) };
            let (quality, mut doubt) = choose(&whole(&texts[at(0)]), Some(&|q| q <= 1000));
            doubt |= !inert && whole(&texts[at(0)]).windows(2).filter(|w| w[0] != w[1]).count() > 1;
            let (amount, yields);
            if setup {
                let (a, d) = choose(&whole(&texts[at(1)]), None);
                amount = a;
                doubt |= d;
                if cells[at(2)] == Cell::Dash {
                    yields = None;
                } else {
                    // the yield has to be what this amount gives
                    let want = match (&ore, &method, a) {
                        (Some(o), Some(m), Some(a)) if station.is_some() => {
                            let b = rc::bonus_pct(station.as_deref(), o);
                            Some((rc::yield_scu(o, a as f64 / 100.0, m, b) * 100.0, rc::yield_scu(o, (a + 1) as f64 / 100.0, m, b) * 100.0))
                        }
                        _ => None,
                    };
                    let ok = |y: u32| want.is_some_and(|(lo, hi)| (lo - 1.01..=hi + 1.01).contains(&(y as f64)));
                    let (y, d) = choose(&whole(&texts[at(2)]), want.is_some().then_some(&ok as &dyn Fn(u32) -> bool));
                    yields = y;
                    doubt |= d && !inert;
                }
            } else if completed {
                let (y, d) = choose(&whole(&texts[at(1)]), None);
                (amount, yields) = (None, y);
                doubt |= d;
            } else {
                // what's still to do and what's done make the yield (each rounded by itself)
                let (todo, done) = (choose(&whole(&texts[at(2)]), None).0, choose(&whole(&texts[at(3)]), None).0);
                let ok = |y: u32| matches!((todo, done), (Some(t), Some(d)) if (t + d).abs_diff(y) <= 1);
                let (y, d) = choose(&whole(&texts[at(1)]), Some(&ok));
                (amount, yields) = (None, y);
                doubt |= d;
            }
            // the Refine switch: its knob is orange when on
            let refine = !setup || {
                let y = mid(&names[k]);
                let lit = (y - 14..y + 24).flat_map(|y| (850..960).map(move |x| (x, y))).filter(|(x, y)| {
                    let p = flat.get_pixel(*x as u32, *y as u32);
                    p[0] > 170 && p[0] as i32 - p[2] as i32 > 70
                });
                lit.count() > 200
            };
            doubt |= !inert && ore.is_none();
            rows.push(Row { ore, name: name.clone(), inert, quality, amount, yields, refine: refine && !inert, doubt });
        }
        if rows.is_empty() {
            return Err("The order panel was found, but no ores could be read on it.".into());
        }
        let mut r = Reading { kind, station, method, usage, rows, cost, seconds, notes: Vec::new(), taken, total };
        r.check();
        Ok(r)
    }
}

/// The orders on the terminal's screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Orders {
    pub list: Vec<Reading>,
    /// more that are there, but cut off or too small to read
    pub unread: usize,
}

impl From<Reading> for Orders {
    fn from(r: Reading) -> Self {
        Orders { list: vec![r], unread: 0 }
    }
}

impl Orders {
    /// Another picture of the terminal: an order that's here already (its list scrolled) gets its other
    /// lines, the rest are added. Nothing changes if it can't be told which order is which.
    fn add(&mut self, new: Orders) -> Result<(), String> {
        let mut out = self.list.clone();
        let mut used = vec![false; out.len()];
        for r in &new.list {
            let fits: Vec<usize> = (0..used.len()).filter(|&k| !used[k] && out[k].clone().join(r.clone())).collect();
            let most = fits.iter().map(|&k| out[k].shared(r)).max().unwrap_or(0);
            let fits: Vec<usize> = fits.into_iter().filter(|&k| out[k].shared(r) == most).collect();
            let Some(&k) = fits.first() else {
                if (0..used.len()).any(|k| !used[k] && out[k].apart(r)) {
                    return Err("This looks like the same order, but no line is in both pictures. Scroll its list a little less and read it again.".into());
                }
                out.push(r.clone());
                continue;
            };
            // (orders just alike: all of them on screen again are taken in turn)
            if fits.len() > new.list.iter().filter(|n| self.list[k].clone().join((*n).clone())).count() {
                return Err("These lines could be of more than one of the orders here. Save or discard one of them, then read it again.".into());
            }
            used[k] = true;
            out[k].join(r.clone());
        }
        (self.list, self.unread) = (out, new.unread);
        Ok(())
    }
}

impl Row {
    fn same(&self, b: &Row) -> bool {
        self.ore == b.ore && self.inert == b.inert && self.quality == b.quality && self.amount == b.amount && (self.yields == b.yields || self.yields.is_none() || b.yields.is_none())
    }
}

impl Reading {
    /// How many of its lines are here.
    fn shared(&self, o: &Reading) -> usize {
        o.rows.iter().filter(|r| self.rows.iter().any(|s| s.same(r))).count()
    }

    /// Most likely another part of this order, but with no line in both to be sure by.
    fn apart(&self, o: &Reading) -> bool {
        let ends = |r: &Reading| r.seconds.map(|s| s + r.taken);
        self.kind == o.kind
            && self.station == o.station
            && self.shared(o) == 0
            && match self.kind {
                Kind::Setup => true,
                Kind::Completed => self.total == o.total && self.short() && o.short(),
                Kind::Processing => matches!((ends(self), ends(o)), (Some(a), Some(b)) if a.abs_diff(b) < 90),
            }
    }

    /// (tests) the user's order at MIC-L1, as the terminal has it
    #[cfg(test)]
    pub fn sample(kind: Kind, taken: u64) -> Self {
        let setup = kind == Kind::Setup;
        let row = |ore: &str, q, a, y| Row { ore: Some(ore.into()), name: ore.into(), inert: false, quality: Some(q), amount: setup.then_some(a), yields: Some(y), refine: true, doubt: false };
        let mut rows = vec![row("corundum", 504, 345, 158), row("corundum", 665, 168, 77), row("aluminium", 318, 2013, 969), row("aluminium", 511, 27, 13), row("aluminium", 614, 150, 72)];
        if setup {
            rows.push(Row { ore: None, name: "INERT MATERIALS".into(), inert: true, quality: None, amount: Some(334), yields: None, refine: false, doubt: false });
        }
        let mut r = Reading { kind, station: Some("mic-l1".into()), method: setup.then(|| "dinyx".into()), usage: Some(632), rows, cost: None, seconds: Some(16_860), notes: vec![], taken, total: setup.then_some(2705) };
        r.check();
        r
    }

    /// (tests) the user's order at MIC-L5, done: the ten lines its list shows scrolled down, of eleven
    #[cfg(test)]
    pub fn sample_completed(taken: u64) -> Self {
        let lines = [("corundum", 504, 776), ("corundum", 665, 89), ("gold", 264, 149), ("gold", 553, 27), ("titanium", 516, 44), ("borase", 584, 7), ("aluminium", 511, 61), ("aslarite", 287, 411), ("aslarite", 575, 36), ("agricium", 588, 20)];
        let rows = lines.iter().map(|(ore, q, y)| Row { ore: Some((*ore).into()), name: (*ore).into(), inert: false, quality: Some(*q), amount: None, yields: Some(*y), refine: true, doubt: false }).collect();
        let mut r = Reading { kind: Kind::Completed, station: Some("mic-l5".into()), method: None, usage: Some(122), rows, cost: None, seconds: None, notes: vec![], taken, total: Some(1635) };
        r.check();
        r
    }

    /// A finished order with lines still out of view: less than the terminal's total.
    pub fn short(&self) -> bool {
        let sum: u32 = self.rows.iter().filter_map(|r| r.yields).sum();
        self.kind == Kind::Completed && self.total.is_some_and(|t| sum + (self.rows.len() as u32) < t)
    }

    /// Another picture of the same order (a long list, scrolled): its other lines join this one.
    fn join(&mut self, o: Reading) -> bool {
        let clash = |a: &Option<String>, b: &Option<String>| matches!((a, b), (Some(a), Some(b)) if a != b);
        if self.kind != o.kind || clash(&self.station, &o.station) || self.total != o.total && self.kind != Kind::Processing {
            return false;
        }
        // these aren't named by anything but their lines: one has to be in both
        if self.kind != Kind::Setup && self.shared(&o) == 0 {
            return false;
        }
        for r in o.rows {
            match self.rows.iter_mut().find(|s| s.same(&r)) {
                Some(s) => {
                    s.yields = s.yields.or(r.yields);
                    s.doubt &= r.doubt;
                }
                None => self.rows.push(r),
            }
        }
        // the later picture has the current method, quote and time
        let (new, old) = if o.taken >= self.taken { ((o.method, o.cost, o.seconds, o.taken), None) } else { ((self.method.clone(), self.cost, self.seconds, self.taken), Some((o.method, o.cost, o.seconds))) };
        let old = old.unwrap_or((self.method.clone(), self.cost, self.seconds));
        self.method = new.0.or(old.0);
        self.cost = new.1.or(old.1);
        (self.seconds, self.taken) = (new.2.or(old.2), new.3);
        self.station = self.station.take().or(o.station);
        self.usage = self.usage.or(o.usage);
        self.check();
        true
    }

    /// The lines that are being refined, as the calculator takes them.
    pub fn batches(&self) -> Vec<rc::Batch> {
        self.rows.iter().filter(|r| r.refine).filter_map(|r| Some(rc::Batch { ore: r.ore.clone()?, scu: r.amount? as f64 / 100.0 })).collect()
    }

    /// Everything in the load that isn't being refined, in SCU.
    pub fn idle(&self) -> f64 {
        self.rows.iter().filter(|r| !r.refine).filter_map(|r| r.amount).sum::<u32>() as f64 / 100.0
    }

    /// Hold the figures against each other and say what doesn't fit.
    pub fn check(&mut self) {
        let mut n = Vec::new();
        if self.kind == Kind::Setup {
            let on: Vec<&Row> = self.rows.iter().filter(|r| r.refine).collect();
            let sum: u32 = on.iter().filter_map(|r| r.amount).sum();
            if let Some(t) = self.total {
                if sum + (on.len() as u32) < t {
                    n.push(format!("The terminal says {t} cSCU to refine; these lines make {sum}. If the list is longer, scroll it and add another screenshot."));
                } else if sum > t + on.len() as u32 {
                    n.push(format!("The terminal says {t} cSCU to refine; these lines make {sum}. Check the amounts."));
                }
            }
            if self.method.is_none() {
                n.push("The method couldn't be read: choose it in the job setup.".into());
            }
            // the quote, if it's been asked for, against the calculator's
            let b = self.batches();
            if let (Some(m), true, true) = (&self.method, self.station.is_some(), n.is_empty()) {
                let job = rc::Job { batches: &b, inert_scu: self.idle(), refinery: self.station.as_deref(), usage: self.usage.map(f64::from) };
                if let (Some(q), Some(s)) = (rc::quote(&job, m), self.seconds) {
                    if (q.seconds_exact - s as f64).abs() > 90.0 + s as f64 * 0.01 {
                        n.push(format!("The terminal's time is {}; these amounts would take {}. Check them.", rc::format_duration(s as f64), q.duration));
                    }
                }
            }
        } else if self.kind == Kind::Completed {
            // each line leaves off its part of a cSCU
            let sum: u32 = self.rows.iter().filter_map(|r| r.yields).sum();
            match self.total {
                Some(t) if self.short() => n.push(format!("The terminal says {t} cSCU came out; these lines make {sum}. Scroll its list and read more to get the rest.")),
                Some(t) if sum > t => n.push(format!("The terminal says {t} cSCU came out; these lines make {sum}. Check the amounts.")),
                Some(_) => {}
                None => n.push("The order's total couldn't be read: make sure every line is here.".into()),
            }
        } else if self.seconds.is_none() {
            n.push("The time remaining couldn't be read.".into());
        }
        if self.station.is_none() {
            n.push("The station's name couldn't be read.".into());
        }
        if self.rows.iter().any(|r| r.doubt) {
            n.push("Check the amber lines against the terminal.".into());
        }
        self.notes = n;
    }
}

// ---------------------------------------------------------------- doing it in the background

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    /// what it's doing
    Busy(&'static str),
    Done(Box<Orders>),
    Failed(String),
}

const READING: &str = "Reading the terminal…";

/// The desktop is asking which window to share.
pub const CHOOSE: &str = "Choose Star Citizen in the window your desktop shows…";

/// How a reading asked for from outside the page went: in a word or two, and "done", "check" (look at
/// it) or "no".
type Last = Option<(String, &'static str, std::time::Instant)>;

/// Reads pictures in the background; the page looks at `state` each frame.
#[derive(Default)]
pub struct Job {
    state: Arc<Mutex<State>>,
    /// what the page is showing to be checked: more of the same order adds to it
    shown: Mutex<Option<Orders>>,
    last: Arc<Mutex<Last>>,
}

/// The one there is: the page, the voice command and the deck key share it.
pub fn job() -> &'static Job {
    static J: std::sync::OnceLock<Job> = std::sync::OnceLock::new();
    J.get_or_init(Job::default)
}

/// "5 ores" (or "2 orders"), and whether there's something to look at.
fn summary(o: &Orders) -> (String, &'static str) {
    let n = o.list.iter().flat_map(|r| &r.rows).filter(|r| !r.inert).count();
    let what = if o.list.len() > 1 { format!("{} orders", o.list.len()) } else { format!("{n} {}", if n == 1 { "ore" } else { "ores" }) };
    (what, if o.unread == 0 && o.list.iter().all(|r| r.notes.is_empty()) { "done" } else { "check" })
}

/// What to show after a reading asked for from outside, and what to say of it. `before`: what's waiting
/// to be checked; `waiting`: that too, if the page hasn't got it yet (it isn't lost if this fails).
fn outside(read: Result<Orders, String>, before: Option<Orders>, waiting: Option<Orders>) -> (Result<Orders, String>, (String, &'static str)) {
    match read {
        Ok(r) => {
            let r = match before {
                // (none of it is what's waiting: that was looked at, and this is the terminal now)
                Some(mut b) if b.list.iter().any(|a| r.list.iter().any(|n| a.clone().join(n.clone()))) => if b.add(r.clone()).is_ok() { b } else { r },
                Some(_) => r,
                None => r,
            };
            let s = summary(&r);
            (Ok(r), s)
        }
        Err(e) => (waiting.ok_or(e), ("not read".into(), "no")),
    }
}

/// Read the game's window as it is now.
fn read_window(folder: &Path, img: &RgbImage, taken: u64, before: Option<Orders>) -> Result<Orders, String> {
    let r = Reader::load(folder)?.read(img, taken)?;
    let Some(mut b) = before else { return Ok(r) };
    b.add(r).map(|()| b)
}

fn read_all(folder: &Path, files: &[PathBuf], before: Option<Orders>) -> Result<Orders, String> {
    let reader = Reader::load(folder)?;
    let mut out = before;
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        let img = image::open(f).map_err(|e| format!("{name} couldn't be opened: {e}"))?.into_rgb8();
        if img.width() < 400 || img.height() < 400 || img.width() as u64 * img.height() as u64 > 60_000_000 {
            return Err(format!("{name} isn't a screenshot of a usable size."));
        }
        let taken = std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or_else(crate::now_secs, |d| d.as_secs());
        let r = reader.read(&img, taken.min(crate::now_secs())).map_err(|e| if files.len() > 1 { format!("{name}: {e}") } else { e })?;
        match &mut out {
            None => out = Some(r),
            Some(o) => o.add(r).map_err(|e| format!("{name}: {e}"))?,
        }
    }
    out.ok_or("No picture was given.".into())
}

impl Job {
    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut s) = self.state.lock() {
            *s = State::Idle;
        }
    }

    /// Read these pictures. `before`: a reading they add to.
    pub fn start(&self, files: Vec<PathBuf>, before: Option<Orders>) {
        self.work(move |set| {
            set(READING);
            read_all(&models_folder(), &files, before)
        });
    }

    /// Take a picture of the game's window and read it.
    pub fn start_window(&self, before: Option<Orders>) {
        self.work(move |set| {
            set(if crate::capture::chosen() { "Taking the picture…" } else { CHOOSE });
            let img = crate::capture::window()?;
            let taken = crate::now_secs();
            set(READING);
            read_window(&models_folder(), &img, taken, before)
        });
    }

    /// The page keeps this up to date.
    pub fn showing(&self, r: Option<&Orders>) {
        if let Ok(mut s) = self.shown.lock() {
            if s.as_ref() != r {
                *s = r.cloned();
            }
        }
    }

    /// Asked for by voice or a deck key: read the game's window; if it's more of the order that's
    /// waiting to be checked, add to that, else show the new one. Says how it went.
    pub fn start_outside(&self) -> Result<(), &'static str> {
        // read before, and not yet picked up by the page (which may not be drawn behind the game)
        let waiting = match self.state() {
            State::Busy(_) => return Err("still reading"),
            State::Done(r) => Some(*r),
            _ => None,
        };
        let before = waiting.clone().or_else(|| self.shown.lock().ok()?.clone());
        let last = Arc::clone(&self.last);
        if let Ok(mut l) = last.lock() {
            *l = None;
        }
        self.work(move |set| {
            set(if crate::capture::chosen() { "Taking the picture…" } else { CHOOSE });
            let read = crate::capture::window().and_then(|img| {
                let taken = crate::now_secs();
                set(READING);
                read_window(&models_folder(), &img, taken, None)
            });
            let out = outside(read, before, waiting);
            let (what, how) = out.1;
            if let Ok(mut l) = last.lock() {
                *l = Some((what, how, std::time::Instant::now()));
            }
            let line = match how {
                "done" => "order_read",
                "check" => "order_check",
                _ => "order_none",
            };
            if !crate::alerts::say(line) {
                if how == "no" { crate::alerts::voice_no() } else { crate::alerts::voice_done() }
            }
            out.0
        });
        Ok(())
    }

    /// How the last one asked for from outside went, for a few seconds after.
    pub fn last(&self) -> Option<(String, &'static str)> {
        let l = self.last.lock().ok()?;
        l.as_ref().filter(|(_, _, t)| t.elapsed() < Duration::from_secs(6)).map(|(w, h, _)| (w.clone(), *h))
    }

    /// Fetch the models if they're missing, then do the work, which says how far it is.
    fn work(&self, work: impl FnOnce(&dyn Fn(&'static str)) -> Result<Orders, String> + Send + std::panic::UnwindSafe + 'static) {
        {
            let Ok(mut s) = self.state.lock() else { return };
            if matches!(*s, State::Busy(_)) {
                return;
            }
            *s = State::Busy(if ready() { READING } else { "Getting the text reader (12 MB, once)…" });
        }
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let set = |v: State| {
                if let Ok(mut s) = state.lock() {
                    *s = v;
                }
            };
            // (a picture that upsets the reader must not leave the page waiting)
            let busy = std::panic::AssertUnwindSafe(|what| set(State::Busy(what)));
            let done = std::panic::catch_unwind(move || {
                get_models(&models_folder())?;
                work(&|what| busy(what))
            })
            .unwrap_or_else(|_| Err("This picture couldn't be read.".into()));
            set(match done {
                Ok(r) => State::Done(Box::new(r)),
                Err(e) => State::Failed(e),
            });
        });
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projection_is_found_among_wrong_pairs() {
        let h = [2.0, 0.1, -600.0, -0.05, 2.1, -250.0, 0.0001, 0.00002, 1.0];
        let inv = invert(&h).unwrap();
        let unit = mul(&h, &inv);
        for (k, v) in unit.iter().enumerate() {
            assert!((v / unit[8] - if k % 4 == 0 { 1.0 } else { 0.0 }).abs() < 1e-9);
        }
        let mut p: Vec<(P2, P2)> = SETUP.iter().map(|&(_, u, v)| (map(&inv, (u, v)), (u, v))).collect();
        p.extend((0..15).map(|k| ((40.0 * k as f64, 900.0 - 31.0 * k as f64), (SETUP[k].1, SETUP[k].2))));
        let (g, n) = fit(&p, 10.0, 4000).unwrap();
        assert!(n >= 24);
        for c in [(0.0, 0.0), (W, H)] {
            let q = map(&g, map(&inv, c));
            assert!((q.0 - c.0).hypot(q.1 - c.1) < 0.01, "{q:?}");
        }
    }

    #[test]
    fn names_and_times() {
        for (read, id) in [("CORUNDUM ORE", "corundum"), ("ALUMINUM ORE", "aluminium"), ("ALUMINUM", "aluminium"), ("CORUNOUM", "corundum"), ("GOLD ORE", "gold"), ("TIN ORE", "tin"), ("RAW ICE", "raw-ice"), ("PRESSURIZED ICE", "raw-ice")] {
            assert_eq!(ore_of(read).as_deref(), Some(id), "{read}");
        }
        assert_eq!(ore_of("SOMETHING NEW"), None);
        assert_eq!(station_of("MIC-L1 SHALLOW FRONTIER STATION").as_deref(), Some("mic-l1"));
        assert_eq!(station_of("MIC-LI SHALLOW FRONTIER STATION").as_deref(), Some("mic-l1"));
        assert_eq!(station_of("ARC-L2 LIVELY PATHWAY STATION").as_deref(), Some("arc-l2"));
        assert_eq!(station_of("CHECKMATE STATION").as_deref(), Some("checkmate-station"));
        assert_eq!(station_of("LEVSKI").as_deref(), Some("levski-station"));
        assert_eq!(station_of("PYRO GATEWAY"), None, "it could be either side");
        assert_eq!(station_of(""), None);
        assert_eq!((seconds_of("4h 41m"), seconds_of("41m 07s"), seconds_of("9s"), seconds_of("1d 2h")), (Some(16_860), Some(2467), Some(9), Some(93_600)));
        assert_eq!((seconds_of(""), seconds_of("441"), seconds_of("4h 41")), (None, None, None));
    }

    fn row(ore: &str, quality: u32, amount: u32) -> Row {
        Row { ore: Some(ore.into()), name: ore.into(), inert: false, quality: Some(quality), amount: Some(amount), yields: None, refine: true, doubt: false }
    }

    #[test]
    fn a_long_order_is_joined_and_checked() {
        let setup = |rows: Vec<Row>, to: u32| {
            let mut r = Reading { kind: Kind::Setup, station: Some("mic-l1".into()), method: Some("dinyx".into()), usage: Some(80), rows, cost: None, seconds: None, notes: vec![], taken: 5, total: Some(to) };
            r.check();
            r
        };
        let mut a = setup(vec![row("gold", 500, 100), row("tin", 400, 200)], 601);
        assert!(a.notes[0].contains("scroll"), "{:?}", a.notes);
        assert!(!a.clone().join(setup(vec![row("tin", 400, 200)], 999)), "another order");
        assert!(a.join(setup(vec![row("tin", 400, 200), row("iron", 300, 300)], 601)));
        assert_eq!((a.rows.len(), a.notes.len()), (3, 0), "{:?}", a.notes);
        assert_eq!(a.batches().iter().map(|b| b.scu).sum::<f64>(), 6.0);
        // asked for by voice or the deck: more of the same order adds to it, another takes its place
        let shot = |k: Kind| Orders::from(Reading::sample(k, 5));
        let (s, p) = (shot(Kind::Setup), shot(Kind::Processing));
        let mut part = s.clone();
        part.list[0].rows.truncate(3);
        let (got, said) = outside(Ok(s.clone()), Some(part), None);
        assert_eq!((got.unwrap().list[0].rows.len(), said), (6, ("5 ores".into(), "done")));
        assert_eq!(outside(Ok(p.clone()), Some(s.clone()), None).0.unwrap().list[0].kind, Kind::Processing);
        let (got, said) = outside(Err("no panel".into()), Some(s.clone()), Some(s.clone()));
        assert_eq!((got.unwrap(), said.1), (s.clone(), "no"), "what was read before isn't lost");
        assert!(outside(Err("no panel".into()), Some(s), None).0.is_err(), "the page has it");
        // the likeliest reading that passes the check
        assert_eq!(choose(&vec![3, 3, 13], Some(&|y| y == 13)), (Some(13), false));
        assert_eq!(choose(&vec![3, 3, 3], Some(&|y| y == 13)), (Some(3), true));
        assert_eq!(choose(&vec![], None), (None, true));
    }

    /// The user's picture of a finished order (not in the repository).
    #[test]
    fn reads_a_completed_order() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../OCR Test/Screenshot From 2026-12-28 14-11-39.png");
        if !f.is_file() || !ready() {
            return;
        }
        let all = Reader::load(&models_folder()).unwrap().read(&image::open(f).unwrap().into_rgb8(), 5).unwrap();
        assert_eq!((all.list.len(), all.unread), (1, 0));
        let r = &all.list[0];
        let want = Reading::sample_completed(5);
        let lines = |r: &Reading| r.rows.iter().map(|x| (x.ore.clone(), x.quality, x.yields, x.doubt)).collect::<Vec<_>>();
        assert_eq!(lines(r), lines(&want));
        assert_eq!((r.kind, &r.station, r.usage, r.total, &r.notes), (want.kind, &want.station, want.usage, want.total, &want.notes));
    }

    /// The user's finished order with two more beside it on the same screen, made from other pictures: one
    /// still being processed, and a finished one with other amounts. SC_MADE_UP=<file.png> saves it.
    #[test]
    fn reads_every_order_on_the_screen() {
        let shots = Path::new(env!("CARGO_MANIFEST_DIR")).join("../OCR Test");
        let open = |n: &str| image::open(shots.join(n)).ok().map(|i| i.into_rgb8());
        let (Some(done), Some(busy), true) = (open("Screenshot From 2026-12-28 14-11-39.png"), open("Screenshot From 2026-12-24 09-10-49.png"), ready()) else { return };
        let reader = Reader::load(&models_folder()).unwrap();
        let whole = (0.0, 0.0, W as u32, H as u32);
        let (h, g) = (reader.find(&done).unwrap().0[0].1, reader.find(&busy).unwrap().0[0].1);
        let second = flatten(&busy, &g, whole).unwrap();
        let mut third = flatten(&done, &h, whole).unwrap();
        // its first line's yield (776) becomes the third's (149)
        let ys = Grey::of(&third).lines((115, 296, 470, 1155));
        let cell = image::imageops::crop_imm(&third, 740, ys[2] as u32 - 28, 170, 56).to_image();
        image::imageops::replace(&mut third, &cell, 740, ys[0] as i64 - 28);
        let make = |by: f64| {
            let mut out = done.clone();
            for (x, y, p) in out.enumerate_pixels_mut() {
                let q = map(&h, (x as f64 + 0.5, y as f64 + 0.5));
                for (k, from) in [&second, &third].into_iter().enumerate() {
                    let (u, v) = (q.0 - by * (k + 1) as f64, q.1);
                    if (0.0..W - 1.0).contains(&u) && (0.0..H - 1.0).contains(&v) {
                        *p = image::imageops::interpolate_bilinear(from, (u - 0.5).max(0.0) as f32, (v - 0.5).max(0.0) as f32).unwrap();
                    }
                }
            }
            out
        };
        let img = make(1060.0);
        if let Some(f) = std::env::var_os("SC_MADE_UP") {
            img.save(f).unwrap();
        }
        let t = std::time::Instant::now();
        let all = reader.read(&img, 5).unwrap();
        println!("{:.1?}", t.elapsed());
        for r in &all.list {
            println!("{:?} {:?} {:?}% {:?} {:?} {:?}", r.kind, r.station, r.usage, r.seconds, r.total, r.notes);
            for x in &r.rows {
                println!("    {:?} q{:?} {:?} {}", x.ore, x.quality, x.yields, x.doubt);
            }
        }
        assert_eq!(all.list.iter().map(|r| r.kind).collect::<Vec<_>>(), [Kind::Completed, Kind::Processing, Kind::Completed]);
        assert_eq!(all.unread, 0);
        assert!(all.list.iter().all(|r| r.station.as_deref() == Some("mic-l5") && r.usage == Some(122)));
        // a line that's wrong has to be marked
        let fine = |r: &Reading, want: &[(u32, u32)]| {
            assert_eq!(r.rows.len(), want.len());
            r.rows.iter().zip(want).filter(|(x, w)| {
                let ok = (x.quality, x.yields) == (Some(w.0), Some(w.1));
                assert!(ok || x.doubt, "wrong and not marked: {x:?}");
                !ok
            }).count()
        };
        let mut mine: Vec<(u32, u32)> = Reading::sample_completed(5).rows.iter().map(|r| (r.quality.unwrap(), r.yields.unwrap())).collect();
        assert_eq!(fine(&all.list[0], &mine), 0);
        mine[0].1 = 149;
        let wrong = fine(&all.list[1], &[(504, 158), (665, 77), (318, 969), (511, 13), (614, 72)]) + fine(&all.list[2], &mine);
        assert!(wrong <= 1, "{wrong} lines wrong");
        assert!(all.list[1].seconds.is_some());
        // the last one half out of the picture: said, not left out in silence
        let c = corners(&mul(&[1.0, 0.0, -2120.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], &h)).unwrap();
        let cut = image::imageops::crop_imm(&img, 0, 0, (c[0].0 + (c[1].0 - c[0].0) * 0.75) as u32, img.height()).to_image();
        let all = reader.read(&cut, 5).unwrap();
        assert_eq!((all.list.len(), all.unread), (2, 1));
    }

    #[test]
    fn pictures_of_several_orders_are_put_together() {
        let part = |total: u32, rows: std::ops::Range<usize>, more: u32| {
            let mut r = Reading::sample_completed(5);
            r.rows = r.rows[rows].to_vec();
            for x in &mut r.rows {
                x.yields = x.yields.map(|y| y + more);
            }
            r.total = Some(total);
            r
        };
        let of = |list: Vec<Reading>| Orders { list, unread: 0 };
        let sizes = |o: &Orders| o.list.iter().map(|r| r.rows.len()).collect::<Vec<_>>();
        // two orders, each scrolled: the lines go to their own, whatever the sequence
        let mut o = of(vec![part(1635, 0..6, 0), part(1700, 0..6, 7)]);
        o.add(of(vec![part(1700, 4..10, 7), part(1635, 5..10, 0)])).unwrap();
        assert_eq!(sizes(&o), [10, 10]);
        // one that isn't here yet is added
        o.add(part(400, 0..3, 90).into()).unwrap();
        assert_eq!(sizes(&o), [10, 10, 3]);
        // scrolled past every line it had: not taken for another order
        let mut o = Orders::from(part(1635, 0..4, 0));
        let was = o.clone();
        assert!(o.add(part(1635, 6..10, 0).into()).unwrap_err().contains("Scroll"));
        assert_eq!(o, was);
        // two just alike: both again is fine, one alone could be either
        let mut o = of(vec![part(1635, 0..6, 0), part(1635, 0..6, 0)]);
        o.add(o.clone()).unwrap();
        assert_eq!(sizes(&o), [6, 6]);
        assert!(o.add(part(1635, 3..10, 0).into()).unwrap_err().contains("more than one"));
        assert_eq!(summary(&o).0, "2 orders");
    }

    #[test]
    fn a_completed_order_is_held_against_its_total() {
        let mut r = Reading::sample_completed(5);
        assert!(r.notes.len() == 1 && r.notes[0].contains("1635") && r.notes[0].contains("1620") && r.notes[0].contains("Scroll"), "{:?}", r.notes);
        // scrolled up: the first line joins, and then it's all there
        let mut top = Reading::sample_completed(9);
        top.rows.insert(0, Row { quality: Some(287), yields: Some(9), ..top.rows[0].clone() });
        top.rows.pop();
        assert!(r.join(top));
        assert_eq!((r.rows.len(), r.notes.len()), (11, 0), "{:?}", r.notes);
        let mut other = Reading::sample_completed(9);
        other.total = Some(900);
        assert!(!r.join(other), "another order");
        r.rows[0].yields = Some(976);
        r.check();
        assert!(r.notes[0].contains("Check the amounts"));
        assert!(!r.join(Reading::sample(Kind::Processing, 9)));
    }

    /// For measuring a screen the reader doesn't know yet: SC_FLAT=<picture>, its panel's corners in
    /// SC_CORNERS="x,y x,y x,y x,y" (clockwise from the top left). Prints its words' places on the flat
    /// panel and saves that as SC_FLAT_OUT.
    #[test]
    #[ignore = "a tool"]
    fn measure_a_panel() {
        let img = image::open(std::env::var("SC_FLAT").unwrap()).unwrap().into_rgb8();
        let c: Vec<P2> = std::env::var("SC_CORNERS").unwrap().split(' ').map(|p| p.split_once(',').map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).unwrap()).collect();
        let h = solve(&c.into_iter().zip([(0.0, 0.0), (W, 0.0), (W, H), (0.0, H)]).collect::<Vec<_>>()).unwrap();
        let flat = flatten(&img, &h, (0.0, 0.0, W as u32, H as u32)).unwrap();
        flat.save(std::env::var("SC_FLAT_OUT").unwrap()).unwrap();
        for (t, p) in Reader::load(&models_folder()).unwrap().words(&flat).unwrap() {
            println!("{t:>12} {:.0} {:.0}", p.0, p.1);
        }
    }

    /// The user's own screenshots (not in the repository) and the models, where they are.
    #[test]
    fn reads_real_terminals() {
        let shots = Path::new(env!("CARGO_MANIFEST_DIR")).join("../OCR Test");
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let Some(models) = [models_folder(), home.join(".cache/ocrs")].into_iter().find(|f| f.join(RECOGNISE.name).is_file()) else { return };
        let mut files: Vec<PathBuf> = std::fs::read_dir(shots).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "png")).collect();
        files.sort(); // (the first eight are of one order)
        files.truncate(8);
        if files.len() < 8 {
            return;
        }
        let reader = Reader::load(&models).unwrap();
        let mut wrong = 0;
        for (k, f) in files.iter().enumerate() {
            let img = image::open(f).unwrap().into_rgb8();
            let t = std::time::Instant::now();
            let all = reader.read(&img, 1).unwrap_or_else(|e| panic!("{}: {e}", k + 1));
            assert_eq!((all.list.len(), all.unread), (1, 0), "{}", k + 1);
            let r = &all.list[0];
            println!("{} {:.1?} {:?} {:?} {:?} {:?}% cost {:?} time {:?} to refine {:?} {:?}", k + 1, t.elapsed(), r.kind, r.station, r.method, r.usage, r.cost, r.seconds, r.total, r.notes);
            for x in &r.rows {
                println!("    {:?} {} q{:?} in{:?} out{:?} refine {} {}", x.ore, x.name, x.quality, x.amount, x.yields, x.refine, if x.doubt { "?" } else { "" });
            }
            assert_eq!(r.station.as_deref(), Some("mic-l1"));
            assert_eq!(r.kind, if k < 3 { Kind::Setup } else { Kind::Processing });
            let ores: Vec<&str> = r.rows.iter().filter_map(|r| r.ore.as_deref()).collect();
            assert_eq!(ores, ["corundum", "corundum", "aluminium", "aluminium", "aluminium"]);
            let real: Vec<&Row> = r.rows.iter().filter(|r| !r.inert).collect();
            for (x, (q, a, y)) in real.iter().zip([(504, 345, 158), (665, 168, 77), (318, 2013, 969), (511, 27, 13), (614, 150, 72)]) {
                let good = x.quality == Some(q) && (k > 2 || x.amount == Some(a)) && (k < 2 || x.yields == Some(y)) && x.refine;
                assert!(good || x.doubt, "{}: wrong and not marked: {x:?}", k + 1);
                wrong += usize::from(!good);
            }
            if k < 3 {
                assert_eq!(r.idle(), 3.34);
                assert_eq!(r.total, Some(2705));
                assert_eq!(r.method.as_deref(), Some(if k == 0 { "cormack" } else { "dinyx" }));
            }
            assert_eq!(r.seconds, [None, None, Some(16_860), Some(16_860), Some(16_860), Some(16_800), Some(16_800), Some(16_800)][k]);
            assert_eq!(r.cost, (k == 2).then_some(149.0));
        }
        assert!(wrong <= 1, "{wrong} lines wrong");
    }
}
