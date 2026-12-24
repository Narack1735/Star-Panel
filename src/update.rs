//! Says when a newer Star-Panel, or newer game data, is out. Reads one small file from the
//! project's GitHub (latest.json, published with the packages) at start, and again every 6 hours
//! at most. Nothing about you or the game is sent. Without a network nothing happens.
//!
//! * A new program: the notice links to the download page. It never installs itself.
//! * New data: one click fetches the signed data file (datapack.rs checks and keeps it); it's used
//!   from the next start.

use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

const LATEST: &str = "https://raw.githubusercontent.com/Narack1735/Star-Panel/main/latest.json";
/// The data file (fixed here too; what's in it must carry our signature).
const DATA: &str = "https://raw.githubusercontent.com/Narack1735/Star-Panel/main/star-panel-data-2.bin";
/// Where the notice leads (fixed here, not taken from the file).
pub const DOWNLOAD_PAGE: &str = "https://narack1735.github.io/Star-Panel/#download";
pub const RUNNING: &str = env!("CARGO_PKG_VERSION");
const EVERY: u64 = 6 * 3600; // seconds between checks, across restarts
const RETRY: Duration = Duration::from_secs(3600); // after a failed one
const MAX_NOTES: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// what's new, in a line
    pub notes: String,
}

/// Game data newer than the program's own.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Data {
    pub pack: u32,
    pub format: u32,
    /// e.g. "PTU 5.0.204.47090"
    pub game: String,
    /// bytes to download
    pub size: u64,
}

/// The stick pictures on offer (stick_pack.rs).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Sticks {
    pub pack: u32,
    pub format: u32,
    pub count: u32,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct Latest {
    app: Release,
    data: Option<Data>,
    sticks: Option<Sticks>,
}

/// The data download: not started, running, in place (for this game build), or what went wrong.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Job {
    #[default]
    None,
    Busy,
    Ready(String),
    Failed(String),
}

/// "0.10.2" as numbers, to compare; None for anything else.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}

pub fn newer(a: &str, than: &str) -> bool {
    matches!((numbers(a), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// What latest.json describes.
fn parse(text: &str) -> Option<Latest> {
    let v: Value = serde_json::from_str(text).ok()?;
    let version = v.pointer("/app/version")?.as_str().filter(|x| numbers(x).is_some())?.to_string();
    let notes = v.pointer("/app/notes").and_then(Value::as_str).unwrap_or("").chars().filter(|c| !c.is_control()).take(MAX_NOTES).collect();
    let data = serde_json::from_value::<Data>(v["data2"].clone()).ok().filter(|d| d.size <= crate::datapack::MAX_SIZE && d.game.len() <= 40);
    let sticks = serde_json::from_value::<Sticks>(v["sticks"].clone()).ok().filter(|s| s.size <= crate::stick_pack::MAX_SIZE && s.format == crate::stick_pack::FORMAT);
    Some(Latest { app: Release { version, notes }, data, sticks })
}

fn cache_file() -> PathBuf {
    crate::dirs::cache().join("latest.json")
}

fn dismissed_file() -> PathBuf {
    crate::dirs::config().join("update-dismissed.txt")
}
fn data_dismissed_file() -> PathBuf {
    crate::dirs::config().join("data-dismissed.txt")
}

/// The answer kept from the last check, if it's less than EVERY old.
fn cached(text: &str, now: u64) -> Option<(u64, Latest)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let at = v["checked_at"].as_u64().filter(|at| *at <= now && now - at < EVERY)?;
    Some((at, parse(text)?))
}

fn fetch() -> Option<Latest> {
    // SC_NETMON_LATEST=<file>: read that instead (to look at the notice)
    if let Some(f) = std::env::var_os("SC_NETMON_LATEST") {
        return parse(&std::fs::read_to_string(f).ok()?);
    }
    let text = ureq::get(LATEST).set("User-Agent", "star-panel").timeout(Duration::from_secs(15)).call().ok()?.into_string().ok()?;
    let latest = parse(&text)?;
    let mut kept: Value = serde_json::from_str(&text).ok()?;
    kept["checked_at"] = json!(crate::now_secs());
    let _ = crate::dirs::save_cache(&cache_file(), kept.to_string());
    Some(latest)
}

/// Fetch the data file and install it.
fn fetch_data() -> Result<String, String> {
    let mut bytes = Vec::new();
    // SC_NETMON_PACK=<file>: that file instead (to try an update out)
    if let Some(f) = std::env::var_os("SC_NETMON_PACK") {
        bytes = std::fs::read(f).map_err(|e| e.to_string())?;
    } else {
        let r = ureq::get(DATA).set("User-Agent", "star-panel").timeout(Duration::from_secs(600)).call().map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("GitHub answered {code}. Try again later."),
            ureq::Error::Transport(_) => "Couldn't reach GitHub. Try again later.".to_string(),
        })?;
        r.into_reader().take(crate::datapack::MAX_SIZE).read_to_end(&mut bytes).map_err(|_| "The download was cut off. Try again.".to_string())?;
    }
    crate::datapack::install(&bytes).map(|i| i.game)
}

