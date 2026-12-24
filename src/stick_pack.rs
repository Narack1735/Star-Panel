//! The stick pictures: an optional download, offered on the Keybinds page. Pictures of the
//! makers' sticks with a box beside every control (made from their own maps and manuals), so the
//! page can show what each button does on a picture of the stick.
//!
//! One signed file (stick-pictures.bin, made by tools/package_sticks.py with the data key), fetched
//! only when the user asks. Its pictures go into stick-templates/<maker>/ in the settings folder,
//! where the picker finds them. A list of what it put there (stick-templates/pack.json) lets the
//! next one replace them and take away the ones it no longer has. A picture of the user's own
//! that has the same name is left as it is.
//!
//! The file: MAGIC, a 64-byte Ed25519 signature of (MAGIC + the rest), then gzipped JSON
//! {"format", "pack", "files": {"<maker>/<name>.svg": text}}.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The shape of the file (and in tools/package_sticks.py).
pub const FORMAT: u32 = 1;
const MAGIC: &[u8] = b"SPSTICK1\n";
/// Larger than this, packed or unpacked, isn't ours.
pub const MAX_SIZE: u64 = 128 << 20;
const URL: &str = "https://raw.githubusercontent.com/Narack1735/Star-Panel/main/stick-pictures.bin";

#[derive(Deserialize)]
struct Pack {
    format: u32,
    pack: u32,
    files: BTreeMap<String, String>,
}

/// What the last pack put in the folder.
#[derive(Default, Deserialize, Serialize)]
struct Installed {
    pack: u32,
    files: BTreeSet<String>,
}

fn record(folder: &Path) -> std::path::PathBuf {
    folder.join("pack.json")
}

