//! Audio alerts. A short two-tone beep, generated here (no sound file needed), played with
//! PipeWire's `pw-play`, or `aplay` if that's missing. The on/off choice is remembered in
//! ~/.config/star-panel/sound-off (the file exists = sound off).

use std::path::PathBuf;
#[cfg(not(windows))]
use std::process::{Command, Stdio};

fn config_flag() -> PathBuf {
    crate::dirs::config().join("sound-off")
}

pub fn sound_enabled() -> bool {
    !config_flag().exists()
}

pub fn set_sound_enabled(on: bool) {
    let flag = config_flag();
    if on {
        let _ = std::fs::remove_file(flag);
    } else {
        let _ = crate::dirs::save(&flag, b"");
    }
}

/// A sequence of tones: (frequency in Hz, or 0 for silence; milliseconds).
fn wav(seq: &[(f32, u32)]) -> Vec<u8> {
    const RATE: u32 = 44_100;
    const VOLUME: f32 = 0.315; // 0.35 less 10%
    let mut samples: Vec<i16> = Vec::new();
    for &(freq, ms) in seq {
        let n = RATE * ms / 1000;
        if freq <= 0.0 {
            samples.extend(std::iter::repeat_n(0, n as usize));
            continue;
        }
        let fade = RATE * 6 / 1000; // 6 ms fade in/out, so there's no click
        for k in 0..n {
            let env = (k.min(n - 1 - k) as f32 / fade as f32).min(1.0);
            let v = (2.0 * std::f32::consts::PI * freq * k as f32 / RATE as f32).sin() * env * VOLUME;
            samples.push((v * i16::MAX as f32) as i16);
        }
    }
    let data_len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes()); // byte rate
    w.extend_from_slice(&2u16.to_le_bytes()); // block align
    w.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// Radar-warning beep: 520 Hz then 780 Hz, 220 ms each with an 80 ms gap, played 3 times
/// with 150 ms between repeats.
fn radr_wav() -> Vec<u8> {
    let mut seq = Vec::new();
    for rep in 0..3 {
        if rep > 0 {
            seq.push((0.0, 150));
        }
        seq.extend([(520.0, 220), (0.0, 80), (780.0, 220)]);
    }
    wav(&seq)
}

/// Play a WAV file and wait for it to end: PipeWire's pw-play (or aplay) on Linux, the
/// built-in player on Windows. False if nothing could play it.
fn play_file(file: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        crate::win::play_wav(file)
    }
    #[cfg(not(windows))]
    {
        [("pw-play", &[][..]), ("aplay", &["-q"][..])].iter().any(|(player, args)| {
            Command::new(player).args(*args).arg(file).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
        })
    }
}

/// Play a generated sound in the background. Does nothing if sound is off or no player exists.
fn play(name: &'static str, bytes: Vec<u8>) {
    if !sound_enabled() {
        return;
    }
    std::thread::spawn(move || {
        let file = crate::dirs::cache().join(name);
        // rewritten every time (it's tiny), so changes to the tone always take effect
        if crate::dirs::save_cache(&file, bytes).is_err() {
            return;
        }
        play_file(&file);
    });
}

/// RADR light came on.
pub fn radr() {
    play("radr-beep.wav", radr_wav());
}

/// Threat level went up: a rising pair for Alert, three quick high pairs for Danger.
pub fn threat(danger: bool) {
    if danger {
        let mut seq = Vec::new();
        for rep in 0..3 {
            if rep > 0 {
                seq.push((0.0, 70));
            }
            seq.extend([(880.0, 110), (0.0, 40), (1175.0, 110)]);
        }
        play("threat-danger.wav", wav(&seq));
    } else {
        play("threat-alert.wav", wav(&[(587.0, 160), (0.0, 60), (880.0, 200)]));
    }
}

/// Voice control pressed the key: one quick high tick.
pub fn voice_done() {
    play("voice-done.wav", wav(&[(1320.0, 45)]));
}

/// Voice control didn't: one low tone.
pub fn voice_no() {
    play("voice-no.wav", wav(&[(330.0, 170)]));
}

