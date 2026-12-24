//! Keybinding backups: a copy of each channel's actionmaps.xml (LIVE, PTU ...) every time the game
//! changes it, kept in Star-Panel's settings folder (keybind-backups/<channel>/). A patch that resets
//! your bindings, or a bad night of rebinding, can be undone from the Keybinds page.
//!
//! A copy is made only when the file differs from the newest copy. The newest 30 are kept, plus every
//! pinned one and the last copy from each game build. Restoring saves the current file first, and is
//! refused while the game runs (it writes actionmaps.xml when it closes, over anything put there).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const KEEP: usize = 30;

/// What's known about one copy (kept in index.json beside them).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    /// the game build the channel was on when it was copied
    #[serde(default)]
    pub build: String,
    /// your own rebinds in it
    #[serde(default)]
    pub rebinds: usize,
    /// kept for good (not pruned)
    #[serde(default)]
    pub pinned: bool,
    /// your name for it
    #[serde(default)]
    pub label: String,
    /// copied just before a restore
    #[serde(default)]
    pub before_restore: bool,
}

/// One copy, newest first in lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub file: String,
    /// unix time it was copied (from its name)
    pub at: u64,
    pub meta: Meta,
}

pub fn folder() -> PathBuf {
    crate::dirs::config().join("keybind-backups")
}

/// A channel's profile file.
pub fn profile_of(channel_dir: &Path) -> PathBuf {
    channel_dir.join("user/client/0/Profiles/default/actionmaps.xml")
}

fn index_path(dir: &Path) -> PathBuf {
    dir.join("index.json")
}

