//! First-run setup: turn on the game's local telemetry service for the user.
//!
//! Star Citizen only starts its Game Telemetry server when the environment variable
//! GRPC_CLIENT_SERVER_ENABLED=true is set for it. The window checks this at startup and sets
//! it if it's missing, then says so (with an Undo):
//!
//! * Windows: the user's environment (HKCU\Environment), then a WM_SETTINGCHANGE broadcast so
//!   programs started afterwards see it. No admin rights needed.
//! * Linux (Wine): the game prefix's user.reg [Environment] section. The file is only edited
//!   while that prefix's wineserver is NOT running (Wine rewrites the file from memory when it
//!   exits), and a backup is kept as user.reg.star-panel.bak. If the game is running, the
//!   change waits until it's closed.
//!
//! Either way the launcher and game read the value when they start, so they need a restart.
//!
//! Only before 5.0: from 5.0 the game has its own switch (Options > FOIP, at the bottom, or
//! server.game.telemetry.enabled in user.cfg, as CIG documents it), so with only 5.0 or later
//! installed Star-Panel changes nothing on the PC.

use std::time::{Duration, Instant};

pub const VAR: &str = "GRPC_CLIENT_SERVER_ENABLED";
const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Already set before we looked.
    AlreadyOn,
    /// We just set it: the launcher and game need a restart.
    Enabled,
    /// Couldn't do it yet (e.g. the Wine prefix is in use); retried automatically.
    #[cfg_attr(windows, allow(dead_code))]
    Waiting(String),
    /// Couldn't do it at all.
    Failed(String),
    /// Undone by the user.
    Undone,
    /// Every installed game has its own switch (5.0 and later): nothing to set.
    NotNeeded,
}

pub struct Setup {
    pub state: State,
    pub dismissed: bool,
    last_try: Instant,
}

impl Setup {
    pub fn run() -> Self {
        // the demo (SC_NETMON_DEMO, for pictures of the window) saves nothing: it leaves the game's
        // Wine prefix alone too
        let demo = std::env::var_os("SC_NETMON_DEMO").is_some();
        let state = if !demo && crate::game_install::needs_variable() { ensure() } else { State::NotNeeded };
        Setup { state, dismissed: false, last_try: Instant::now() }
    }

    /// Retry while waiting (e.g. until the game is closed).
    pub fn tick(&mut self) {
        if matches!(self.state, State::Waiting(_)) && self.last_try.elapsed() >= RETRY {
            self.last_try = Instant::now();
            self.state = ensure();
            if self.state == State::AlreadyOn {
                self.state = State::Enabled; // it went from off to on while we watched
            }
        }
    }

    pub fn undo(&mut self) {
        self.state = match remove() {
            Ok(()) => State::Undone,
            Err(e) => State::Failed(e),
        };
    }

    /// Is the setting there now? (None: can't tell)
    pub fn is_set() -> Option<bool> {
        #[cfg(windows)]
        return imp::is_on().ok();
        #[cfg(unix)]
        Some(imp::with_value(&std::fs::read_to_string(imp::prefix()?.join("user.reg")).ok()?).is_none())
    }

    /// Banner text, if there's something to say.
    pub fn banner(&self) -> Option<(String, bool)> {
        if self.dismissed {
            return None;
        }
        match &self.state {
            State::AlreadyOn | State::NotNeeded => None,
            State::Enabled => Some((
                "Star Citizen telemetry is now enabled. Fully close the RSI Launcher (including its tray icon) and the game, then start them again. On the 5.0 PTU, also turn on Game Telemetry at the bottom of Options > FOIP in the game.".into(),
                true,
            )),
            State::Waiting(why) => Some((why.clone(), false)),
            State::Failed(e) => Some((format!("Couldn't enable Star Citizen telemetry: {e}"), false)),
            State::Undone => Some(("Telemetry setting removed. Restart the RSI Launcher and the game for it to take effect.".into(), false)),
        }
    }
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod imp {
    use super::VAR;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open(write: bool) -> Result<HKEY, String> {
        let mut key: HKEY = std::ptr::null_mut();
        let sub = wide("Environment");
        let access = if write { KEY_READ | KEY_WRITE } else { KEY_READ };
        let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, access, &mut key) };
        if r == 0 { Ok(key) } else { Err(format!("can't open HKCU\\Environment (error {r})")) }
    }

    pub fn is_on() -> Result<bool, String> {
        let key = open(false)?;
        let name = wide(VAR);
        let mut buf = [0u16; 64];
        let mut size = (buf.len() * 2) as u32;
        let r = unsafe { RegQueryValueExW(key, name.as_ptr(), std::ptr::null(), std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) };
        unsafe { RegCloseKey(key) };
        if r != 0 {
            return Ok(false);
        }
        let n = (size as usize / 2).min(buf.len());
        let v = String::from_utf16_lossy(&buf[..n]);
        Ok(v.trim_end_matches('\0').trim().eq_ignore_ascii_case("true"))
    }

    fn broadcast() {
        let env = wide("Environment");
        let mut result = 0usize;
        unsafe {
            SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, env.as_ptr() as isize, SMTO_ABORTIFHUNG, 3000, &mut result);
        }
    }

    pub fn set() -> Result<(), String> {
        let key = open(true)?;
        let name = wide(VAR);
        let data = wide("true");
        let r = unsafe { RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
        unsafe { RegCloseKey(key) };
        if r != 0 {
            return Err(format!("can't write the setting (error {r})"));
        }
        broadcast();
        Ok(())
    }

    pub fn remove() -> Result<(), String> {
        let key = open(true)?;
        let name = wide(VAR);
        let r = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        unsafe { RegCloseKey(key) };
        if r != 0 && r != 2 {
            return Err(format!("can't remove the setting (error {r})"));
        }
        broadcast();
        Ok(())
    }
}

