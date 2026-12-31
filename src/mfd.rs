//! The deck's key pictures: finds each style's files (plugin folder mfd/ for Industrial, mfd_steel,
//! mfd_hud, mfd_crt, mfd_modern beside it; data/ in the source tree), has keyface.rs draw the key
//! in its state, and keeps what was drawn.

use std::collections::HashMap;
use std::path::PathBuf;

use image::{Rgba, RgbaImage};

use crate::keyface::{self, Face};

/// A picture key's state. Colour is kept for what the game reports.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Look {
    /// on, ready
    Lit,
    /// off: red name, the picture dimmed
    Unlit,
    Amber,
    Red,
    Green,
    /// works, and has no state to show: plain name, no line
    Plain,
    /// the game says nothing about it now: dimmed, grey name
    Dim,
}

/// Keys kept after drawing. Most show the same thing for a while; the numbers on some change often.
const KEEP: usize = 300;

pub struct Icons {
    dirs: Vec<PathBuf>,
    files: HashMap<String, Option<RgbaImage>>,
    /// with when each was last used, in lookups
    drawn: HashMap<String, (u64, RgbaImage)>,
    uses: u64,
    /// deck style for the next key: "mfd" (Industrial), "steel", "hud", "crt" or "modern"
    pub style: String,
}

impl Icons {
    pub fn new() -> Self {
        let mut dirs = Vec::new();
        // installed plugin: <plugin>/bin/star-panel -> <plugin>
        if let Ok(exe) = std::env::current_exe() {
            if let Some(plugin) = exe.parent().and_then(|b| b.parent()) {
                dirs.push(plugin.to_path_buf());
            }
        }
        // running from the source tree (previews, tests)
        dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data"));
        Icons { dirs, files: HashMap::new(), drawn: HashMap::new(), uses: 0, style: "mfd".into() }
    }

    /// A picture key; None if there's no such picture. `count`: how many are left, shown in the
    /// corner. `unbound`: the game has no keyboard key for it.
    pub fn picture(&mut self, name: &str, look: Look, count: Option<i64>, unbound: bool) -> Option<RgbaImage> {
        let key = format!("{}/{name} {look:?} {count:?} {unbound}", self.style);
        self.keep(key, |me| {
            let lit = me.file(name)?;
            let st = me.style.as_str();
            let mut img = keyface::picture(st, &lit, name, look);
            if let Some(n) = count {
                img = keyface::count(st, &img, n);
            }
            if unbound {
                img = keyface::unbound(st, &img);
            }
            Some(img)
        })
    }

    /// An information key on the style's empty face.
    pub fn face(&mut self, face: &Face) -> RgbaImage {
        let key = format!("{} {face:?}", self.style);
        self.keep(key, |me| {
            let blank = me.file("_blank").unwrap_or_else(|| RgbaImage::from_pixel(144, 144, Rgba([12, 15, 19, 255])));
            Some(keyface::draw(&me.style, &blank, face))
        })
        .unwrap_or_default()
    }

    fn keep(&mut self, key: String, make: impl FnOnce(&mut Self) -> Option<RgbaImage>) -> Option<RgbaImage> {
        self.uses += 1;
        if let Some((used, hit)) = self.drawn.get_mut(&key) {
            *used = self.uses;
            return Some(hit.clone());
        }
        let img = make(self)?;
        if self.drawn.len() >= KEEP {
            // the one unused longest goes; emptying it all had every key drawn again at once
            if let Some(old) = self.drawn.iter().min_by_key(|(_, (used, _))| *used).map(|(k, _)| k.clone()) {
                self.drawn.remove(&old);
            }
        }
        self.drawn.insert(key, (self.uses, img.clone()));
        Some(img)
    }

    /// The style's picture file, or Industrial's when the style doesn't have it.
    fn file(&mut self, name: &str) -> Option<RgbaImage> {
        let key = format!("{}/{name}", self.style);
        if let Some(hit) = self.files.get(&key) {
            return hit.clone();
        }
        // WebP since 1.0.0; a plugin folder from before may still have the PNG
        let open = |p: std::path::PathBuf| image::open(p.with_extension("webp")).or_else(|_| image::open(p.with_extension("png"))).ok();
        let load = |folder: &str| self.dirs.iter().find_map(|d| open(d.join(folder).join(name))).map(|i| i.to_rgba8());
        let own = if self.style == "mfd" { None } else { load(&format!("mfd_{}", self.style)) };
        let img = own.or_else(|| load("mfd"));
        self.files.insert(key, img.clone());
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changing numbers push out old pictures, never the ones still shown.
    #[test]
    fn a_full_store_drops_the_one_unused_longest() {
        let mut icons = Icons::new();
        let made = std::cell::Cell::new(0);
        let mut ask = |k: String| {
            icons.keep(k, |_| {
                made.set(made.get() + 1);
                Some(RgbaImage::new(1, 1))
            });
            icons.drawn.len()
        };
        for n in 0..KEEP * 2 {
            assert!(ask(format!("number {n}")) <= KEEP);
            ask("shown all the time".into());
        }
        assert_eq!(made.get(), KEEP * 2 + 1);
        ask(format!("number {}", KEEP * 2 - 1)); // recent: still there
        assert_eq!(made.get(), KEEP * 2 + 1);
        ask("number 0".into()); // long gone
        assert_eq!(made.get(), KEEP * 2 + 2);
    }
}