/// Voice control wants to hear "confirm": says so, or with callouts off the same note twice. How long
/// that takes: it mustn't hear the word from itself.
pub fn voice_ask() -> std::time::Duration {
    let s = voice_settings();
    let line = VOICE.iter().find(|(k, _)| *k == "please_confirm").map(|(_, w)| *w).filter(|_| s.on);
    let sound = line.map(|w| scaled(w, s.volume)).unwrap_or_else(|| wav(&[(880.0, 90), (0.0, 70), (880.0, 90)]));
    let long = length(&sound);
    if !sound_enabled() {
        return std::time::Duration::ZERO;
    }
    play("voice-ask.wav", sound);
    long + std::time::Duration::from_millis(300) // the player starting, and the room's echo
}

/// How long a 16-bit mono WAV plays.
fn length(wav: &[u8]) -> std::time::Duration {
    let rate = wav.get(28..32).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).unwrap_or(0).max(1); // bytes a second
    std::time::Duration::from_secs_f64(wav.len().saturating_sub(44) as f64 / rate as f64)
}

/// Voice control heard its wake word: one short, soft rising blip.
pub fn listening() {
    play("listening.wav", wav(&[(740.0, 60), (0.0, 20), (1110.0, 80)]));
}

/// Something (hydrogen, oxygen, body temperature) is about to run out: two low falling tones.
pub fn running_out() {
    play("running-out.wav", wav(&[(660.0, 260), (0.0, 90), (440.0, 380)]));
}

// ---------------------------------------------------------------- radiation ticking

/// Clicks per second for a radiation rate: ~1.5/s when barely exposed, up to 10/s.
pub fn clicks_per_sec(rate: f64) -> f64 {
    if rate <= 0.0 {
        return 0.0;
    }
    (1.5 + 8.5 * (1.0 - (-rate).exp())).clamp(1.0, 10.0)
}

/// One second of Geiger clicks at `cps`, irregularly spaced like a real counter.
fn geiger_wav(cps: f64, seed: u64) -> Vec<u8> {
    let mut seq: Vec<(f32, u32)> = Vec::new();
    let mut x = seed | 1;
    let mut rnd = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % 10_000) as f64 / 10_000.0
    };
    let mut t = 0.0;
    while t < 1000.0 {
        // exponential gaps (a Poisson process), at least 25 ms apart
        let gap = (-(1.0 - rnd()).max(1e-6).ln() / cps * 1000.0).max(25.0);
        let gap = gap.min(1000.0 - t);
        if gap >= 1.0 {
            seq.push((0.0, gap as u32));
        }
        t += gap;
        if t < 995.0 {
            seq.push((2600.0 + rnd() as f32 * 1400.0, 4)); // a 4 ms click
            t += 4.0;
        }
    }
    wav(&seq)
}

static GEIGER_CPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static GEIGER_SET: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Set the radiation rate (0 = silent). Starts the ticking thread on first use; it plays
/// one-second batches while there's exposure and sound is on, and idles otherwise.
pub fn geiger(rate: f64) {
    use std::sync::atomic::Ordering;
    use std::sync::Once;
    GEIGER_CPS.store((clicks_per_sec(rate) * 100.0) as u32, Ordering::Relaxed);
    if let Ok(mut t) = GEIGER_SET.lock() {
        *t = Some(std::time::Instant::now());
    }
    static START: Once = Once::new();
    START.call_once(|| {
        std::thread::spawn(|| {
            let file = crate::dirs::cache().join("geiger.wav");
            let mut seed = 0x9e3779b97f4a7c15u64;
            loop {
                // not refreshed for 2 s (window minimised or closed): treat as no exposure
                let fresh = GEIGER_SET.lock().ok().and_then(|t| *t).map(|t| t.elapsed() < std::time::Duration::from_secs(2)).unwrap_or(false);
                let cps = if fresh { GEIGER_CPS.load(Ordering::Relaxed) as f64 / 100.0 } else { 0.0 };
                if cps <= 0.0 || !sound_enabled() {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    continue;
                }
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                if crate::dirs::save_cache(&file, geiger_wav(cps, seed)).is_err() {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    continue;
                }
                let start = std::time::Instant::now();
                let played = play_file(&file);
                if !played || start.elapsed() < std::time::Duration::from_millis(500) {
                    std::thread::sleep(std::time::Duration::from_secs(1)); // no player: don't spin
                }
            }
        });
    });
}

// ---------------------------------------------------------------- voice callouts

