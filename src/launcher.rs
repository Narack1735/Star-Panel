//! Starting the RSI Launcher with the game's telemetry switched on (Windows).
//!
//! The setting in the user's environment (setup.rs) only reaches programs started after it was made,
//! by a program that knows it. A launcher left in the tray, or opened by something that was running
//! before, starts the game without it. Started from here it always has it.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, RRF_RT_REG_SZ,
};

const EXE: &str = "RSI Launcher.exe";

fn kept() -> PathBuf {
    crate::dirs::config().join("launcher-path.txt")
}

/// Is the launcher open (or in the tray)? Remembers where it is.
pub fn running() -> bool {
    let Some((_, path)) = crate::win::find_process(EXE) else { return false };
    if let Some(p) = path.filter(|p| std::fs::read_to_string(kept()).ok().as_deref() != Some(&*p.to_string_lossy())) {
        let _ = crate::dirs::save(&kept(), p.to_string_lossy().as_bytes());
    }
    true
}

/// Where the launcher is: where it was seen running, as Windows has it installed, or the usual place.
pub fn find() -> Option<PathBuf> {
    let seen = std::fs::read_to_string(kept()).ok().map(|s| PathBuf::from(s.trim()));
    let usual = ["ProgramFiles", "ProgramW6432"].iter().filter_map(std::env::var_os).map(|d| Path::new(&d).join("Roberts Space Industries").join("RSI Launcher").join(EXE));
    seen.into_iter().chain(installed()).chain(usual).find(|p| p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(EXE)))
}

/// The launcher in Windows' list of installed programs.
fn installed() -> Vec<PathBuf> {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let list = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
    let mut out = Vec::new();
    for (root, view) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, KEY_WOW64_64KEY)] {
        unsafe {
            let mut key: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(root, list.as_ptr(), 0, KEY_READ | view, &mut key) != 0 {
                continue;
            }
            for i in 0.. {
                let (mut name, mut len) = ([0u16; 256], 256u32);
                if RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                    break;
                }
                let value = |v: &str| -> Option<String> {
                    let (mut buf, mut size) = ([0u16; 1024], 2048u32);
                    let r = RegGetValueW(key, name.as_ptr(), wide(v).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size);
                    (r == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).clamp(1, 1024) - 1]))
                };
                if !value("DisplayName").is_some_and(|n| n.starts_with("RSI Launcher")) {
                    continue;
                }
                // "C:\...\RSI Launcher.exe,0" or the folder
                let icon = value("DisplayIcon").map(|s| PathBuf::from(s.trim_matches('"').rsplit_once(',').map(|(p, _)| p.to_string()).unwrap_or(s.clone()).trim_matches('"')));
                out.extend(icon);
                out.extend(value("InstallLocation").filter(|s| !s.is_empty()).map(|s| PathBuf::from(s.trim_matches('"')).join(EXE)));
            }
            RegCloseKey(key);
        }
    }
    out
}

/// Start it with telemetry on. Only of use while it isn't running: a second one just shows the first.
pub fn start() -> Result<(), String> {
    if running() {
        return Err("the RSI Launcher is still running: right-click its icon next to the clock and choose Quit".into());
    }
    let exe = find().ok_or("couldn't find the RSI Launcher. Start it yourself, then Star-Panel knows where it is next time")?;
    let mut c = Command::new(&exe);
    c.env(crate::setup::VAR, "true").current_dir(exe.parent().unwrap_or(Path::new("."))).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match c.spawn() {
        Ok(_) => Ok(()),
        // set to run as administrator: only the shell can ask for that (the setting then comes from the user's environment)
        Err(e) if e.raw_os_error() == Some(740) => Command::new("cmd").args(["/C", "start", ""]).arg(&exe).env(crate::setup::VAR, "true").spawn().map(|_| ()).map_err(|e| e.to_string()),
        Err(e) => Err(format!("couldn't start it: {e}")),
    }
}
