//! Keeps the OpenDeck plugin in step with the window. They're one program in two places, and
//! updating Star-Panel can leave the plugin behind. Options > Deck puts it in the first time.
//! When the installed plugin is older than this window, the window says so and can copy the new
//! one in. Placed keys and their settings live in OpenDeck's profiles and aren't touched.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

const ID: &str = "com.scforge.netmon.sdPlugin";
const EXE: &str = if cfg!(windows) { "star-panel.exe" } else { "star-panel" };
/// Keycap sets: inside the plugin folder, or (Windows package, source folder) in data/ beside it.
const KEYCAPS: [&str; 5] = ["mfd", "mfd_steel", "mfd_hud", "mfd_crt", "mfd_modern"];
const LOOK_EVERY: Duration = Duration::from_secs(3);

fn installed_dir() -> PathBuf {
    crate::dirs::opendeck().join("plugins").join(ID)
}

fn version_in(plugin: &Path) -> Option<String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(plugin.join("manifest.json")).ok()?).ok()?;
    Some(v["Version"].as_str()?.to_string())
}

/// The plugin folder that came with this program (of this version), and the folder it's in.
fn shipped() -> Option<(PathBuf, PathBuf)> {
    let exe = std::env::current_exe().ok()?;
    // beside the program (packages, the Linux install), or the source folder (target/release)
    exe.ancestors().skip(1).take(4).map(Path::to_path_buf).find_map(|root| {
        let p = root.join("opendeck").join(ID);
        (version_in(&p).as_deref() == Some(crate::update::RUNNING)).then_some((p, root))
    })
}

#[derive(Default)]
pub struct Plugin {
    looked: Option<Instant>,
    /// the installed plugin's version, when it's older than this window
    pub behind: Option<String>,
    /// the new one is at hand, so the button can work
    pub can_update: bool,
    pub opendeck_running: bool,
    /// what the button did: text, worked
    pub result: Option<(String, bool)>,
    pub dismissed: bool,
}

/// Where the plugin stands, for Options > Deck.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// OpenDeck hasn't been run here (it makes its folder on its first start)
    NoOpenDeck,
    /// not installed; the one to install is at hand, or isn't
    Missing(bool),
    /// installed, this version
    There(String),
}

pub fn place() -> Place {
    if !crate::dirs::opendeck().is_dir() {
        return Place::NoOpenDeck;
    }
    match version_in(&installed_dir()) {
        Some(v) => Place::There(v),
        None => Place::Missing(shipped().is_some()),
    }
}

/// Put the plugin in for the first time. OpenDeck may be open: it finds it when it starts again.
pub fn install() -> Result<String, String> {
    put_in()?;
    Ok("The OpenDeck plugin is installed. Restart OpenDeck, then find the keys under Star-Panel in its list.".into())
}

fn put_in() -> Result<(), String> {
    let (plugin, root) = shipped().ok_or("the plugin isn't beside this program; unpack the whole download and start Star-Panel from there")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    copy_in(&plugin, &root, &exe, &installed_dir()).map_err(|e| e.to_string())
}

impl Plugin {
    /// Cheap to call every frame; looks at the disk every few seconds.
    pub fn tick(&mut self) {
        if self.dismissed || self.looked.is_some_and(|t| t.elapsed() < LOOK_EVERY) {
            return;
        }
        self.looked = Some(Instant::now());
        self.behind = version_in(&installed_dir()).filter(|v| crate::update::newer(crate::update::RUNNING, v));
        if self.behind.is_some() {
            self.can_update = shipped().is_some();
            self.opendeck_running = crate::deckbuild::opendeck_running();
        }
    }

    /// Copy the new plugin in (OpenDeck must be closed: it keeps the old one running).
    pub fn update(&mut self) {
        self.looked = None;
        self.result = Some(match do_update() {
            Ok(()) => (format!("The OpenDeck plugin is now {}. Start OpenDeck to use it; new keys are in its Star-Panel list.", crate::update::RUNNING), true),
            Err(e) => (format!("Couldn't update the OpenDeck plugin: {e}"), false),
        });
    }
}

fn do_update() -> Result<(), String> {
    if crate::deckbuild::opendeck_running() {
        return Err("close OpenDeck first".into());
    }
    put_in()?;
    // keys placed with actions a version has replaced, as the installers do; the plugin itself is
    // in place, so trouble here is only left for the Deck builder to offer again
    if let Err(e) = crate::deckbuild::migrate_deck() {
        eprintln!("star-panel: {e}");
    }
    Ok(())
}