/// Pre-generated voice lines (tools/gen_voice.py, Piper, "Alba" voice, CC BY 4.0).
const VOICE: &[(&str, &[u8])] = &[
    ("warning", include_bytes!("../data/voice/warning.wav")),
    ("please_confirm", include_bytes!("../data/voice/please_confirm.wav")),
    ("danger", include_bytes!("../data/voice/danger.wav")),
    ("missile_lock", include_bytes!("../data/voice/missile_lock.wav")),
    ("missile_warning", include_bytes!("../data/voice/missile_warning.wav")),
    ("radar_warning", include_bytes!("../data/voice/radar_warning.wav")),
    ("proximity", include_bytes!("../data/voice/proximity.wav")),
    ("taking_hits", include_bytes!("../data/voice/taking_hits.wav")),
    ("shields_dropping", include_bytes!("../data/voice/shields_dropping.wav")),
    ("shields_down", include_bytes!("../data/voice/shields_down.wav")),
    ("front_shields_down", include_bytes!("../data/voice/front_shields_down.wav")),
    ("rear_shields_down", include_bytes!("../data/voice/rear_shields_down.wav")),
    ("left_shields_down", include_bytes!("../data/voice/left_shields_down.wav")),
    ("right_shields_down", include_bytes!("../data/voice/right_shields_down.wav")),
    ("top_shields_down", include_bytes!("../data/voice/top_shields_down.wav")),
    ("bottom_shields_down", include_bytes!("../data/voice/bottom_shields_down.wav")),
    ("hull_damage", include_bytes!("../data/voice/hull_damage.wav")),
    ("hull_critical", include_bytes!("../data/voice/hull_critical.wav")),
    ("altitude", include_bytes!("../data/voice/altitude.wav")),
    ("check_altitude", include_bytes!("../data/voice/check_altitude.wav")),
    ("radar_500", include_bytes!("../data/voice/radar_500.wav")),
    ("radar_400", include_bytes!("../data/voice/radar_400.wav")),
    ("radar_300", include_bytes!("../data/voice/radar_300.wav")),
    ("radar_200", include_bytes!("../data/voice/radar_200.wav")),
    ("radar_100", include_bytes!("../data/voice/radar_100.wav")),
    ("radar_50", include_bytes!("../data/voice/radar_50.wav")),
    ("radar_20", include_bytes!("../data/voice/radar_20.wav")),
    ("radar_10", include_bytes!("../data/voice/radar_10.wav")),
    ("radar_5", include_bytes!("../data/voice/radar_5.wav")),
    ("job_complete", include_bytes!("../data/voice/job_complete.wav")),
    ("health_critical", include_bytes!("../data/voice/health_critical.wav")),
    ("taking_damage", include_bytes!("../data/voice/taking_damage.wav")),
    ("oxygen_low", include_bytes!("../data/voice/oxygen_low.wav")),
    ("oxygen_critical", include_bytes!("../data/voice/oxygen_critical.wav")),
    ("radiation_detected", include_bytes!("../data/voice/radiation_detected.wav")),
    ("quantum_ready", include_bytes!("../data/voice/quantum_ready.wav")),
    ("quantum_aligning", include_bytes!("../data/voice/quantum_aligning.wav")),
    ("quantum_engaged", include_bytes!("../data/voice/quantum_engaged.wav")),
    ("arriving", include_bytes!("../data/voice/arriving.wav")),
    ("entering_armistice", include_bytes!("../data/voice/entering_armistice.wav")),
    ("leaving_armistice", include_bytes!("../data/voice/leaving_armistice.wav")),
    ("jurisdiction_change", include_bytes!("../data/voice/jurisdiction_change.wav")),
    ("clearance_requested", include_bytes!("../data/voice/clearance_requested.wav")),
    ("changing_configuration", include_bytes!("../data/voice/changing_configuration.wav")),
    ("contract_10min", include_bytes!("../data/voice/contract_10min.wav")),
    ("contract_2min", include_bytes!("../data/voice/contract_2min.wav")),
    ("contract_objective", include_bytes!("../data/voice/contract_objective.wav")),
    ("crime_stat_increased", include_bytes!("../data/voice/crime_stat_increased.wav")),
    ("crime_stat_cleared", include_bytes!("../data/voice/crime_stat_cleared.wav")),
    ("telemetry_connected", include_bytes!("../data/voice/telemetry_connected.wav")),
];