fn load_index(dir: &Path) -> BTreeMap<String, Meta> {
    std::fs::read_to_string(index_path(dir)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_index(dir: &Path, idx: &BTreeMap<String, Meta>) {
    let _ = std::fs::write(index_path(dir), serde_json::to_string_pretty(idx).unwrap_or_default());
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "1735000000.xml" (unix seconds: sorts and parses without time zones).
fn name_for(at: u64, dir: &Path) -> String {
    let mut t = at;
    while dir.join(format!("{t}.xml")).exists() {
        t += 1;
    }
    format!("{t}.xml")
}

/// Every copy in a channel's folder, newest first.
pub fn list_in(dir: &Path) -> Vec<Backup> {
    let idx = load_index(dir);
    let mut out: Vec<Backup> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().to_string();
            let at = file.strip_suffix(".xml")?.parse::<u64>().ok()?;
            Some(Backup { meta: idx.get(&file).cloned().unwrap_or_default(), file, at })
        })
        .collect();
    out.sort_by(|a, b| b.at.cmp(&a.at));
    out
}

pub fn list(channel: &str) -> Vec<Backup> {
    list_in(&folder().join(channel))
}

fn rebinds_in(text: &str) -> usize {
    crate::keybinds::parse(text).rebinds.values().map(|v| v.len()).sum()
}

/// What a new copy says about the one before it.
#[derive(Debug, PartialEq)]
pub enum Made {
    /// unchanged since the newest copy
    Same,
    /// a new copy
    New(Backup),
    /// a new copy, and it has far fewer of your rebinds than the one before: a patch or a reset wiped them
    LooksReset { now: Backup, before: Backup },
}

/// Copy `profile` into `dir` if it differs from the newest copy there. The build is noted with it.
pub fn snapshot_into(dir: &Path, profile: &Path, build: &str, at: u64) -> std::io::Result<Made> {
    let text = std::fs::read(profile)?;
    std::fs::create_dir_all(dir)?;
    let all = list_in(dir);
    if let Some(newest) = all.first() {
        if std::fs::read(dir.join(&newest.file)).ok().as_deref() == Some(text.as_slice()) {
            return Ok(Made::Same);
        }
    }
    let file = name_for(at, dir);
    std::fs::write(dir.join(&file), &text)?;
    let meta = Meta { build: build.to_string(), rebinds: rebinds_in(&String::from_utf8_lossy(&text)), ..Default::default() };
    let mut idx = load_index(dir);
    idx.insert(file.clone(), meta.clone());
    save_index(dir, &idx);
    let new = Backup { file, at, meta };
    prune(dir);
    match all.first() {
        // most of your rebinds gone at once (10 or more, down to a quarter or less)
        Some(prev) if prev.meta.rebinds >= 10 && new.meta.rebinds * 4 <= prev.meta.rebinds => Ok(Made::LooksReset { now: new, before: prev.clone() }),
        _ => Ok(Made::New(new)),
    }
}

/// Drop old copies: keep the newest KEEP, the pinned, and the newest from each build.
pub fn prune(dir: &Path) {
    let all = list_in(dir);
    let mut builds_seen = std::collections::HashSet::new();
    let mut idx = load_index(dir);
    for (k, b) in all.iter().enumerate() {
        let first_of_build = builds_seen.insert(b.meta.build.clone());
        if k < KEEP || b.meta.pinned || first_of_build {
            continue;
        }
        let _ = std::fs::remove_file(dir.join(&b.file));
        idx.remove(&b.file);
    }
    save_index(dir, &idx);
}

pub fn set_meta(channel: &str, file: &str, f: impl FnOnce(&mut Meta)) {
    let dir = folder().join(channel);
    let mut idx = load_index(&dir);
    f(idx.entry(file.to_string()).or_default());
    save_index(&dir, &idx);
}

/// Put a copy back as the channel's profile. Refused while the game runs; the current file is copied
/// first (marked "before restore"), so a restore can itself be undone.
pub fn restore_into(dir: &Path, profile: &Path, file: &str, build: &str, game_running: bool) -> Result<(), String> {
    if game_running {
        return Err("Close the game first: it writes its bindings when it closes, over a restored file.".into());
    }
    let text = std::fs::read(dir.join(file)).map_err(|e| format!("Couldn't read that backup: {e}"))?;
    if profile.exists() {
        // the current file, kept even if it's already the newest copy (so it's marked)
        let current = std::fs::read(profile).map_err(|e| e.to_string())?;
        let keep = name_for(now(), dir);
        std::fs::write(dir.join(&keep), &current).map_err(|e| e.to_string())?;
        let mut idx = load_index(dir);
        idx.insert(keep, Meta { build: build.to_string(), rebinds: rebinds_in(&String::from_utf8_lossy(&current)), before_restore: true, pinned: true, ..Default::default() });
        save_index(dir, &idx);
    }
    if let Some(p) = profile.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    // write beside it, then move into place: never a half-written profile
    let tmp = profile.with_extension("xml.star-panel");
    std::fs::write(&tmp, &text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, profile).map_err(|e| e.to_string())?;
    Ok(())
}

/// What differs between two copies: (action map, action, before, after), the actions you rebound.
pub fn compare(a: &str, b: &str) -> Vec<(String, String, Vec<String>, Vec<String>)> {
    let pa = crate::keybinds::parse(a);
    let pb = crate::keybinds::parse(b);
    let show = |v: Option<&Vec<Option<String>>>| -> Vec<String> { v.map(|v| v.iter().map(|i| i.clone().unwrap_or_else(|| "(cleared)".into())).collect()).unwrap_or_default() };
    let mut keys: Vec<&(String, String)> = pa.rebinds.keys().chain(pb.rebinds.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| pa.rebinds.get(*k) != pb.rebinds.get(*k))
        .map(|k| (k.0.clone(), k.1.clone(), show(pa.rebinds.get(k)), show(pb.rebinds.get(k))))
        .collect()
}

/// The latest word from the watcher, for the Keybinds page: (channel, what happened).
static LAST: OnceLock<std::sync::Mutex<Vec<(String, Made)>>> = OnceLock::new();

fn last() -> &'static std::sync::Mutex<Vec<(String, Made)>> {
    LAST.get_or_init(Default::default)
}

/// Resets found since the page last asked (each told once).
pub fn take_resets() -> Vec<(String, Backup, Backup)> {
    let mut l = last().lock().unwrap();
    let out = l.iter().filter_map(|(c, m)| match m {
        Made::LooksReset { now, before } => Some((c.clone(), now.clone(), before.clone())),
        _ => None,
    });
    let out: Vec<_> = out.collect();
    l.clear();
    out
}

