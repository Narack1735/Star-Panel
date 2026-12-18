//! Never quit without a word: what went wrong is written to <data folder>/logs/crash.log, and the
//! window says so in a message box on Windows (the program has no console there, so an error
//! printed to the terminal is seen by nobody).

use std::io::Write;

fn file() -> std::path::PathBuf {
    crate::dirs::data().join("logs").join("crash.log")
}

/// Add a line to the log (kept short: the last 100 entries).
pub fn log(what: &str) {
    let f = file();
    let old = std::fs::read_to_string(&f).unwrap_or_default();
    let keep: Vec<&str> = old.lines().rev().take(99).collect::<Vec<_>>().into_iter().rev().collect();
    let entry = format!("{} Star-Panel {}: {}", crate::session::clock(crate::now_secs()), crate::update::RUNNING, what.replace('\n', " / "));
    let mut text = keep.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(&entry);
    text.push('\n');
    let _ = crate::dirs::save_cache(&f, text);
}

/// A crash (a panic) is logged before the program ends, and shown when there's a window to show it.
pub fn install(show: bool) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
        let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        log(&format!("crashed: {what}{at}"));
        if show {
            tell(&format!("Star-Panel stopped because of an error:\n\n{what}\n\nThe details are in {}. Please send them with your report.", file().display()));
        }
        let _ = std::io::stderr().flush();
        before(info);
    }));
}

/// Say it to the user: a message box on Windows, the terminal elsewhere.
pub fn tell(what: &str) {
    eprintln!("star-panel: {what}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (text, title) = (w(what), w("Star-Panel"));
        unsafe {
            MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_log_keeps_the_last_hundred() {
        // the real log, but only appended to and trimmed; tests leave the user's folder as it was
        let f = super::file();
        let before = std::fs::read_to_string(&f).ok();
        for n in 0..105 {
            super::log(&format!("test line {n}\nsecond line"));
        }
        let t = std::fs::read_to_string(&f).unwrap();
        assert_eq!(t.lines().count(), 100);
        assert!(t.lines().last().unwrap().ends_with("test line 104 / second line"));
        match before {
            Some(b) => std::fs::write(&f, b).unwrap(),
            None => std::fs::remove_file(&f).unwrap(),
        }
    }
}
