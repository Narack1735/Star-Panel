//! star-panel-map: the harvestable map in its own window (a built-in web view), so the map
//! opens inside Star-Panel instead of an external browser.
//!
//!     star-panel-map <harvestable_map.html> [place id] [extra-script.js]
//!
//! A separate small program so the main app never depends on a web engine (Linux: WebKitGTK,
//! Windows: WebView2). The optional script runs on every page load (star-panel passes the
//! refinery popup, built from data/sc-refinery-data.json, so the map file itself isn't patched).

use std::path::PathBuf;

use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::{WebContext, WebViewBuilder};

/// WebView2 keeps its files beside the program unless told otherwise, and fails where it can't write.
fn web_folder() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("LOCALAPPDATA").filter(|_| cfg!(windows))?);
    Some(d.join("star-panel").join("webview"))
}

fn file_url(p: &std::path::Path) -> String {
    // percent-encode what a path may contain that a URL can't
    let s = p.to_string_lossy().replace('\\', "/");
    // Windows' long form (\\?\C:\..., \\?\UNC\server\...) isn't an address any web view or browser takes
    let s = match s.strip_prefix("//?/") {
        Some(rest) => rest.strip_prefix("UNC/").map(|u| format!("//{u}")).unwrap_or_else(|| rest.to_string()),
        None => s,
    };
    let mut out = String::from(if s.starts_with("//") { "file:" } else if s.starts_with('/') { "file://" } else { "file:///" });
    for c in s.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '#' => out.push_str("%23"),
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            _ => out.push(c),
        }
    }
    out
}

fn main() -> wry::Result<()> {
    let mut args = std::env::args().skip(1);
    let Some(map) = args.next().map(PathBuf::from).filter(|p| p.exists()) else {
        eprintln!("usage: star-panel-map <harvestable_map.html> [place id] [script.js]");
        std::process::exit(2);
    };
    let place = args.next().filter(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ':'));
    let script = args.next().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut url = file_url(&std::fs::canonicalize(&map).unwrap_or(map));
    if let Some(p) = &place {
        url.push_str("#body=");
        url.push_str(p);
    }

    let event_loop = EventLoop::new();
    // the Star-Panel app icon, built in (title bar, taskbar, task switcher)
    let icon = image::load_from_memory(include_bytes!("../../packaging/linux/star-panel.png"))
        .ok()
        .map(|i| i.to_rgba8())
        .and_then(|i| { let (w, h) = i.dimensions(); tao::window::Icon::from_rgba(i.into_raw(), w, h).ok() });
    let window = WindowBuilder::new()
        .with_title("Star-Panel · Harvestable map")
        .with_window_icon(icon)
        .with_inner_size(tao::dpi::LogicalSize::new(1440.0, 900.0))
        .build(&event_loop)
        .expect("window");

    let mut context = WebContext::new(web_folder());
    let builder = WebViewBuilder::new_with_web_context(&mut context).with_url(&url).with_initialization_script(&script).with_devtools(false);
    #[cfg(not(target_os = "linux"))]
    let _webview = match builder.build(&window) {
        Ok(w) => w,
        Err(e) => {
            // no WebView2 on this PC (Windows 10 without Edge's runtime): the browser can show it too
            eprintln!("star-panel-map: {e}");
            let opened = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
            return opened.map(|_| ()).map_err(|_| e);
        }
    };
    #[cfg(target_os = "linux")]
    let _webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().expect("gtk box"))?
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::file_url;
    use std::path::Path;

    #[test]
    fn addresses_a_web_view_takes() {
        let u = |p: &str| file_url(Path::new(p));
        // what std::fs::canonicalize gives on Windows: until 1.1.0 this became file:////%3F/C:/...
        assert_eq!(u(r"\\?\C:\Star Panel\harvestable_map.html"), "file:///C:/Star%20Panel/harvestable_map.html");
        assert_eq!(u(r"\\?\UNC\nas\games\map.html"), "file://nas/games/map.html");
        assert_eq!(u(r"C:\a#b\map.html"), "file:///C:/a%23b/map.html");
        assert_eq!(u("/home/you/map.html"), "file:///home/you/map.html");
        // a real file, through the same step as main()
        let here = file_url(&std::fs::canonicalize("Cargo.toml").unwrap());
        assert!(here.starts_with("file:///") && !here.contains("%3F"), "{here}");
    }
}