/// Copy every installed channel's profile now (and then once a minute, on a thread of its own).
pub fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if cfg!(test) || STARTED.set(()).is_err() {
        return;
    }
    std::thread::spawn(|| loop {
        for ch in crate::game_install::channels() {
            let profile = profile_of(&ch.dir);
            if !profile.is_file() {
                continue;
            }
            if let Ok(m) = snapshot_into(&folder().join(&ch.name), &profile, ch.version.as_deref().unwrap_or(""), now()) {
                if m != Made::Same {
                    last().lock().unwrap().push((ch.name.clone(), m));
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(60));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(rebinds: usize) -> String {
        let mut s = String::from("<ActionMaps>\n <ActionProfiles version=\"1\" profileName=\"default\">\n  <actionmap name=\"spaceship_general\">\n");
        for k in 0..rebinds {
            s += &format!("   <action name=\"a{k}\">\n    <rebind input=\"js1_button{}\"/>\n   </action>\n", k + 1);
        }
        s + "  </actionmap>\n </ActionProfiles>\n</ActionMaps>\n"
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sp-kb-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_copy_only_when_it_changed_and_a_reset_is_noticed() {
        let d = tmp("snap");
        let (dir, prof) = (d.join("LIVE"), d.join("actionmaps.xml"));
        std::fs::write(&prof, profile(20)).unwrap();
        assert!(matches!(snapshot_into(&dir, &prof, "5.0.205", 1000).unwrap(), Made::New(b) if b.meta.rebinds == 20));
        assert_eq!(snapshot_into(&dir, &prof, "5.0.205", 1060).unwrap(), Made::Same);
        std::fs::write(&prof, profile(21)).unwrap();
        assert!(matches!(snapshot_into(&dir, &prof, "5.0.205", 1120).unwrap(), Made::New(_)));
        // a patch wipes them
        std::fs::write(&prof, profile(2)).unwrap();
        match snapshot_into(&dir, &prof, "5.0.206", 1180).unwrap() {
            Made::LooksReset { now, before } => assert_eq!((now.meta.rebinds, before.meta.rebinds), (2, 21)),
            m => panic!("{m:?}"),
        }
        assert_eq!(list_in(&dir).len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn old_copies_go_but_pinned_and_each_builds_last_stay() {
        let d = tmp("prune");
        let (dir, prof) = (d.join("LIVE"), d.join("actionmaps.xml"));
        for k in 0..40 {
            std::fs::write(&prof, profile(10 + k)).unwrap();
            let build = if k < 2 { "old" } else { "new" };
            snapshot_into(&dir, &prof, build, 1000 + k as u64 * 60).unwrap();
            if k == 3 {
                set_meta_in(&dir, &format!("{}.xml", 1000 + 3 * 60), |m| m.pinned = true);
            }
        }
        let all = list_in(&dir);
        // 30 newest, the pinned one, and the newest of build "old"
        assert_eq!(all.len(), 32, "{:?}", all.iter().map(|b| &b.file).collect::<Vec<_>>());
        assert!(all.iter().any(|b| b.meta.pinned) && all.iter().any(|b| b.meta.build == "old"));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn set_meta_in(dir: &Path, file: &str, f: impl FnOnce(&mut Meta)) {
        let mut idx = load_index(dir);
        f(idx.entry(file.to_string()).or_default());
        save_index(dir, &idx);
    }

    #[test]
    fn a_restore_keeps_the_current_file_and_waits_for_the_game_to_close() {
        let d = tmp("restore");
        let (dir, prof) = (d.join("LIVE"), d.join("Profiles/default/actionmaps.xml"));
        std::fs::create_dir_all(prof.parent().unwrap()).unwrap();
        std::fs::write(&prof, profile(15)).unwrap();
        snapshot_into(&dir, &prof, "b", 1000).unwrap();
        std::fs::write(&prof, profile(1)).unwrap();
        assert!(restore_into(&dir, &prof, "1000.xml", "b", true).is_err(), "not while the game runs");
        restore_into(&dir, &prof, "1000.xml", "b", false).unwrap();
        assert_eq!(std::fs::read_to_string(&prof).unwrap(), profile(15));
        let kept = list_in(&dir).into_iter().find(|b| b.meta.before_restore).expect("the file it replaced");
        assert_eq!(std::fs::read_to_string(dir.join(&kept.file)).unwrap(), profile(1));
        assert!(kept.meta.pinned);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn compare_lists_the_actions_that_differ() {
        let c = compare(&profile(3), &profile(2));
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].1.as_str(), c[0].2.len(), c[0].3.len()), ("a2", 1, 0));
    }
}
