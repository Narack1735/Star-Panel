//! The deck style (how the OpenDeck keys look), shared by the window and the plugin through one
//! small file: ~/.config/star-panel/deck-style (or %APPDATA%\star-panel\deck-style). The window's
//! "Deck style" menu, the Deck builder and every key's settings page write it; the plugin
//! watches it and restyles the deck. A key can also pick its own style (its "look" setting).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

/// (id, name shown to the user). The first is the default.
pub const STYLES: &[(&str, &str)] = &[("mfd", "Industrial"), ("steel", "Cockpit steel"), ("hud", "Glass HUD"), ("crt", "Retro CRT"), ("modern", "Modern")];

pub fn file() -> PathBuf {
    crate::dirs::config().join("deck-style")
}

pub fn valid(s: &str) -> bool {
    STYLES.iter().any(|(id, _)| *id == s)
}

pub fn name(id: &str) -> &'static str {
    STYLES.iter().find(|(i, _)| *i == id).map(|(_, n)| *n).unwrap_or(STYLES[0].1)
}

/// The deck-wide style (re-read only when the file changes).
pub fn current() -> String {
    static CACHE: Mutex<Option<(Option<SystemTime>, String)>> = Mutex::new(None);
    let f = file();
    let mtime = std::fs::metadata(&f).and_then(|m| m.modified()).ok();
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, s)) = c.as_ref() {
        if *t == mtime {
            return s.clone();
        }
    }
    let s = std::fs::read_to_string(&f).map(|s| s.trim().to_string()).ok().filter(|s| valid(s)).unwrap_or_else(|| STYLES[0].0.to_string());
    *c = Some((mtime, s.clone()));
    s
}

pub fn set(id: &str) {
    if !valid(id) {
        return;
    }
    let _ = crate::dirs::save(&file(), id);
}

/// The style one key uses: its own pick, or the deck's.
pub fn for_key(look: &str) -> String {
    if valid(look) { look.to_string() } else { current() }
}