/// Start the window again (to use new data). False if it can't; the caller then closes this one.
pub fn restart() -> bool {
    std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn()).is_ok()
}

#[derive(Default)]
struct State {
    latest: Option<Latest>,
    job: Job,
    busy: bool,
    next: Option<Instant>,
}

pub struct Update {
    state: Arc<Mutex<State>>,
    dismissed: String,
    data_dismissed: u32,
    pub open: bool,
}

impl Update {
    pub fn new() -> Self {
        let mut s = State::default();
        if std::env::var_os("SC_NETMON_LATEST").is_none() {
            let now = crate::now_secs();
            if let Some((at, r)) = std::fs::read_to_string(cache_file()).ok().and_then(|t| cached(&t, now)) {
                s.latest = Some(r);
                s.next = Some(Instant::now() + Duration::from_secs(EVERY - (now - at)));
            }
        }
        let dismissed = std::fs::read_to_string(dismissed_file()).unwrap_or_default().trim().to_string();
        let data_dismissed = std::fs::read_to_string(data_dismissed_file()).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        Update { state: Arc::new(Mutex::new(s)), dismissed, data_dismissed, open: false }
    }

    /// Cheap to call every frame: asks GitHub in the background when a check is due.
    pub fn tick(&self) {
        let Ok(mut s) = self.state.lock() else { return };
        if s.busy || s.next.is_some_and(|t| Instant::now() < t) {
            return;
        }
        s.busy = true;
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let got = fetch();
            if let Ok(mut s) = state.lock() {
                s.next = Some(Instant::now() + if got.is_some() { Duration::from_secs(EVERY) } else { RETRY });
                s.latest = got.or(s.latest.take());
                s.busy = false;
            }
        });
    }

    /// The newer version to tell the user about, unless they said "Not now" to it.
    pub fn available(&self) -> Option<Release> {
        let r = self.state.lock().ok()?.latest.clone()?.app;
        worth_telling(&r.version, RUNNING, &self.dismissed).then_some(r)
    }

    /// Newer data this program can use, unless they said "Not now" to it.
    pub fn data_available(&self) -> Option<Data> {
        let d = self.state.lock().ok()?.latest.clone()?.data?;
        data_worth_telling(&d, crate::datapack::in_use().pack, self.data_dismissed).then_some(d)
    }

    /// The stick pictures GitHub has, if this program can use them.
    pub fn sticks(&self) -> Option<Sticks> {
        self.state.lock().ok()?.latest.clone()?.sticks
    }

    pub fn job(&self) -> Job {
        self.state.lock().map(|s| s.job.clone()).unwrap_or_default()
    }

    /// Download and install the new data in the background.
    pub fn get_data(&self) {
        let Ok(mut s) = self.state.lock() else { return };
        if s.job == Job::Busy {
            return;
        }
        s.job = Job::Busy;
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let done = fetch_data();
            if let Ok(mut s) = state.lock() {
                s.job = match done {
                    Ok(game) => Job::Ready(game),
                    Err(e) => Job::Failed(e),
                };
            }
        });
    }

    /// Back to the data before this; it isn't offered again until there's newer.
    pub fn go_back(&mut self) {
        let left = crate::datapack::in_use().pack;
        let done = crate::datapack::go_back();
        if done.is_ok() {
            self.dismiss_data(left);
        }
        if let Ok(mut s) = self.state.lock() {
            s.job = match done {
                Ok(()) => Job::Ready(String::new()),
                Err(e) => Job::Failed(e),
            };
        }
    }

    pub fn dismiss_data(&mut self, pack: u32) {
        self.data_dismissed = pack;
        let _ = crate::dirs::save(&data_dismissed_file(), pack.to_string());
    }

    /// "Not now": quiet until a version after this one.
    pub fn dismiss(&mut self, version: &str) {
        self.dismissed = version.to_string();
        let _ = crate::dirs::save(&dismissed_file(), version);
    }
}

