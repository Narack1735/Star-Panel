//! The installed game channels (LIVE, PTU, EPTU…): their version, and the telemetry settings the
//! game keeps in each one's player profile (user/client/<n>/Profiles/default/attributes.xml).
//!
//! On 5.0 the game makes a telemetry passphrase and saves it there, which is also where CIG's own
//! StarDeck plugin reads it (cig-oss/sc-stardeck-plugin, game_install.rs), so nobody has to paste it.

use std::path::{Path, PathBuf};

/// One installed channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub name: String,
    pub dir: PathBuf,
    /// "5.0.205.26720"
    pub version: Option<String>,
}

impl Channel {
    /// The game's major.minor, as (5, 0).
    pub fn release(&self) -> Option<(u32, u32)> {
        let mut p = self.version.as_deref()?.split('.').map(|n| n.parse::<u32>().ok());
        Some((p.next()??, p.next()??))
    }

    /// 5.0 and later turn telemetry on in the game's own options; before that the environment
    /// variable did.
    pub fn own_switch(&self) -> bool {
        self.release().is_some_and(|r| r >= (5, 0))
    }
}

/// The StarCitizen folder: beside the running game, else the usual install place.
fn root() -> Option<PathBuf> {
    crate::live_dir().parent().map(Path::to_path_buf)
}

/// Every channel folder with a build_manifest.id under the StarCitizen folder.
pub fn channels() -> Vec<Channel> {
    root().map(|r| channels_in(&r)).unwrap_or_default()
}

pub fn channels_in(root: &Path) -> Vec<Channel> {
    let mut out: Vec<Channel> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.join("build_manifest.id").is_file())
        .map(|dir| Channel {
            name: dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            version: std::fs::read_to_string(dir.join("build_manifest.id"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v["Data"]["Version"].as_str().map(String::from)),
            dir,
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A child folder by name, any case (Windows writes "USER", Wine installs often "user").
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_dir() || exact.is_file() {
        return Some(exact);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)))
}

/// The channel's profile files, newest first.
fn profiles(channel: &Path) -> Vec<PathBuf> {
    let Some(clients) = child(channel, "user").and_then(|u| child(&u, "client")) else { return Vec::new() };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(clients)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|c| {
            let f = child(&child(&c.path(), "Profiles")?, "default").and_then(|d| child(&d, "attributes.xml"))?;
            Some((std::fs::metadata(&f).and_then(|m| m.modified()).ok()?, f))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|f| f.1).collect()
}

/// One setting from a profile: <Attr name="..." value="..."/>.
pub fn attribute(xml: &str, name: &str) -> Option<String> {
    let at = xml.find(&format!("<Attr name=\"{name}\" value=\""))? + name.len() + 21;
    let end = at + xml[at..].find('"')?;
    Some(xml[at..end].replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// The telemetry settings saved in a channel's profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub enabled: Option<bool>,
    pub debug_info: Option<bool>,
    pub actions: Option<bool>,
    pub passphrase: Option<String>,
}

pub fn settings(channel: &Path) -> Option<Settings> {
    let xml = std::fs::read_to_string(profiles(channel).into_iter().next()?).ok()?;
    let on = |n: &str| attribute(&xml, n).map(|v| v.trim() == "1");
    Some(Settings {
        enabled: on("GameTelemetryEnabled"),
        debug_info: on("GameTelemetryDebugInfo"),
        actions: on("GameTelemetryTriggerActions"),
        passphrase: attribute(&xml, "GameTelemetryPassphrase").filter(|p| !p.trim().is_empty() && p.len() <= 128),
    })
}

/// The channel being played: the running game's, else the newest one that has its own switch.
pub fn current() -> Option<Channel> {
    let all = channels();
    let running = crate::find_game_exe().and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()));
    if let Some(r) = running {
        if let Some(c) = all.iter().find(|c| c.dir == r) {
            return Some(c.clone());
        }
    }
    all.into_iter().filter(Channel::own_switch).max_by_key(|c| profiles(&c.dir).first().and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()))
}

/// The passphrase the game saved, from the channel being played.
pub fn saved_passphrase() -> Option<String> {
    current().and_then(|c| settings(&c.dir)).and_then(|s| s.passphrase)
}

/// Does any installed channel still need the GRPC_CLIENT_SERVER_ENABLED variable (before 5.0)?
/// With nothing found, assume it does, as before.
pub fn needs_variable() -> bool {
    let all = channels();
    all.is_empty() || all.iter().any(|c| !c.own_switch())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_profile_like_the_game_writes_it() {
        let d = std::env::temp_dir().join(format!("sp-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |p: &str, t: &str| {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        put("LIVE/build_manifest.id", r#"{"Data":{"Version":"4.10.201.48085"}}"#);
        put("PTU/build_manifest.id", r#"{"Data":{"Version":"5.0.205.26720"}}"#);
        put("PTU/user/client/0/Profiles/default/attributes.xml", "<Attributes Version=\"35\">\n <Attr name=\"GameTelemetryDebugInfo\" value=\"0\"/>\n <Attr name=\"GameTelemetryEnabled\" value=\"1\"/>\n <Attr name=\"GameTelemetryPassphrase\" value=\"amber-&amp;-words\"/>\n</Attributes>\n");
        put("notes/readme.txt", "not a channel");
        let all = channels_in(&d);
        assert_eq!(all.iter().map(|c| (c.name.as_str(), c.own_switch())).collect::<Vec<_>>(), [("LIVE", false), ("PTU", true)]);
        let s = settings(&d.join("PTU")).unwrap();
        assert_eq!(s, Settings { enabled: Some(true), debug_info: Some(false), actions: None, passphrase: Some("amber-&-words".into()) });
        assert_eq!(settings(&d.join("LIVE")), None);
        // Windows writes USER/Client
        put("EPTU/build_manifest.id", r#"{"Data":{"Version":"5.1.0.1"}}"#);
        put("EPTU/USER/Client/0/Profiles/default/attributes.xml", "<Attr name=\"GameTelemetryPassphrase\" value=\"\"/>");
        assert_eq!(settings(&d.join("EPTU")).unwrap().passphrase, None, "empty means none yet");
        let _ = std::fs::remove_dir_all(&d);
    }
}
