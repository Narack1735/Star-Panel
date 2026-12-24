//! Game data that can be renewed without a new program: blueprints, missions, crafting, names,
//! refineries and the harvestable map's data (the map page itself comes with the program).
//!
//! Every file is built in. A newer set can come as one signed file (star-panel-data-2.bin, made by
//! tools/package_data.py, fetched by update.rs when the user asks). It's kept whole in
//! <data folder>/data/pack.bin, with the one before it as pack.old.bin, and read at start.
//!
//! An installed pack is used only if its signature is ours, its format is the one this program
//! reads, it's newer than the built-in data and every file in it loads. Otherwise the built-in
//! data is used, so a bad or outdated pack can't stop the program or take it back in time.
//!
//! The file: MAGIC, a 64-byte Ed25519 signature of (MAGIC + the rest), then gzipped JSON
//! {"format", "pack", "game", "files": {name: text}}.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

/// The shape of the files. Raise it when a program change needs data an older pack doesn't have,
/// or reads a file differently (and in tools/package_data.py).
/// 1 (0.2.0 and 1.0.0): the whole map page and resources.tsv. 2: map-data.json instead of both.
pub const FORMAT: u32 = 2;
const MAGIC: &[u8] = b"SPDATA1\n";
const SIGNATURE: usize = 64;
/// The public half of the signing key (the other half never leaves the maker's PC).
const KEY: &str = include_str!("../data/data-key.pub");
/// Larger than this, packed or unpacked, isn't ours.
pub const MAX_SIZE: u64 = 64 << 20;

/// Which data this is: a number that only goes up, and the game build it came from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Info {
    pub pack: u32,
    pub game: String,
}

#[derive(Deserialize)]
struct Pack {
    format: u32,
    #[serde(flatten)]
    info: Info,
    files: HashMap<String, String>,
}

fn built_in() -> &'static Info {
    static I: OnceLock<Info> = OnceLock::new();
    I.get_or_init(|| serde_json::from_str(include_str!("../data/pack.json")).expect("data/pack.json"))
}

fn hex(s: &str) -> Vec<u8> {
    let s = s.trim().as_bytes();
    s.chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}

/// The public key signed files are checked against.
pub fn key() -> Vec<u8> {
    hex(KEY)
}

/// A signed file (MAGIC, signature, gzip): its unpacked text, if the signature is ours.
/// Also for the stick pictures (stick_pack.rs), with their own magic.
pub fn signed_text(bytes: &[u8], magic: &[u8], key: &[u8], max: u64) -> Result<String, String> {
    let rest = bytes.strip_prefix(magic).filter(|r| r.len() > SIGNATURE).ok_or("this isn't a Star-Panel data file")?;
    let (signature, zipped) = rest.split_at(SIGNATURE);
    let signed = [magic, zipped].concat();
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(&signed, signature)
        .map_err(|_| "the data file's signature isn't right")?;
    let mut text = String::new();
    flate2::read::GzDecoder::new(zipped).take(max).read_to_string(&mut text).map_err(|e| format!("the data file is damaged: {e}"))?;
    Ok(text)
}

/// Check the signature, unpack, and check the format.
fn open(bytes: &[u8], key: &[u8]) -> Result<Pack, String> {
    let text = signed_text(bytes, MAGIC, key, MAX_SIZE)?;
    let p: Pack = serde_json::from_str(&text).map_err(|e| format!("the data file is damaged: {e}"))?;
    if p.format != FORMAT {
        return Err("this data needs another version of Star-Panel".into());
    }
    Ok(p)
}

/// Load every file the way the program will. A file that's missing is an error too.
fn check(p: &Pack) -> Result<(), String> {
    let file = |n: &str| p.files.get(n).map(String::as_str).ok_or(format!("{n} is missing from the data"));
    let checks: [(&str, fn(&str) -> bool); 12] = [
        ("blueprints.tsv", crate::blueprints::catalog_ok),
        ("missions.json", crate::blueprints::missions_ok),
        ("crafting.json", crate::crafting::data_ok),
        ("names.tsv", crate::names::names_ok),
        ("rides.tsv", crate::names::rides_ok),
        ("vtol.tsv", |t| t.lines().any(|l| l.ends_with("\tno"))),
        ("map-data.json", crate::resources::table_ok),
        ("map-refineries.js", |t| t.contains("__DATA__") && t.contains("__ORES__")),
        ("scorg_ships.tsv", |t| t.lines().filter(|l| !l.starts_with('#') && l.contains('\t')).count() > 50),
        ("sc-refinery-data.json", crate::refinery_calc::data_ok),
        ("sc-refinery-prices.json", |t| serde_json::from_str::<serde_json::Value>(t).is_ok_and(|v| v["prices"].is_object())),
        ("wikelo.json", crate::wikelo::data_ok),
    ];
    for (name, ok) in checks {
        if !ok(file(name)?) {
            return Err(format!("{name} in the data doesn't load"));
        }
    }
    Ok(())
}

