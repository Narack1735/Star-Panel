//! Patch awareness. Watches the game's build_manifest.id (next to Game.log) and, when the
//! version changes, says what may now be out of date: ship names and Auto-profile ship types
//! come from your game-data export (tools/gen_names.py), which a patch can leave behind.
//! Key bindings need nothing: actionmaps.xml is re-read whenever the game rewrites it.
//!
//! The last acknowledged version is kept in ~/.config/star-panel/game-build.txt.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

const CHECK_EVERY: Duration = Duration::from_secs(15);

fn config_file() -> PathBuf {
    crate::dirs::config().join("game-build.txt")
}

/// "4.10.201.48085 (sc-alpha-4.10.0)" from a build_manifest.id.
pub fn parse_manifest(text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    let d = &v["Data"];
    let version = d["Version"].as_str()?;
    Some(match d["Branch"].as_str() {
        Some(b) if !b.is_empty() => format!("{version} ({b})"),
        _ => version.to_string(),
    })
}

/// Where the names table, the generator and the game-data export live, if this is a source
/// checkout (sc-netmon/target/release/star-panel, with ../records next to the source folder).
struct Sources {
    script: PathBuf,
    records: PathBuf,
    ini: PathBuf,
    outputs: Vec<PathBuf>,
}

fn sources() -> Option<Sources> {
    let exe = std::env::current_exe().ok()?;
    let project = exe.parent()?.parent()?.parent()?.to_path_buf(); // target/release/.. /..
    let data = project.parent()?.to_path_buf();
    let s = Sources {
        script: project.join("tools/gen_names.py"),
        records: data.join("records"),
        ini: data.join("Data/Localization/english/global.ini"),
        outputs: vec![
            exe.with_file_name("names.tsv"),
            crate::dirs::opendeck().join("plugins").join("com.scforge.netmon.sdPlugin").join("bin").join("names.tsv"),
        ],
    };
    (s.script.exists() && s.records.is_dir() && s.ini.exists()).then_some(s)
}

pub struct Patch {
    acknowledged: Option<String>,
    current: Option<String>,
    changed_at: Option<SystemTime>,
    last_check: Option<Instant>,
    status: Arc<Mutex<String>>,
}

impl Patch {
    pub fn new() -> Self {
        let acknowledged = std::fs::read_to_string(config_file()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        Patch { acknowledged, current: None, changed_at: None, last_check: None, status: Arc::new(Mutex::new(String::new())) }
    }

    /// Cheap to call every frame; looks at the disk every 15 s.
    pub fn tick(&mut self) {
        if self.last_check.map(|t| t.elapsed() < CHECK_EVERY).unwrap_or(false) {
            return;
        }
        self.last_check = Some(Instant::now());
        let log = crate::default_log(crate::find_game().as_ref());
        let Some(manifest) = log.parent().map(|d| d.join("build_manifest.id")) else { return };
        let Some(build) = std::fs::read_to_string(&manifest).ok().and_then(|t| parse_manifest(&t)) else { return };
        if self.acknowledged.is_none() {
            // first run: remember this build quietly
            self.acknowledged = Some(build.clone());
            save(&build);
        }
        if self.current.as_deref() != Some(build.as_str()) {
            self.changed_at = std::fs::metadata(&manifest).and_then(|m| m.modified()).ok();
        }
        self.current = Some(build);
    }

    /// The banner text while a new build hasn't been acknowledged.
    pub fn notice(&self) -> Option<String> {
        let (old, new) = (self.acknowledged.as_ref()?, self.current.as_ref()?);
        if old == new {
            return None;
        }
        let status = self.status.lock().map(|s| s.clone()).unwrap_or_default();
        if !status.is_empty() {
            return Some(status);
        }
        let export_old = match (sources().and_then(|s| std::fs::metadata(&s.records).and_then(|m| m.modified()).ok()), self.changed_at) {
            (Some(export), Some(patch)) => export < patch,
            _ => false,
        };
        let mut msg = format!("Star Citizen updated from {old} to {new}. Ship names and Auto-profile ship types may be missing new ships. ");
        if export_old {
            msg.push_str("Your game-data export is older than the patch: re-export records and global.ini, then rebuild names. ");
        }
        msg.push_str("Key bindings are re-read automatically.");
        Some(msg)
    }

    pub fn can_rebuild(&self) -> bool {
        sources().is_some()
    }

    /// Run tools/gen_names.py in the background; the table is written next to this program and
    /// the OpenDeck plugin, where it replaces the built-in one at their next start.
    pub fn rebuild_names(&mut self) {
        let Some(src) = sources() else { return };
        let status = Arc::clone(&self.status);
        if let Ok(mut s) = status.lock() {
            *s = "Rebuilding ship names…".into();
        }
        std::thread::spawn(move || {
            let mut out_msg = String::new();
            for out in &src.outputs {
                if !out.parent().map(|p| p.is_dir()).unwrap_or(false) {
                    continue;
                }
                let r = std::process::Command::new(if cfg!(windows) { "python" } else { "python3" }).arg("-I").arg(&src.script).arg(&src.records).arg(&src.ini).arg(out).output();
                match r {
                    Ok(o) if o.status.success() => out_msg = String::from_utf8_lossy(&o.stdout).trim().to_string(),
                    Ok(o) => {
                        out_msg = format!("Rebuilding names failed: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or(""));
                        break;
                    }
                    Err(e) => {
                        out_msg = format!("Rebuilding names failed: {e}");
                        break;
                    }
                }
            }
            if let Ok(mut s) = status.lock() {
                *s = if out_msg.starts_with("Rebuilding") { out_msg } else { format!("Names rebuilt ({out_msg}). Restart this window and OpenDeck to use them, then Dismiss.") };
            }
        });
    }

    /// The user has seen it: remember this build.
    pub fn dismiss(&mut self) {
        if let Some(c) = &self.current {
            save(c);
            self.acknowledged = Some(c.clone());
        }
        if let Ok(mut s) = self.status.lock() {
            s.clear();
        }
    }
}

fn save(build: &str) {
    let _ = crate::dirs::save(&config_file(), build);
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_manifest() {
        let t = r#"{ "Data": { "Branch": "sc-alpha-4.10.0", "Version": "4.10.201.48085", "Tag": "public" } }"#;
        assert_eq!(super::parse_manifest(t).as_deref(), Some("4.10.201.48085 (sc-alpha-4.10.0)"));
        assert_eq!(super::parse_manifest("nope"), None);
    }
}