/// Voice categories, in the settings order.
pub const VOICE_CATEGORIES: [&str; 6] = ["Threat", "Life support", "Navigation", "Contracts and law", "System", "Altitude callouts (500 … 5 m)"];

fn category(key: &str) -> usize {
    match key {
        "oxygen_low" | "oxygen_critical" | "radiation_detected" | "health_critical" | "taking_damage" => 1,
        "quantum_ready" | "quantum_aligning" | "quantum_engaged" | "arriving" | "job_complete" | "entering_armistice" | "leaving_armistice" | "jurisdiction_change"
        | "clearance_requested" | "changing_configuration" => 2,
        "contract_10min" | "contract_2min" | "contract_objective" | "crime_stat_increased" | "crime_stat_cleared" => 3,
        "telemetry_connected" => 4,
        k if k.starts_with("radar_") && k != "radar_warning" => 5,
        _ => 0,
    }
}

#[derive(Clone, PartialEq)]
pub struct VoiceSettings {
    pub on: bool,
    pub volume: f32,
    pub categories: [bool; 6],
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings { on: true, volume: 0.8, categories: [true; 6] }
    }
}

fn voice_file() -> PathBuf {
    crate::dirs::config().join("voice.json")
}

impl VoiceSettings {
    pub fn load() -> Self {
        let mut s = VoiceSettings::default();
        if let Some(v) = std::fs::read_to_string(voice_file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
            s.on = v["on"].as_bool().unwrap_or(true);
            s.volume = v["volume"].as_f64().unwrap_or(0.8).clamp(0.0, 1.0) as f32;
            if let Some(a) = v["categories"].as_array() {
                for (i, c) in a.iter().take(6).enumerate() {
                    s.categories[i] = c.as_bool().unwrap_or(true);
                }
            }
        }
        s
    }
    pub fn save(&self) {
        let _ = crate::dirs::save(&voice_file(), serde_json::json!({ "on": self.on, "volume": self.volume, "categories": self.categories }).to_string());
    }
}