fn installed_in(folder: &Path) -> Installed {
    std::fs::read_to_string(record(folder)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The pictures pack on this PC (0: none).
pub fn installed() -> u32 {
    installed_in(&crate::stick_import::templates_folder()).pack
}

/// "virpil/Virpil MongoosT-50CM3 Throttle.svg": one maker folder, one picture, nothing else.
fn sound_name(name: &str) -> bool {
    let Some((maker, file)) = name.split_once('/') else { return false };
    !maker.is_empty()
        && maker.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && file.len() > 4
        && file.ends_with(".svg")
        && !file.starts_with('.')
        && !file.contains(['/', '\\', ':'])
        && !file.chars().any(char::is_control)
}

fn open(bytes: &[u8], key: &[u8]) -> Result<Pack, String> {
    let text = crate::datapack::signed_text(bytes, MAGIC, key, MAX_SIZE).map_err(|e| e.replace("data file", "pictures file"))?;
    let p: Pack = serde_json::from_str(&text).map_err(|e| format!("the pictures file is damaged: {e}"))?;
    if p.format != FORMAT {
        return Err("these pictures need another version of Star-Panel".into());
    }
    if p.files.is_empty() {
        return Err("the pictures file is empty".into());
    }
    for (name, svg) in &p.files {
        if !sound_name(name) {
            return Err(format!("the pictures file has a file it shouldn't: {name}"));
        }
        if crate::stick_import::parse(svg).is_none() {
            return Err(format!("{name} in the pictures file doesn't load"));
        }
    }
    Ok(p)
}

/// Put the pictures in: how many. Nothing changes unless the whole file is sound.
fn install_in(folder: &Path, bytes: &[u8], key: &[u8]) -> Result<usize, String> {
    let p = open(bytes, key)?;
    let before = installed_in(folder);
    let mut ours = BTreeSet::new();
    for (name, svg) in &p.files {
        let file = folder.join(name);
        if file.exists() && !before.files.contains(name) {
            continue; // the user's own
        }
        crate::dirs::save(&file, svg).map_err(|e| format!("{}: {e}", file.display()))?;
        ours.insert(name.clone());
    }
    for gone in before.files.iter().filter(|n| !p.files.contains_key(*n) && sound_name(n)) {
        let _ = std::fs::remove_file(folder.join(gone));
    }
    let now = Installed { pack: p.pack, files: ours };
    crate::dirs::save(&record(folder), serde_json::to_string_pretty(&now).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(p.files.len())
}

/// The download: not started, running, done (how many pictures), or what went wrong.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Job {
    #[default]
    None,
    Busy,
    Done(usize),
    Failed(String),
}

fn job() -> &'static Arc<Mutex<Job>> {
    static J: OnceLock<Arc<Mutex<Job>>> = OnceLock::new();
    J.get_or_init(Default::default)
}

static NEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True once after new pictures went in (to look for this PC's sticks again).
pub fn take_new() -> bool {
    NEW.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub fn state() -> Job {
    job().lock().map(|j| j.clone()).unwrap_or_default()
}

fn fetch() -> Result<usize, String> {
    let mut bytes = Vec::new();
    // SC_NETMON_STICKS=<file>: that file instead (to try one out)
    if let Some(f) = std::env::var_os("SC_NETMON_STICKS") {
        bytes = std::fs::read(f).map_err(|e| e.to_string())?;
    } else {
        let r = ureq::get(URL).set("User-Agent", "star-panel").timeout(Duration::from_secs(900)).call().map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("GitHub answered {code}. Try again later."),
            ureq::Error::Transport(_) => "Couldn't reach GitHub. Try again later.".to_string(),
        })?;
        r.into_reader().take(MAX_SIZE).read_to_end(&mut bytes).map_err(|_| "The download was cut off. Try again.".to_string())?;
    }
    install_in(&crate::stick_import::templates_folder(), &bytes, &crate::datapack::key())
}

/// Fetch and put in the pictures, in the background.
pub fn get() {
    let Ok(mut j) = job().lock() else { return };
    if *j == Job::Busy {
        return;
    }
    *j = Job::Busy;
    let j = Arc::clone(job());
    std::thread::spawn(move || {
        let done = fetch();
        if let Ok(mut j) = j.lock() {
            *j = match done {
                Ok(n) => {
                    NEW.store(true, std::sync::atomic::Ordering::Relaxed);
                    Job::Done(n)
                }
                Err(e) => Job::Failed(e),
            };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{json, Value};
    use std::io::Write;

    const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50"><rect x="10" y="10" width="40" height="20" fill="none"/><text x="30" y="23">BUTTON_1</text></svg>"#;

    fn signer(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
    }

    fn packed(v: &Value, k: &Ed25519KeyPair) -> Vec<u8> {
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(v.to_string().as_bytes()).unwrap();
        let z = z.finish().unwrap();
        let signature = k.sign(&[MAGIC, &z].concat());
        [MAGIC, signature.as_ref(), &z].concat()
    }

    fn pack(n: u32, names: &[&str]) -> Value {
        let files: serde_json::Map<String, Value> = names.iter().map(|n| (n.to_string(), json!(SVG))).collect();
        json!({ "format": FORMAT, "pack": n, "files": files })
    }

    fn folder(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("star-panel-sticks-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn only_our_sound_files_open() {
        let k = signer(1);
        let key = k.public_key().as_ref().to_vec();
        let good = packed(&pack(1, &["virpil/A.svg"]), &k);
        assert_eq!(open(&good, &key).unwrap().pack, 1);
        assert!(open(&packed(&pack(1, &["virpil/A.svg"]), &signer(2)), &key).is_err(), "someone else's key");
        for at in [0, 20, good.len() / 2, good.len() - 1] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert!(open(&bad, &key).is_err(), "byte {at}");
        }
        // a data pack isn't a pictures pack, even signed with the same key
        let data = [b"SPDATA1\n" as &[u8], &good[MAGIC.len()..]].concat();
        assert!(open(&data, &key).is_err());
        for name in ["../x.svg", "virpil/../../x.svg", "Virpil/A.svg", "virpil/a/b.svg", "virpil/A.png", "virpil/.svg", "A.svg", "/etc/x.svg", "virpil/C:x.svg"] {
            assert!(open(&packed(&pack(1, &[name]), &k), &key).is_err(), "{name}");
        }
        let mut v = pack(1, &["virpil/A.svg"]);
        v["files"]["virpil/A.svg"] = json!("<svg/>");
        assert!(open(&packed(&v, &k), &key).is_err(), "a picture with no boxes");
        let mut later = pack(1, &["virpil/A.svg"]);
        later["format"] = json!(FORMAT + 1);
        assert!(open(&packed(&later, &k), &key).is_err());
    }

    #[test]
    fn the_next_pack_replaces_its_own_and_leaves_the_users() {
        let k = signer(1);
        let key = k.public_key().as_ref().to_vec();
        let d = folder("next");
        std::fs::create_dir_all(d.join("vkb")).unwrap();
        std::fs::write(d.join("vkb/Mine.svg"), "mine").unwrap();
        assert_eq!(install_in(&d, &packed(&pack(1, &["virpil/A.svg", "virpil/B.svg", "vkb/Mine.svg"]), &k), &key), Ok(3));
        assert!(!installed_in(&d).files.contains("vkb/Mine.svg"));
        assert!(d.join("virpil/A.svg").is_file() && d.join("virpil/B.svg").is_file());
        assert_eq!(std::fs::read_to_string(d.join("vkb/Mine.svg")).unwrap(), "mine", "the user's own stays");
        assert_eq!(installed_in(&d).pack, 1);
        // the next: B is gone from it, C is new; the user's file still isn't touched
        std::fs::write(d.join("virpil/A.svg"), "old").unwrap();
        install_in(&d, &packed(&pack(2, &["virpil/A.svg", "virpil/C.svg", "vkb/Mine.svg"]), &k), &key).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("virpil/A.svg")).unwrap(), SVG);
        assert!(!d.join("virpil/B.svg").exists() && d.join("virpil/C.svg").is_file());
        assert_eq!(std::fs::read_to_string(d.join("vkb/Mine.svg")).unwrap(), "mine");
        assert_eq!(installed_in(&d).pack, 2);
        // a bad file changes nothing
        assert!(install_in(&d, b"rubbish", &key).is_err());
        assert_eq!(installed_in(&d).pack, 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The pack made for the site, if it's been made here: this program takes it.
    #[test]
    fn the_made_pack_opens() {
        let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/stick-pictures.bin");
        let Ok(bytes) = std::fs::read(&f) else { return };
        let p = open(&bytes, &crate::datapack::key()).unwrap();
        let info: Value = serde_json::from_str(include_str!("../data/sticks.json")).unwrap();
        assert_eq!(p.pack as u64, info["pack"].as_u64().unwrap());
        assert_eq!(p.files.len() as u64, info["count"].as_u64().unwrap());
        // the pictures are JPEG and still draw
        let (name, svg) = p.files.iter().next().unwrap();
        assert!(svg.contains("data:image/jpeg"), "{name}");
        let (_, _, rgba) = crate::stick_import::parse(svg).unwrap().render(400).unwrap();
        let drawn = rgba.chunks(4).filter(|p| p[3] == 255 && p[..3] != [255, 255, 255]).count();
        assert!(drawn > rgba.len() / 4 / 10, "{name}: the picture didn't draw");
    }
}
