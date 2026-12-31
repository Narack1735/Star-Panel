//! Pictures built into the program, rendered from the game's models (tools/render_wikelo_rewards.py):
//! Wikelo's trades by trade id, crafted items by item class (in lower case), Storage's materials by
//! their picture key. build.rs makes the tables from data/wikelo/, data/craft/ and data/storage/.

use std::collections::HashMap;

use eframe::egui::{self, TextureHandle};

include!(concat!(env!("OUT_DIR"), "/pictures.rs"));

/// The textures of one table, each decoded the first time it's shown.
#[derive(Default)]
pub struct Pictures {
    cache: HashMap<String, Option<TextureHandle>>,
}

impl Pictures {
    /// The picture for `key` in `table`, or None if there's none.
    pub fn get(&mut self, ctx: &egui::Context, table: &'static [(&'static str, &'static [u8])], key: &str) -> Option<TextureHandle> {
        let key = key.to_lowercase();
        self.cache
            .entry(key.clone())
            .or_insert_with(|| {
                let bytes = table.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key))?.1;
                let img = image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).ok()?.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                let img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                // mipmaps: they're drawn well below their size
                Some(ctx.load_texture(format!("picture-{key}"), img, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))))
            })
            .clone()
    }

    /// Whether it's been shown (tests).
    #[cfg(test)]
    pub fn shown(&self, key: &str) -> bool {
        self.cache.get(&key.to_lowercase()).is_some_and(|p| p.is_some())
    }
}

/// Draw a picture in a framed box of this width (16:9); it can be clicked.
pub fn framed(ui: &mut egui::Ui, t: &TextureHandle, width: f32) -> egui::Response {
    use egui::{pos2, Rect, Sense, Stroke, Vec2};
    let (r, resp) = ui.allocate_exact_size(Vec2::new(width, width * 9.0 / 16.0), Sense::click());
    ui.painter().rect(r, 4.0, egui::Color32::from_rgb(0x0e, 0x15, 0x1e), Stroke::new(1.0_f32, egui::Color32::from_rgb(0x1e, 0x2b, 0x3b)), egui::StrokeKind::Inside);
    ui.painter().image(t.id(), r.shrink(1.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
    resp
}

/// Draw a picture in a framed box of this width (16:9), with a tip on hover. A click opens it at
/// full size (as rendered, smaller only if the window is); a click, Escape or a click outside closes it.
pub fn show(ui: &mut egui::Ui, t: &TextureHandle, width: f32, tip: &str) {
    use egui::{Sense, Stroke};
    let resp = framed(ui, t, width);
    let id = egui::Id::new(("picture-full", t.id()));
    // SC_NETMON_PICTURE_FULL=1 (screenshots): the first picture shown opens full size
    static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let shot = std::env::var_os("SC_NETMON_PICTURE_FULL").is_some() && !SHOWN.swap(true, std::sync::atomic::Ordering::Relaxed);
    if resp.on_hover_text(format!("{tip}\nClick to see it full size")).on_hover_cursor(egui::CursorIcon::ZoomIn).clicked() || shot {
        ui.ctx().data_mut(|d| d.insert_temp(id, true));
    }
    if ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        let screen = ui.ctx().screen_rect().size() * 0.9;
        let size = t.size_vec2();
        let k = (screen.x / size.x).min(screen.y / size.y).min(1.0);
        let modal = egui::Modal::new(id.with("modal"))
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(0x0e, 0x15, 0x1e)).stroke(Stroke::new(1.0_f32, egui::Color32::from_rgb(0x2a, 0x3a, 0x4e))).corner_radius(6).inner_margin(10))
            .show(ui.ctx(), |ui| {
                let big = ui.add(egui::Image::new((t.id(), size * k)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::ZoomOut);
                ui.label(egui::RichText::new(tip).size(13.0).color(egui::Color32::from_rgb(0xd8, 0xe1, 0xec)));
                big.clicked()
            });
        if modal.inner || modal.should_close() {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
        }
    }
}