#[cfg(windows)]
pub fn ensure() -> State {
    match imp::is_on() {
        Ok(true) => State::AlreadyOn,
        Ok(false) => match imp::set() {
            Ok(()) => State::Enabled,
            Err(e) => State::Failed(e),
        },
        Err(e) => State::Failed(e),
    }
}

#[cfg(windows)]
fn remove() -> Result<(), String> {
    imp::remove()
}

// ---------------------------------------------------------------- Linux (Wine prefix)

#[cfg(unix)]
mod imp {
    use super::VAR;
    use std::path::{Path, PathBuf};

    /// The game's Wine prefix: from the running game's path (…/<prefix>/drive_c/…), else the
    /// usual Lutris location.
    pub fn prefix() -> Option<PathBuf> {
        let from_game = crate::find_game().and_then(|g| g.exe).and_then(|exe| {
            exe.ancestors().find(|a| a.file_name().map(|n| n == "drive_c").unwrap_or(false)).and_then(|d| d.parent().map(Path::to_path_buf))
        });
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        from_game
            .into_iter()
            .chain([home.join("Games/star-citizen")])
            .find(|p| p.join("user.reg").is_file())
    }

    /// Is a wineserver running for this prefix? (Then user.reg must not be edited.)
    pub fn prefix_busy(prefix: &Path) -> bool {
        let Ok(rd) = std::fs::read_dir("/proc") else { return true };
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().parse::<u32>().is_err() {
                continue;
            }
            let comm = std::fs::read_to_string(e.path().join("comm")).unwrap_or_default();
            if comm.trim() != "wineserver" {
                continue;
            }
            // which prefix? WINEPREFIX in its environment; unknown counts as busy
            let env = std::fs::read(e.path().join("environ")).unwrap_or_default();
            let wp = env
                .split(|b| *b == 0)
                .filter_map(|kv| std::str::from_utf8(kv).ok())
                .find_map(|kv| kv.strip_prefix("WINEPREFIX="))
                .map(|p| PathBuf::from(p.trim_end_matches('/')));
            match wp {
                Some(p) if p != prefix => continue,
                _ => return true,
            }
        }
        false
    }

    /// user.reg text with the value set (or None if it's already "true").
    pub fn with_value(reg: &str) -> Option<String> {
        let line = format!("\"{VAR}\"=\"true\"");
        let mut out = String::with_capacity(reg.len() + 64);
        let mut in_env = false;
        let mut done = false;
        let mut lines = reg.lines().peekable();
        while let Some(l) = lines.next() {
            if l.starts_with('[') {
                if in_env && !done {
                    // end of [Environment] without our value: add it before the next section
                    while out.ends_with("\n\n") {
                        out.pop();
                    }
                    out.push_str(&line);
                    out.push_str("\n\n");
                    done = true;
                }
                in_env = l.starts_with("[Environment]");
            }
            if in_env && l.starts_with(&format!("\"{VAR}\"=")) {
                if l == line {
                    return None;
                }
                out.push_str(&line);
                out.push('\n');
                done = true;
                continue;
            }
            out.push_str(l);
            out.push('\n');
        }
        if !done {
            if in_env {
                out.push_str(&line);
                out.push('\n');
            } else {
                out.push_str(&format!("\n[Environment]\n{line}\n"));
            }
        }
        Some(out)
    }

    pub fn without_value(reg: &str) -> String {
        let mut in_env = false;
        let mut out = String::with_capacity(reg.len());
        for l in reg.lines() {
            if l.starts_with('[') {
                in_env = l.starts_with("[Environment]");
            }
            if in_env && l.starts_with(&format!("\"{VAR}\"=")) {
                continue;
            }
            out.push_str(l);
            out.push('\n');
        }
        out
    }

    pub fn write(prefix: &Path, text: &str) -> Result<(), String> {
        let reg = prefix.join("user.reg");
        let _ = std::fs::copy(&reg, prefix.join("user.reg.star-panel.bak"));
        let tmp = prefix.join("user.reg.star-panel.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &reg).map_err(|e| e.to_string())
    }
}

