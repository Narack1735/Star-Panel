//! Downloads the speech engine and its models for voice control, when asked to (the Voice page's
//! button, or `star-panel --get-voice` from the Linux installer). They come from Vosk's own sites and
//! are only used if they're exactly the files named here.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::voice::{folder, LIBRARY, MODEL};

pub struct Part {
    url: &'static str,
    sha256: &'static str,
    pub size: u64,
    /// the folder in the archive, and a file that has to be in it
    name: &'static str,
    has: &'static str,
}

/// The engine for this computer, or None where there's none.
const ENGINE: Option<Part> = if cfg!(all(windows, target_arch = "x86_64")) {
    // libvosk.dll and the three runtime libraries it needs, side by side
    Some(Part {
        url: "https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-win64-0.3.45.zip",
        sha256: "f1dcc9cca460630f81ea8f71794f69c80bed6556d2a4e6237b5785e1d2dff34b",
        size: 14_882_445,
        name: "vosk-win64-0.3.45",
        has: LIBRARY,
    })
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(Part {
        url: "https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-linux-x86_64-0.3.45.zip",
        sha256: "bbdc8ed85c43979f6443142889770ea95cbfbc56cffb5c5dcd73afa875c5fbb2",
        size: 7_185_065,
        name: "vosk-linux-x86_64-0.3.45",
        has: LIBRARY,
    })
} else {
    None
};
const SMALL: Part = Part {
    url: "https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip",
    sha256: "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498",
    size: 41_205_931,
    name: "vosk-model-small-en-us-0.15",
    has: MODEL,
};
const LARGE: Part = Part {
    url: "https://alphacephei.com/vosk/models/vosk-model-en-us-0.22-lgraph.zip",
    sha256: "d9838b4aaa82a75c4a17f5aca300eaca129aaab2a7cbf951bafbb500eb9c4334",
    size: 130_557_655,
    name: "vosk-model-en-us-0.22-lgraph",
    has: MODEL,
};

/// Can voice control be downloaded for this computer?
pub fn available() -> bool {
    ENGINE.is_some()
}

/// What's still missing: for voice control at all, or the larger model.
pub fn missing(large: bool) -> Vec<Part> {
    let parts = if large { vec![LARGE] } else { ENGINE.into_iter().chain([SMALL]).collect() };
    parts.into_iter().filter(|p| !folder().join(p.name).join(p.has).exists()).collect()
}

pub fn megabytes(parts: &[Part]) -> u64 {
    parts.iter().map(|p| p.size).sum::<u64>().div_ceil(1_000_000)
}

const STOPPED: &str = "stopped";

/// Download, check and unpack one part into `dir`. A failure leaves nothing behind.
fn fetch(part: &Part, dir: &Path, done: &AtomicU64, stop: &AtomicBool) -> Result<(), String> {
    let work = dir.join(format!(".{}-{}", part.name, std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("Can't write to {}: {e}", dir.display()))?;
    let out = fetch_into(part, dir, &work, done, stop);
    let _ = std::fs::remove_dir_all(&work);
    out
}

fn fetch_into(part: &Part, dir: &Path, work: &Path, done: &AtomicU64, stop: &AtomicBool) -> Result<(), String> {
    let site = part.url.split('/').nth(2).unwrap_or("the site");
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20)).timeout_read(Duration::from_secs(30)).build();
    let answer = agent.get(part.url).set("User-Agent", "star-panel").call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("{site} answered {code}. Try again later."),
        ureq::Error::Transport(_) => format!("Couldn't reach {site}. Check your connection and try again."),
    })?;
    let file = work.join("part.zip");
    let mut out = std::fs::File::create(&file).map_err(|e| e.to_string())?;
    let mut from = answer.into_reader().take(part.size + 1);
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0;
    loop {
        if stop.load(Relaxed) {
            return Err(STOPPED.into());
        }
        let n = from.read(&mut buf).map_err(|_| format!("The download from {site} broke off. Try again."))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the download: {e}"))?;
        sum.update(&buf[..n]);
        got += n as u64;
        done.fetch_add(n as u64, Relaxed);
    }
    drop(out);
    if got < part.size {
        return Err(format!("The download from {site} broke off. Try again."));
    }
    let hex: String = sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if hex != part.sha256 {
        return Err(format!("The file from {site} isn't the expected one, so it wasn't used."));
    }
    let bad = |e: String| format!("Couldn't unpack the download: {e}");
    let zip = std::fs::File::open(&file).map_err(|e| bad(e.to_string()))?;
    let unpacked = work.join("unpacked");
    // (refuses names that lead out of the folder)
    zip::ZipArchive::new(zip).and_then(|mut z| z.extract(&unpacked)).map_err(|e| bad(e.to_string()))?;
    let new = unpacked.join(part.name);
    if !new.join(part.has).exists() {
        return Err(bad(format!("{} isn't in it", part.has)));
    }
    let to = dir.join(part.name);
    let _ = std::fs::remove_dir_all(&to); // half a folder from before
    std::fs::rename(&new, &to).map_err(|e| bad(e.to_string()))
}