static VOICE_SETTINGS: std::sync::Mutex<Option<VoiceSettings>> = std::sync::Mutex::new(None);
/// Lines waiting to be spoken, and when each was asked for.
type Waiting = std::collections::VecDeque<(&'static str, std::time::Instant)>;
static VOICE_QUEUE: std::sync::Mutex<Waiting> = std::sync::Mutex::new(Waiting::new());
static VOICE_WAKE: std::sync::Condvar = std::sync::Condvar::new();
static VOICE_RECENT: std::sync::Mutex<Vec<(&'static str, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

pub fn voice_settings() -> VoiceSettings {
    let mut g = VOICE_SETTINGS.lock().unwrap();
    g.get_or_insert_with(VoiceSettings::load).clone()
}

/// Read the voice settings again from disk (the OpenDeck plugin runs apart from the window,
/// which is where they're changed).
pub fn reload_voice_settings() {
    *VOICE_SETTINGS.lock().unwrap() = Some(VoiceSettings::load());
}

pub fn set_voice_settings(s: VoiceSettings) {
    s.save();
    *VOICE_SETTINGS.lock().unwrap() = Some(s);
}

/// A copy of a voice WAV with its volume scaled (16-bit PCM after a 44-byte header).
fn scaled(wav: &[u8], volume: f32) -> Vec<u8> {
    let mut out = wav.to_vec();
    if out.len() > 44 && volume < 0.999 {
        for c in out[44..].chunks_exact_mut(2) {
            let v = i16::from_le_bytes([c[0], c[1]]) as f32 * volume;
            c.copy_from_slice(&(v.clamp(-32768.0, 32767.0) as i16).to_le_bytes());
        }
    }
    out
}

/// How pressing a line is (0 = first) and how long it may wait before it's old news.
fn urgency(key: &str) -> (u8, std::time::Duration) {
    let (rank, secs) = match (key, category(key)) {
        ("missile_lock" | "missile_warning", _) => (0, 8),
        (_, 0) => (1, 5), // threats, and flying at the ground
        (_, 5) => (2, 2), // altitude callouts: "Fifty" is wrong a moment later
        _ => (3, 20),
    };
    (rank, std::time::Duration::from_secs(secs))
}

/// The line to speak next: the most pressing, the oldest of those. Lines that waited too long go.
fn next_line(q: &mut Waiting, now: std::time::Instant) -> Option<&'static str> {
    q.retain(|(k, at)| now.saturating_duration_since(*at) <= urgency(k).1);
    let i = (0..q.len()).min_by_key(|&i| urgency(q[i].0).0)?;
    q.remove(i).map(|(k, _)| k)
}

/// Speaks the waiting lines, one at a time.
fn speak() {
    // the plugin speaks too (its own program): each has its own file
    let file = crate::dirs::cache().join(if crate::opendeck::launched_by_opendeck() { "voice-deck.wav" } else { "voice.wav" });
    loop {
        let key = {
            let mut q = VOICE_QUEUE.lock().unwrap();
            loop {
                if let Some(k) = next_line(&mut q, std::time::Instant::now()) {
                    break k;
                }
                q = VOICE_WAKE.wait(q).unwrap();
            }
        };
        if let Some((_, wav)) = VOICE.iter().find(|(k, _)| *k == key) {
            if crate::dirs::save_cache(&file, scaled(wav, voice_settings().volume)).is_ok() {
                play_file(&file);
            }
        }
    }
}

/// Say a voice line if voice is on for its category (one at a time, never the same line twice
/// within 5 s). Returns false when it won't be spoken, so the caller can play a tone instead.
pub fn say(key: &str) -> bool {
    let s = voice_settings();
    if !sound_enabled() || !s.on || !s.categories[category(key)] {
        return false;
    }
    let Some((k, _)) = VOICE.iter().find(|(k, _)| *k == key) else { return false };
    {
        let mut recent = VOICE_RECENT.lock().unwrap();
        recent.retain(|(_, t)| t.elapsed() < std::time::Duration::from_secs(5));
        if recent.iter().any(|(r, _)| r == k) {
            return true; // just said it: counts as spoken
        }
        recent.push((k, std::time::Instant::now()));
    }
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(speak);
    });
    VOICE_QUEUE.lock().unwrap().push_back((k, std::time::Instant::now()));
    VOICE_WAKE.notify_one();
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn pressing_lines_first_and_no_old_news() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut q = super::Waiting::new();
        for k in ["contract_objective", "radar_100", "shields_down", "missile_warning", "taking_hits"] {
            q.push_back((k, t0));
        }
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        assert_eq!(super::next_line(&mut q, at(0.0)), Some("missile_warning"));
        assert_eq!(super::next_line(&mut q, at(1.0)), Some("shields_down"));
        assert_eq!(super::next_line(&mut q, at(2.0)), Some("taking_hits"));
        // the height called out 3 s ago is wrong by now; the contract line can still be said
        assert_eq!(super::next_line(&mut q, at(3.0)), Some("contract_objective"));
        assert_eq!(super::next_line(&mut q, at(3.0)), None);
        // every line has a place in the order, and only missiles come first
        for (k, _) in super::VOICE {
            assert_eq!(super::urgency(k).0 == 0, k.starts_with("missile_"), "{k}");
        }
    }

    #[test]
    fn geiger_rates() {
        assert_eq!(super::clicks_per_sec(0.0), 0.0);
        let low = super::clicks_per_sec(0.05);
        let high = super::clicks_per_sec(5.0);
        assert!(low >= 1.0 && low < 2.5 && high > 9.0 && high <= 10.0, "{low} {high}");
        let w = super::geiger_wav(5.0, 42);
        let data_len = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert!((data_len as f64 / 2.0 / 44_100.0 - 1.0).abs() < 0.02); // one second
    }

    #[test]
    fn voice_lines_are_wavs() {
        let ask = super::VOICE.iter().find(|(k, _)| *k == "please_confirm").unwrap().1;
        assert!((0.5..2.5).contains(&super::length(ask).as_secs_f64()), "{:?}", super::length(ask));
        assert_eq!(super::VOICE.len(), 50);
        for (k, w) in super::VOICE {
            assert_eq!(&w[0..4], b"RIFF", "{k}");
            assert!(w.len() > 2000, "{k} too short");
        }
        let half = super::scaled(super::VOICE[0].1, 0.5);
        assert_eq!(half.len(), super::VOICE[0].1.len());
    }

    #[test]
    fn wav_header_is_valid() {
        let w = super::radr_wav();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        let data_len = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(w.len(), 44 + data_len);
    }
}