#[cfg(unix)]
pub fn ensure() -> State {
    let Some(prefix) = imp::prefix() else {
        return State::Failed("couldn't find the Star Citizen Wine prefix (looked for ~/Games/star-citizen)".into());
    };
    let Ok(reg) = std::fs::read_to_string(prefix.join("user.reg")) else {
        return State::Failed(format!("can't read {}", prefix.join("user.reg").display()));
    };
    let Some(new) = imp::with_value(&reg) else { return State::AlreadyOn };
    if imp::prefix_busy(&prefix) {
        return State::Waiting("Star Citizen telemetry isn't enabled yet. Close the game and the RSI Launcher, and Star-Panel will turn it on for you.".into());
    }
    match imp::write(&prefix, &new) {
        Ok(()) => State::Enabled,
        Err(e) => State::Failed(e),
    }
}

#[cfg(unix)]
fn remove() -> Result<(), String> {
    let prefix = imp::prefix().ok_or("couldn't find the Wine prefix")?;
    if imp::prefix_busy(&prefix) {
        return Err("close the game and the RSI Launcher first, then press Undo again".into());
    }
    let reg = std::fs::read_to_string(prefix.join("user.reg")).map_err(|e| e.to_string())?;
    imp::write(&prefix, &imp::without_value(&reg))
}

/// Windows: set, read back and remove the real value. Changes HKCU, so it's opt-in
/// (run under Wine in a scratch prefix: cargo test --target x86_64-pc-windows-gnu -- --ignored).
#[cfg(all(test, windows))]
mod win_tests {
    #[test]
    #[ignore]
    fn registry_round_trip() {
        let _ = super::imp::remove();
        assert_eq!(super::imp::is_on(), Ok(false));
        assert_eq!(super::ensure(), super::State::Enabled);
        assert_eq!(super::imp::is_on(), Ok(true));
        assert_eq!(super::ensure(), super::State::AlreadyOn);
        super::remove().unwrap();
        assert_eq!(super::imp::is_on(), Ok(false));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::imp::{with_value, without_value};

    const REG: &str = "WINE REGISTRY Version 2\n\n[Console] 1\n\"A\"=\"1\"\n\n[Environment] 1796512153\n#time=1dd\n\"TEMP\"=\"C:\\\\x\"\n\n[Software] 2\n\"B\"=\"2\"\n";

    #[test]
    fn adds_inside_environment() {
        let out = with_value(REG).expect("changed");
        let env = out.split("[Environment]").nth(1).unwrap().split("[Software]").next().unwrap();
        assert!(env.contains("\"GRPC_CLIENT_SERVER_ENABLED\"=\"true\""), "{out}");
        assert!(out.contains("[Software] 2\n\"B\"=\"2\""));
        assert!(with_value(&out).is_none(), "second run changes nothing");
        assert_eq!(without_value(&out).matches("GRPC_CLIENT").count(), 0);
    }

    #[test]
    fn fixes_a_wrong_value_and_adds_missing_section() {
        let wrong = REG.replace("\"TEMP\"", "\"GRPC_CLIENT_SERVER_ENABLED\"=\"false\"\n\"TEMP\"");
        let out = with_value(&wrong).unwrap();
        assert_eq!(out.matches("GRPC_CLIENT_SERVER_ENABLED").count(), 1);
        assert!(out.contains("\"GRPC_CLIENT_SERVER_ENABLED\"=\"true\""));
        let none = "WINE REGISTRY Version 2\n\n[Console] 1\n\"A\"=\"1\"\n";
        assert!(with_value(none).unwrap().contains("[Environment]\n\"GRPC_CLIENT_SERVER_ENABLED\"=\"true\""));
    }
}