/// A download going on in the background.
pub struct Download {
    pub total: u64,
    done: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    end: Arc<Mutex<Option<Result<(), String>>>>,
}

impl Download {
    pub fn start(parts: Vec<Part>) -> Self {
        Self::into(parts, folder())
    }

    fn into(parts: Vec<Part>, dir: PathBuf) -> Self {
        let d = Download { total: parts.iter().map(|p| p.size).sum(), done: Default::default(), stop: Default::default(), end: Default::default() };
        let (done, stop, end) = (Arc::clone(&d.done), Arc::clone(&d.stop), Arc::clone(&d.end));
        std::thread::spawn(move || {
            let r = parts.iter().try_for_each(|p| fetch(p, &dir, &done, &stop));
            *end.lock().unwrap() = Some(r);
        });
        d
    }

    pub fn bytes(&self) -> u64 {
        self.done.load(Relaxed).min(self.total)
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    /// How it ended, if it has. Err(None) = you stopped it.
    pub fn ended(&self) -> Option<Result<(), Option<String>>> {
        let end = self.end.lock().unwrap().clone()?;
        Some(end.map_err(|e| (e != STOPPED).then_some(e)))
    }
}

/// `--get-voice`: download what's missing, with the progress in the terminal, and turn voice on.
pub fn in_terminal() -> Result<(), String> {
    if !available() {
        return Err("voice control isn't available for this system yet".into());
    }
    let parts = missing(false);
    if parts.is_empty() {
        println!("  voice control is already downloaded");
    } else {
        println!("  downloading the Vosk speech engine and its small English model ({} MB)", megabytes(&parts));
        let d = Download::start(parts);
        let mut last = 101;
        loop {
            if let Some(end) = d.ended() {
                println!();
                end.map_err(|e| e.unwrap_or_default())?;
                break;
            }
            let now = d.bytes() * 100 / d.total.max(1);
            if now != last {
                print!("\r  {now} %");
                let _ = std::io::stdout().flush();
                last = now;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let mut s = crate::voice::Settings::load();
    s.on = true;
    s.save().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A web server that gives every caller the same answer.
    fn serve(head: String, body: Vec<u8>) -> &'static str {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x.zip", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in l.incoming() {
                let mut c = c.unwrap();
                let _ = c.read(&mut [0u8; 2048]);
                let _ = c.write_all(head.as_bytes());
                let _ = c.write_all(&body);
            }
        });
        Box::leak(url.into_boxed_str())
    }

    fn zipped(names: &[&str]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for n in names {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"hello").unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn sha(b: &[u8]) -> &'static str {
        let h: String = ring::digest::digest(&ring::digest::SHA256, b).as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Box::leak(h.into_boxed_str())
    }

    fn get(part: Part, dir: &Path) -> Result<(), Option<String>> {
        let d = Download::into(vec![part], dir.to_path_buf());
        loop {
            if let Some(e) = d.ended() {
                return e;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn only_the_right_file_is_used() {
        let dir = std::env::temp_dir().join(format!("sp-voice-get-{}", std::process::id()));
        let ok = |n: usize| format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n");
        let good = zipped(&["engine/lib.so"]);
        let part = |url, sha256, size| Part { url, sha256, size, name: "engine", has: "lib.so" };
        let len = good.len() as u64;
        let there = || dir.join("engine/lib.so").exists();
        let left = || std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>();

        // another file of the same length, a longer one, half of one, an error page
        let mut other = good.clone();
        *other.last_mut().unwrap() ^= 1;
        let mut longer = good.clone();
        longer.push(0);
        for (head, body, why) in [
            (ok(good.len()), other, "expected one"),
            (ok(longer.len()), longer, "expected one"),
            (ok(good.len()), good[..good.len() / 2].to_vec(), "broke off"),
            ("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(), vec![], "404"),
        ] {
            let e = get(part(serve(head, body), sha(&good), len), &dir).unwrap_err().unwrap();
            assert!(e.contains(why), "{e}");
            assert!(!there() && left().is_empty(), "{:?}", left());
        }
        // the right one
        assert_eq!(get(part(serve(ok(good.len()), good.clone()), sha(&good), len), &dir), Ok(()));
        assert!(there() && left().len() == 1);
        // right, but not what it should hold; and one that tries to write outside the folder
        for names in [&["engine/other.so"][..], &["engine/lib.so", "../../sp-escaped"][..]] {
            let z = zipped(names);
            let sub = dir.join("sub");
            assert!(get(part(serve(ok(z.len()), z.clone()), sha(&z), z.len() as u64), &sub).is_err(), "{names:?}");
        }
        assert!(!dir.parent().unwrap().join("sp-escaped").exists() && !dir.join("sp-escaped").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_parts_are_as_the_sites_have_them() {
        for p in ENGINE.into_iter().chain([SMALL, LARGE]) {
            assert!(p.url.starts_with("https://") && p.url.ends_with(&format!("{}.zip", p.name)) && p.sha256.len() == 64);
        }
    }
}