/// The manifest goes last: cut short anywhere before it, the plugin still counts as old and the
/// update is offered again.
fn copy_in(plugin: &Path, root: &Path, exe: &Path, dest: &Path) -> std::io::Result<()> {
    copy_tree(plugin, dest, &|p| p != Path::new("manifest.json") && !p.starts_with("bin"))?;
    for set in KEYCAPS {
        let from = root.join("data").join(set);
        if from.is_dir() {
            // the pictures were PNG before 1.0.0: those go, so they don't take up the room twice
            for old in std::fs::read_dir(dest.join(set)).into_iter().flatten().flatten().map(|e| e.path()) {
                if old.extension().is_some_and(|x| x == "png") && from.join(old.file_name().unwrap_or_default()).with_extension("webp").exists() {
                    let _ = std::fs::remove_file(old);
                }
            }
            copy_tree(&from, &dest.join(set), &|p| p.extension().is_some_and(|x| x == "webp" || x == "png"))?;
        }
    }
    // up to 1.1.0 the map page lay beside the program; it's built in now
    let _ = std::fs::remove_file(dest.join("harvestable_map.html"));
    // Windows: the program needs WebView2's loader beside it (the map inside the window) or it
    // doesn't start at all, so the plugin's copy gets one too
    let loader = exe.with_file_name("WebView2Loader.dll");
    if loader.exists() {
        crate::dirs::save(&dest.join("bin").join("WebView2Loader.dll"), std::fs::read(&loader)?)?;
    }
    let bin = dest.join("bin").join(EXE);
    crate::dirs::save(&bin, std::fs::read(exe)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))?;
    }
    crate::dirs::save(&dest.join("manifest.json"), std::fs::read(plugin.join("manifest.json"))?)
}

/// Copy a folder's files over another's; `take` sees each path from `from` down.
fn copy_tree(from: &Path, to: &Path, take: &dyn Fn(&Path) -> bool) -> std::io::Result<()> {
    fn walk(base: &Path, sub: &Path, to: &Path, take: &dyn Fn(&Path) -> bool) -> std::io::Result<()> {
        for e in std::fs::read_dir(base.join(sub))? {
            let e = e?;
            let rel = sub.join(e.file_name());
            if e.path().is_dir() {
                walk(base, &rel, to, take)?;
            } else if take(&rel) {
                crate::dirs::save_cache(&to.join(&rel), std::fs::read(e.path())?)?;
            }
        }
        Ok(())
    }
    walk(from, Path::new(""), to, take)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_plugin_replaces_the_old_one() {
        let d = std::env::temp_dir().join(format!("sp-plugin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |p: &str, t: &str| crate::dirs::save_cache(&d.join(p), t).unwrap();
        let read = |p: &str| std::fs::read_to_string(d.join(p)).unwrap();
        // the Windows package's layout: keycaps in data/, the program at the top
        put("pkg/opendeck/P/manifest.json", r#"{"Version":"0.3.0"}"#);
        put("pkg/opendeck/P/pi/ship.html", "new settings page");
        put("pkg/data/mfd/visibility.webp", "new keycap");
        put("deck/mfd/visibility.png", "old keycap");
        put("deck/mfd/mine.png", "a picture of the user's own");
        put("pkg/data/mfd/notes.txt", "not a keycap");
        put("deck/harvestable_map.html", "the map page up to 1.1.0");
        put("pkg/app", "new program");
        put("pkg/WebView2Loader.dll", "the loader");
        put("deck/manifest.json", r#"{"Version":"0.2.0"}"#);
        put("deck/pi/ship.html", "old settings page");
        put(&format!("deck/bin/{EXE}"), "old program");
        let (root, dest) = (d.join("pkg"), d.join("deck"));
        assert_eq!(version_in(&dest).as_deref(), Some("0.2.0"));
        // cut short (the program can't be read): still the old version, so it's offered again
        assert!(copy_in(&root.join("opendeck/P"), &root, &d.join("missing"), &dest).is_err());
        assert_eq!(version_in(&dest).as_deref(), Some("0.2.0"));
        copy_in(&root.join("opendeck/P"), &root, &d.join("pkg/app"), &dest).unwrap();
        assert_eq!(version_in(&dest).as_deref(), Some("0.3.0"));
        assert_eq!(read("deck/pi/ship.html"), "new settings page");
        assert_eq!(read("deck/mfd/visibility.webp"), "new keycap");
        assert!(!d.join("deck/mfd/visibility.png").exists(), "the old picture goes");
        assert_eq!(read("deck/mfd/mine.png"), "a picture of the user's own");
        assert!(!d.join("deck/harvestable_map.html").exists());
        assert_eq!(read(&format!("deck/bin/{EXE}")), "new program");
        assert_eq!(read("deck/bin/WebView2Loader.dll"), "the loader", "the program can't start without it on Windows");
        assert!(!d.join("deck/mfd/notes.txt").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join("deck/bin").join(EXE)).unwrap().permissions().mode() & 0o111, 0o111, "it can be run");
        }
        // and into a place where there was none (Install plugin)
        let first = d.join("first");
        copy_in(&root.join("opendeck/P"), &root, &d.join("pkg/app"), &first).unwrap();
        assert_eq!(version_in(&first).as_deref(), Some("0.3.0"));
        assert!(first.join("mfd/visibility.webp").exists() && first.join("bin").join(EXE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn finds_the_plugin_in_the_source_folder() {
        // tests run from target/<...>/deps: the package's own plugin has this version
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("opendeck").join(ID);
        assert_eq!(version_in(&p).as_deref(), Some(crate::update::RUNNING));
        assert_eq!(version_in(Path::new("/nowhere")), None);
    }
}
