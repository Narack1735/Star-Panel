//! The harvestable map inside Star-Panel's own window (Windows): the Map pill, or a Map button,
//! shows it below the top bar. It's a WebView2 placed inside the window and moved to where the
//! view is, each frame. Nothing egui draws can go over it, so it hides while a menu or a dialog
//! is open on top of it.
//!
//! Elsewhere (Linux: wry can only put a web view inside an X11 window, and most desktops are
//! Wayland now) the map keeps its own window (star-panel-map), as before.
//!
//! Anything that goes wrong is said in the view, with the map in the browser to fall back on, and
//! written to <data folder>/logs/map.log.

use eframe::egui::{self, Rect};

/// Whether the map is shown inside the window on this system.
pub const INSIDE: bool = cfg!(windows);

#[cfg_attr(not(windows), allow(dead_code))]
pub fn log(what: &str) {
    let file = crate::dirs::data().join("logs").join("map.log");
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    // the last 200 lines are plenty
    let keep: Vec<&str> = old.lines().rev().take(199).collect::<Vec<_>>().into_iter().rev().collect();
    let line = format!("{} {}", crate::session::clock(crate::now_secs()), what);
    let _ = crate::dirs::save_cache(&file, format!("{}{}\n", if keep.is_empty() { String::new() } else { keep.join("\n") + "\n" }, line));
}

#[derive(Default)]
pub struct MapView {
    pub open: bool,
    /// a place asked for, waiting for the web view
    want: Option<Option<String>>,
    /// where the view is this frame (window points), if it's on screen
    area: Option<Rect>,
    /// what went wrong, said in the view
    problem: Option<String>,
    /// a menu, popup or dialog was open last frame: Escape is for closing that, not the map
    overlay: bool,
    #[cfg(windows)]
    web: Option<inside::Web>,
}

impl MapView {
    pub fn new(open: bool) -> Self {
        MapView { open, ..Default::default() }
    }

    /// Before drawing: did a Map button ask for the map? (Then it's open.)
    pub fn poll(&mut self) -> bool {
        let Some(w) = crate::resources::take_map_request() else { return false };
        self.open = true;
        self.want = Some(w);
        true
    }

    /// The view, in the window's central area.
    pub fn view(&mut self, ui: &mut egui::Ui) {
        if !self.overlay && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            return;
        }
        let r = ui.available_rect_before_wrap();
        ui.allocate_rect(r, egui::Sense::hover());
        // shows only until the page is drawn over it, or if it can't be
        let p = ui.painter();
        p.text(r.center(), egui::Align2::CENTER_CENTER, if self.problem.is_some() { "" } else { "Loading the map…" }, egui::FontId::proportional(16.0), egui::Color32::from_gray(140));
        if let Some(why) = self.problem.clone() {
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(r.shrink(40.0)), |ui| {
                ui.label(egui::RichText::new("The map can't be shown in this window.").size(18.0));
                ui.add(egui::Label::new(egui::RichText::new(&why).size(13.0)).wrap());
                ui.add_space(8.0);
                if ui.button("Open it in my browser").clicked() {
                    crate::resources::open_map_in_browser(None);
                }
                ui.add(egui::Label::new(egui::RichText::new(format!("Details are kept in {}", crate::dirs::data().join("logs").join("map.log").display())).size(11.5)).wrap());
            });
            self.area = None;
            return;
        }
        self.area = Some(r);
    }

    /// After everything is drawn: create, move, show or hide the web view.
    #[allow(unused_variables)]
    pub fn sync(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        self.overlay = ctx.memory(|m| m.areas().visible_layer_ids().into_iter().any(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground)));
        let area = self.area.take().filter(|_| self.open);
        #[cfg(windows)]
        {
            let Some(r) = area else {
                if let Some(w) = &self.web {
                    w.show(false);
                }
                return;
            };
            if self.web.is_none() && self.problem.is_none() {
                match inside::Web::new(frame) {
                    Ok(w) => self.web = Some(w),
                    Err(e) => {
                        log(&format!("the map view couldn't start: {e}"));
                        self.problem = Some(e);
                        return;
                    }
                }
            }
            let Some(w) = &self.web else { return };
            if let Some(Some(place)) = self.want.take() {
                w.go(&crate::resources::map_id(&place));
            }
            // a menu, a dialog or a tooltip over the map: the map can't be under it, so it steps aside
            let covered = ctx.memory(|m| {
                m.areas().visible_layer_ids().into_iter().any(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground | egui::Order::Tooltip) && m.area_rect(l.id).is_some_and(|a| a.intersects(r)))
            });
            w.place(r, ctx.pixels_per_point());
            w.show(!covered);
        }
        #[cfg(not(windows))]
        {
            // not used: the map has its own window here
            let _ = (area, self.want.take());
        }
    }
}

#[cfg(windows)]
mod inside {
    use eframe::egui::Rect;
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::{WebContext, WebView, WebViewBuilder};

    pub struct Web {
        view: WebView,
        _context: WebContext,
        shown: std::cell::Cell<Option<bool>>,
        at: std::cell::Cell<Option<[i32; 4]>>,
    }

    impl Web {
        pub fn new(frame: &eframe::Frame) -> Result<Web, String> {
            let page = crate::resources::map_page().ok_or("the map page couldn't be written to the cache folder")?;
            let url = crate::resources::file_url(&page);
            let mut context = WebContext::new(Some(crate::dirs::data().join("webview")));
            let script = format!("{}\n{}", crate::resources::map_data_script(), crate::resources::map_popup_script());
            let view = WebViewBuilder::new_with_web_context(&mut context)
                .with_url(&url)
                .with_initialization_script(&script)
                .with_devtools(false)
                .with_visible(false)
                .build_as_child(frame)
                .map_err(|e| format!("Windows' web view (WebView2) didn't start: {e}. It comes with Windows 11, and with Microsoft Edge on Windows 10."))?;
            super::log(&format!("map view started: {url}"));
            Ok(Web { view, _context: context, shown: Default::default(), at: Default::default() })
        }

        /// Only tells the web view when something changed: it's a window of its own.
        pub fn place(&self, r: Rect, ppp: f32) {
            let at = [(r.left() * ppp).round() as i32, (r.top() * ppp).round() as i32, (r.width() * ppp).round().max(1.0) as i32, (r.height() * ppp).round().max(1.0) as i32];
            if self.at.get() != Some(at) {
                self.at.set(Some(at));
                let b = wry::Rect { position: PhysicalPosition::new(at[0], at[1]).into(), size: PhysicalSize::new(at[2] as u32, at[3] as u32).into() };
                if let Err(e) = self.view.set_bounds(b) {
                    super::log(&format!("set_bounds: {e}"));
                }
            }
        }

        pub fn show(&self, on: bool) {
            if self.shown.get() != Some(on) {
                self.shown.set(Some(on));
                let _ = self.view.set_visible(on);
                if !on {
                    // the keyboard back to Star-Panel
                    let _ = self.view.focus_parent();
                }
            }
        }

        pub fn go(&self, place: &str) {
            let js = format!("location.hash = {};", serde_json::to_string(&format!("body={place}")).unwrap_or_default());
            let _ = self.view.evaluate_script(&js);
        }
    }
}
