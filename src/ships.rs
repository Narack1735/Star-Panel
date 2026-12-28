//! Ship pictures for the cockpit view: the iso (angled 3/4) render from scorg.tools,
//! used with permission from its owner, Star-Destroyer.
//!
//! data/scorg_ships.tsv (tools/gen_scorg_map.py) maps game ship classes to scorg.tools ids.
//! An image is fetched only when you sit in that ship, then kept in
//! ~/.cache/star-panel/ships/ and never fetched again. Ships without a picture (or with no
//! entry in the table) keep the generic outline.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const VIEW: &str = "iso";
const SIZE: &str = "1000";

enum Slot {
    Loading,
    Ready(TextureHandle),
    Missing,
}

pub struct ShipImages {
    ids: HashMap<String, u32>,
    slots: HashMap<u32, Slot>,
    own: HashMap<String, TextureHandle>, // the built-in ones
    tx: Sender<(u32, Option<ColorImage>)>,
    rx: Receiver<(u32, Option<ColorImage>)>,
}

/// Pictures built into the program, for vehicles scorg.tools doesn't have: the ATLS suits,
/// rendered from the game's models in plain steel.
fn built_in(class: &str) -> Option<&'static [u8]> {
    match class {
        "argo_atls" => Some(include_bytes!("../data/atls.png")),
        "argo_atls_geo" => Some(include_bytes!("../data/atls_geo.png")),
        "argo_atls_ikti" => Some(include_bytes!("../data/atls_ikti.png")),
        _ => None,
    }
}

impl ShipImages {
    pub fn new() -> Self {
        let ids = crate::datapack::text("scorg_ships.tsv", crate::built_in!("scorg_ships.tsv"))
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let mut it = l.split('\t');
                Some((it.next()?.to_lowercase(), it.next()?.parse().ok()?))
            })
            .collect();
        let (tx, rx) = channel();
        ShipImages { ids, slots: HashMap::new(), own: HashMap::new(), tx, rx }
    }

    /// The picture's file for a ship class, as it's stored (for the web dashboard): (bytes, type).
    /// None until the window has fetched it.
    pub fn file(&self, class: &str) -> Option<(Vec<u8>, &'static str)> {
        let class = class.trim().to_lowercase();
        if let Some(png) = built_in(&class) {
            return Some((png.to_vec(), "image/png"));
        }
        let id = *self.ids.get(&class)?;
        std::fs::read(cache_dir().join(format!("{id}-{VIEW}-{SIZE}.webp"))).ok().map(|b| (b, "image/webp"))
    }

    /// Picture for a ship class such as "ANVL_Arrow", once it's loaded.
    pub fn get(&mut self, ctx: &egui::Context, class: &str) -> Option<TextureHandle> {
        while let Ok((id, img)) = self.rx.try_recv() {
            let slot = match img {
                Some(img) => Slot::Ready(ctx.load_texture(format!("ship-{id}"), img, TextureOptions::LINEAR)),
                None => Slot::Missing,
            };
            self.slots.insert(id, slot);
        }
        let class = class.trim().to_lowercase();
        if let Some(png) = built_in(&class) {
            if !self.own.contains_key(&class) {
                let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let img = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                self.own.insert(class.clone(), ctx.load_texture(&class, img, TextureOptions::LINEAR));
            }
            return self.own.get(&class).cloned();
        }
        let id = *self.ids.get(&class)?;
        match self.slots.get(&id) {
            Some(Slot::Ready(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                self.slots.insert(id, Slot::Loading);
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let img = load(id);
                    let _ = tx.send((id, img));
                    ctx.request_repaint();
                });
                None
            }
        }
    }
}

fn cache_dir() -> PathBuf {
    crate::dirs::cache().join("ships")
}

/// Whether the site said "no picture" within the last day. New ships are listed there before their
/// picture is, so it's worth asking again later.
fn asked_lately(missing: &std::path::Path) -> bool {
    let Ok(at) = std::fs::metadata(missing).and_then(|m| m.modified()) else { return false };
    at.elapsed().map_or(true, |t| t < std::time::Duration::from_secs(24 * 3600))
}

/// Cached file, downloading it the first time. None if the site has no picture.
fn load(id: u32) -> Option<ColorImage> {
    let dir = cache_dir();
    let file = dir.join(format!("{id}-{VIEW}-{SIZE}.webp"));
    let missing = dir.join(format!("{id}-{VIEW}-{SIZE}.missing"));
    if !file.exists() && asked_lately(&missing) {
        return None;
    }
    if !file.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join(format!("{id}-{VIEW}-{SIZE}.part"));
        let url = format!("https://scorg.tools/media/ships/{id}-{VIEW}-{SIZE}.webp");
        let out = Command::new("curl")
            .args(["-sS", "-L", "--max-time", "30", "-A", "star-panel (ship images)", "-w", "%{http_code}", "-o"])
            .arg(&tmp)
            .arg(&url)
            .output()
            .ok()?;
        let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if code == "404" {
            // the site has no picture for this ship yet; don't ask again for a day
            let _ = std::fs::write(&missing, b"");
            let _ = std::fs::remove_file(&tmp);
            return None;
        }
        if code != "200" {
            let _ = std::fs::remove_file(&tmp);
            return None; // network trouble: try again next time the window opens
        }
        std::fs::rename(&tmp, &file).ok()?;
        let _ = std::fs::remove_file(&missing);
    }
    let bytes = std::fs::read(&file).ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_picture_is_asked_for_again_after_a_day() {
        let file = std::env::temp_dir().join(format!("star-panel-missing-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        assert!(!asked_lately(&file), "never asked");
        let f = std::fs::File::create(&file).unwrap();
        assert!(asked_lately(&file), "just asked");
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(25 * 3600)).unwrap();
        assert!(!asked_lately(&file), "asked yesterday");
        drop(f);
        let _ = std::fs::remove_file(&file);
    }
}