fn dir() -> PathBuf {
    crate::dirs::data().join("data")
}
fn pack_file(dir: &Path) -> PathBuf {
    dir.join("pack.bin")
}
fn old_file(dir: &Path) -> PathBuf {
    dir.join("pack.old.bin")
}

/// The installed pack, if it's there, sound, and newer than the data built in.
fn load(dir: &Path, key: &[u8], than: u32) -> Option<Pack> {
    let bytes = std::fs::read(pack_file(dir)).ok()?;
    let sound = open(&bytes, key).and_then(|p| check(&p).map(|()| p));
    match sound {
        Ok(p) => (p.info.pack > than).then_some(p),
        Err(e) => {
            eprintln!("star-panel: using the built-in data: {e}");
            None
        }
    }
}

fn active() -> Option<&'static Pack> {
    static P: OnceLock<Option<Pack>> = OnceLock::new();
    P.get_or_init(|| {
        if cfg!(test) {
            return None; // tests are about the data in the source
        }
        load(&dir(), &hex(KEY), built_in().pack)
    })
    .as_ref()
}

/// A data file built into the program (one of those build.rs packs), as text. It's stored compressed
/// and unpacked the first time it's asked for.
#[macro_export]
macro_rules! built_in {
    ($name:literal) => {
        $crate::datapack::unpack(include_bytes!(concat!(env!("OUT_DIR"), "/data/", $name, ".gz")))
    };
}

pub fn unpack(gz: &'static [u8]) -> &'static str {
    use std::io::Read;
    static DONE: std::sync::Mutex<Vec<(usize, &'static str)>> = std::sync::Mutex::new(Vec::new());
    let mut done = DONE.lock().unwrap();
    if let Some((_, s)) = done.iter().find(|(at, _)| *at == gz.as_ptr() as usize) {
        return s;
    }
    let mut s = String::new();
    flate2::read::GzDecoder::new(gz).read_to_string(&mut s).expect("built-in data");
    let s: &'static str = Box::leak(s.into_boxed_str()); // kept for as long as the program runs, like the rest
    done.push((gz.as_ptr() as usize, s));
    s
}

/// A large built-in file, unpacked for writing it out (not kept in memory).
#[macro_export]
macro_rules! built_in_bytes {
    ($name:literal) => {{
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&include_bytes!(concat!(env!("OUT_DIR"), "/data/", $name, ".gz"))[..]), &mut v).expect("built-in file");
        v
    }};
}

/// The text of a data file: from the installed pack, else the built-in copy.
pub fn text(name: &str, built_in: &'static str) -> &'static str {
    active().and_then(|p| p.files.get(name)).map(String::as_str).unwrap_or(built_in)
}

/// Is the data in use an installed update, rather than the program's own?
pub fn updated() -> bool {
    active().is_some()
}

/// A table beside the program (names rebuilt with "Rebuild names") stands in for the built-in one;
/// a data pack installed after it was made is newer still.
pub fn beside_program(name: &str) -> Option<String> {
    let file = std::env::current_exe().ok()?.with_file_name(name);
    let when = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    if active().is_some() && when(&pack_file(&dir())) > when(&file) {
        return None;
    }
    std::fs::read_to_string(file).ok()
}

/// The data in use now.
pub fn in_use() -> &'static Info {
    active().map(|p| &p.info).unwrap_or(built_in())
}

/// Install a downloaded pack; it's used from the next start. Nothing changes unless all is well.
pub fn install(bytes: &[u8]) -> Result<Info, String> {
    install_in(&dir(), bytes, &hex(KEY), in_use().pack)
}

fn install_in(dir: &Path, bytes: &[u8], key: &[u8], now: u32) -> Result<Info, String> {
    let p = open(bytes, key)?;
    check(&p)?;
    if p.info.pack <= now {
        return Err("GitHub is still handing out the previous data. Try again in a few minutes.".into());
    }
    let file = pack_file(dir);
    if let Ok(prev) = std::fs::read(&file) {
        if open(&prev, key).is_ok_and(|q| q.info.pack < p.info.pack) {
            crate::dirs::save(&old_file(dir), prev).map_err(|e| e.to_string())?;
        }
    }
    crate::dirs::save(&file, bytes).map_err(|e| e.to_string())?;
    // the map pages that 0.2.0 and 1.0.0 unpacked here
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.starts_with("harvestable_map-") {
            let _ = std::fs::remove_file(f);
        }
    }
    Ok(p.info)
}

/// Is there an installed pack to go back from?
pub fn can_go_back() -> bool {
    active().is_some() && pack_file(&dir()).is_file()
}

/// Back to the pack before this one, or to the built-in data if there's none (from the next start).
pub fn go_back() -> Result<(), String> {
    go_back_in(&dir())
}

fn go_back_in(dir: &Path) -> Result<(), String> {
    let (file, old) = (pack_file(dir), old_file(dir));
    if old.is_file() { std::fs::rename(old, file) } else { std::fs::remove_file(file) }.map_err(|e| e.to_string())
}

