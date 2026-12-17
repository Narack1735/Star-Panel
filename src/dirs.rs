//! Where Star-Panel keeps its files, per platform.
//!
//!            Linux                         Windows
//! config     ~/.config/star-panel           %APPDATA%\star-panel
//! cache      ~/.cache/star-panel            %LOCALAPPDATA%\star-panel\cache
//! data       ~/.local/share/star-panel      %LOCALAPPDATA%\star-panel
//! OpenDeck   ~/.config/opendeck            %APPDATA%\opendeck

use std::path::PathBuf;

fn env(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

#[cfg(not(windows))]
fn home() -> PathBuf {
    env("HOME").unwrap_or_default()
}

/// The platform's per-user config root (~/.config, %APPDATA%).
pub fn config_root() -> PathBuf {
    #[cfg(windows)]
    {
        env("APPDATA").unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
    }
}

/// The folder name. Until 2026-12 the program was called SC NetMon and used "sc-netmon":
/// a folder of that name is moved to the new name the first time it's needed.
const NAME: &str = "star-panel";
const OLD: &str = "sc-netmon";

/// `parent/star-panel`, moving `parent/sc-netmon` there first if only the old one exists.
/// (Test runs never move the real folders: only the test of this function itself does, in a
/// temporary folder.)
fn moved(parent: PathBuf) -> PathBuf {
    migrate(parent, !cfg!(test))
}

fn migrate(parent: PathBuf, allowed: bool) -> PathBuf {
    let new = parent.join(NAME);
    if allowed && !new.exists() {
        let old = parent.join(OLD);
        if old.is_dir() {
            let _ = std::fs::rename(&old, &new);
        }
    }
    new
}

pub fn config() -> PathBuf {
    moved(config_root())
}

pub fn cache() -> PathBuf {
    #[cfg(windows)]
    {
        moved(env("LOCALAPPDATA").unwrap_or_default()).join("cache")
    }
    #[cfg(not(windows))]
    {
        moved(env("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache")))
    }
}

pub fn data() -> PathBuf {
    #[cfg(windows)]
    {
        moved(env("LOCALAPPDATA").unwrap_or_default())
    }
    #[cfg(not(windows))]
    {
        moved(env("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")))
    }
}

/// Write a file whole or not at all: into a temporary file beside it, then swapped in, so a crash
/// or power cut half-way leaves the old one. Makes the folder if it's missing.
pub fn save(file: &std::path::Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    swap_in(file, data.as_ref(), true)
}

/// As `save`, for files that can be made again (sounds, downloads): doesn't wait for the disk.
pub fn save_cache(file: &std::path::Path, data: impl AsRef<[u8]>) -> std::io::Result<()> {
    swap_in(file, data.as_ref(), false)
}

fn swap_in(file: &std::path::Path, data: &[u8], to_disk: bool) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    // a link (settings kept elsewhere) stays a link: write what it points to
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    // the window and the plugin, or two threads, may write the same file
    let tmp = dir.join(format!(".star-panel-{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let done = std::fs::File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(data)?;
            if to_disk { f.sync_all() } else { Ok(()) }
        })
        .and_then(|()| std::fs::rename(&tmp, &file));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// OpenDeck's own config folder (profiles, plugins).
pub fn opendeck() -> PathBuf {
    config_root().join("opendeck")
}

#[cfg(test)]
mod tests {
    #[test]
    fn save_replaces_the_file_whole() {
        let root = std::env::temp_dir().join(format!("sp-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let f = root.join("deep/voice.json"); // the folder doesn't exist yet
        super::save(&f, "first, and longer").unwrap();
        super::save(&f, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "second");
        // nothing left behind, also when it can't be written (a folder is in the way)
        assert!(super::save(&root.join("deep"), "x").is_err());
        assert_eq!(std::fs::read_dir(root.join("deep")).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        #[cfg(unix)]
        {
            let link = root.join("link.json");
            std::os::unix::fs::symlink(&f, &link).unwrap();
            super::save(&link, "third").unwrap();
            assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
            assert_eq!(std::fs::read_to_string(&f).unwrap(), "third");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_folder_moves_to_the_new_name() {
        let root = std::env::temp_dir().join(format!("sp-dirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sc-netmon")).unwrap();
        std::fs::write(root.join("sc-netmon/voice.json"), "{}").unwrap();
        let p = super::migrate(root.clone(), true);
        assert_eq!(p, root.join("star-panel"));
        assert!(p.join("voice.json").exists() && !root.join("sc-netmon").exists());
        // with both present, the new one is used and the old one left alone
        std::fs::create_dir_all(root.join("sc-netmon")).unwrap();
        assert_eq!(super::migrate(root.clone(), true), root.join("star-panel"));
        assert!(root.join("sc-netmon").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