fn data_worth_telling(d: &Data, in_use: u32, dismissed: u32) -> bool {
    d.format == crate::datapack::FORMAT && d.pack > in_use && d.pack > dismissed
}

fn worth_telling(latest: &str, running: &str, dismissed: &str) -> bool {
    newer(latest, running) && (numbers(dismissed).is_none() || newer(latest, dismissed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_as_numbers() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.0") && newer("0.2.1", "0.2.0"));
        assert!(!newer("0.2.0", "0.2.0") && !newer("0.1.9", "0.2.0"));
        assert!(!newer("latest", "0.1.0") && !newer("0.3", "0.1.0") && !newer("0.3.0.1", "0.1.0"));
    }

    #[test]
    fn says_it_once_per_version() {
        assert!(worth_telling("0.3.0", "0.2.0", ""));
        assert!(!worth_telling("0.2.0", "0.2.0", ""), "up to date");
        assert!(!worth_telling("0.3.0", "0.2.0", "0.3.0"), "not now");
        assert!(worth_telling("0.4.0", "0.2.0", "0.3.0"), "the next one");
    }

    #[test]
    fn reads_the_file_and_shrugs_off_rubbish() {
        let r = parse(r#"{"app":{"version":"0.3.0","notes":"New\nthings","url":"https://elsewhere.example"}}"#).unwrap();
        assert_eq!((r.app.version.as_str(), r.app.notes.as_str()), ("0.3.0", "Newthings"));
        assert_eq!(r.data, None);
        for bad in ["", "404: Not Found", "{}", r#"{"app":{"version":"soon"}}"#, r#"{"app":{"version":3}}"#] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(parse(&json!({ "app": { "version": "1.0.0", "notes": "x".repeat(9999) } }).to_string()).unwrap().app.notes.len(), MAX_NOTES);
    }

    #[test]
    fn offers_only_data_it_can_use() {
        let with = |data: Value| parse(&json!({ "app": { "version": "0.2.0" }, "data": { "pack": 99, "format": 1, "game": "for 1.0.0", "size": 1 }, "data2": data }).to_string()).unwrap().data;
        let d = with(json!({ "pack": 4, "format": 2, "game": "PTU 5.0.205", "size": 5_000_000 })).unwrap();
        assert!(data_worth_telling(&d, 3, 0));
        assert!(!data_worth_telling(&d, 4, 0), "already in use");
        assert!(!data_worth_telling(&d, 3, 4), "not now");
        assert!(data_worth_telling(&Data { pack: 5, ..d.clone() }, 3, 4), "the next one");
        assert!(!data_worth_telling(&Data { format: crate::datapack::FORMAT + 1, ..d }, 3, 0), "for a later program");
        // rubbish in the data part doesn't hide a new program
        assert_eq!(with(json!("soon")), None);
        assert_eq!(with(json!({ "pack": -1, "format": 2, "game": "x", "size": 1 })), None);
    }

    #[test]
    fn a_kept_answer_lasts_six_hours() {
        let t = json!({ "checked_at": 100_000, "app": { "version": "0.3.0", "notes": "" } }).to_string();
        assert!(cached(&t, 100_000 + EVERY - 1).is_some());
        assert!(cached(&t, 100_000 + EVERY).is_none());
        assert!(cached(&t, 99_999).is_none(), "the clock was set back");
    }

    /// The published file and the plugin must carry this program's version (tools/set_version.py).
    #[test]
    fn one_version_everywhere() {
        // on GitHub's main, latest.json announces the last release until the next one is out
        // (tools/publish_main.py): it may be behind this program, never ahead of it
        let announced = parse(include_str!("../latest.json")).expect("latest.json").app.version;
        assert!(!newer(&announced, RUNNING), "latest.json announces {announced}, newer than this program's {RUNNING}");
        let m: Value = serde_json::from_str(include_str!("../opendeck/com.scforge.netmon.sdPlugin/manifest.json")).unwrap();
        assert_eq!(m["Version"], RUNNING);
    }
}