/// `--check-data <file>`: would this program take that pack? (tools/package_data.py)
pub fn check_file(file: &str) -> Result<Info, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let p = open(&bytes, &hex(KEY))?;
    check(&p)?;
    Ok(p.info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{json, Value};
    use std::io::Write;

    /// The source's own data as a pack's contents.
    fn contents(pack: u32) -> Value {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let mut files = serde_json::Map::new();
        for n in ["blueprints.tsv", "missions.json", "crafting.json", "names.tsv", "rides.tsv", "vtol.tsv", "map-data.json", "map-refineries.js", "scorg_ships.tsv", "sc-refinery-data.json", "sc-refinery-prices.json", "wikelo.json"] {
            files.insert(n.into(), json!(std::fs::read_to_string(data.join(n)).unwrap()));
        }
        json!({ "format": FORMAT, "pack": pack, "game": "PTU test", "files": files })
    }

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

    #[test]
    fn only_our_sound_packs_open() {
        let k = signer(1);
        let key = k.public_key().as_ref().to_vec();
        let good = packed(&contents(5), &k);
        let p = open(&good, &key).unwrap();
        assert_eq!(p.info, Info { pack: 5, game: "PTU test".into() });
        check(&p).unwrap();
        // someone else's key, one byte changed anywhere, cut short, not a pack at all
        assert!(open(&packed(&contents(5), &signer(2)), &key).is_err());
        for at in [0, 10, 80, good.len() / 2, good.len() - 1] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert!(open(&bad, &key).is_err(), "byte {at}");
        }
        assert!(open(&good[..good.len() - 100], &key).is_err());
        assert!(open(b"404: Not Found", &key).is_err());
        assert!(open(b"", &key).is_err());
        // a later format belongs to a later program
        let mut later = contents(5);
        later["format"] = json!(FORMAT + 1);
        assert!(open(&packed(&later, &k), &key).is_err());
    }

    #[test]
    fn every_file_must_be_there_and_load() {
        let names: Vec<String> = contents(1)["files"].as_object().unwrap().keys().cloned().collect();
        assert_eq!(names.len(), 12);
        for n in names {
            for broken in [json!(""), json!("{ \"half\": "), Value::Null] {
                let mut v = contents(1);
                if broken.is_null() {
                    v["files"].as_object_mut().unwrap().remove(&n);
                } else {
                    v["files"][&n] = broken;
                }
                let p: Pack = serde_json::from_value(v).unwrap();
                assert!(check(&p).is_err(), "{n}");
            }
        }
    }

    #[test]
    fn install_go_back_and_never_backwards() {
        let d = std::env::temp_dir().join(format!("sp-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let k = signer(3);
        let key = k.public_key().as_ref().to_vec();
        let loaded = |than: u32| load(&d, &key, than).map(|p| p.info.pack);
        assert_eq!(loaded(1), None, "none installed");
        // a bad download changes nothing
        assert!(install_in(&d, b"<html>busy</html>", &key, 1).is_err());
        assert!(!pack_file(&d).exists());
        install_in(&d, &packed(&contents(2), &k), &key, 1).unwrap();
        assert_eq!(loaded(1), Some(2));
        // the same or an older one isn't taken
        assert!(install_in(&d, &packed(&contents(2), &k), &key, 2).is_err());
        assert!(install_in(&d, &packed(&contents(1), &k), &key, 2).is_err());
        install_in(&d, &packed(&contents(3), &k), &key, 2).unwrap();
        assert_eq!(loaded(1), Some(3));
        // a later program with newer data built in passes over it
        assert_eq!(loaded(3), None);
        go_back_in(&d).unwrap();
        assert_eq!(loaded(1), Some(2), "the one before");
        go_back_in(&d).unwrap();
        assert_eq!(loaded(1), None, "the built-in data");
        assert!(go_back_in(&d).is_err());
        // damaged on disk: passed over
        install_in(&d, &packed(&contents(4), &k), &key, 1).unwrap();
        let mut b = std::fs::read(pack_file(&d)).unwrap();
        b[500] ^= 1;
        std::fs::write(pack_file(&d), b).unwrap();
        assert_eq!(loaded(1), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The pack made for this source (if there is one here) must be one this program takes, and
    /// the one latest.json announces.
    #[test]
    fn the_published_pack_fits_this_program() {
        assert_eq!(hex(KEY).len(), 32);
        let latest: Value = serde_json::from_str(include_str!("../latest.json")).unwrap();
        // on GitHub's main, latest.json stays at the last release until the next one is out
        // (tools/publish_main.py): it may be behind this program's data, never ahead of it
        let pack = latest["data2"]["pack"].as_u64().unwrap() as u32;
        assert!(pack <= built_in().pack, "latest.json announces data pack {pack}, newer than this program's {}", built_in().pack);
        if pack == built_in().pack {
            assert_eq!(latest["data2"]["game"], built_in().game.as_str());
        }
        assert_eq!(latest["data2"]["format"], FORMAT);
        let f = concat!(env!("CARGO_MANIFEST_DIR"), "/dist/star-panel-data-2.bin");
        if Path::new(f).exists() {
            assert_eq!(&check_file(f).unwrap(), built_in());
        }
    }
}
