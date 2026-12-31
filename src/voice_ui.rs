//! The Voice page of the Star-Panel window: what it heard and the key it pressed or would press, the
//! commands (yours to change), and training on your voice. The microphone is open only while it
//! listens, trains, or a Talk key is held.
//!
//! Voice control runs for as long as the window is open, whichever page is showing: everything from
//! the microphone to the key press is on threads of its own (a desktop may stop drawing a window
//! that's covered by the game).
//!
//! Your verdicts (right / wrong / woke by mistake) go to <data>/voice/trial.log with the command
//! that was recognised: never the sound, and never speech that wasn't meant for it.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::voice_get;
use crate::keys::{Bindings, KeySink, Keyboard};
use crate::opendeck::FLIGHT_READY;
use crate::voice::{self, Command, Event, Set, Settings, Take, Verdict, STATES, TAP, WAKES};

/// What the listening thread and the window share.
struct Shared {
    want: Mutex<Want>,
    show: Mutex<Show>,
    /// the Talk button or Space here, and the deck's Talk key: when they last said they're held
    talk: [Mutex<Option<Instant>>; 2],
    /// when this window last had the keyboard (a key pressed then would come back to it)
    front: Mutex<Option<Instant>>,
    /// the window is gone
    stop: AtomicBool,
}

#[derive(Clone)]
struct Want {
    listen: bool,
    wake_on: bool,
    set: Arc<Set>,
    /// training this (None inside = the wake word) instead of obeying
    train: Option<Option<usize>>,
}

#[derive(Default)]
struct Show {
    rows: VecDeque<Row>,
    /// the last result, for the deck key: what, how it went, and when
    last: Option<(String, &'static str, Instant)>,
    takes: Vec<Take>,
    /// does the model know this word? (None = asked, not answered yet)
    words: HashMap<String, Option<bool>>,
    ready: bool,
    woke_at: Option<Instant>,
    level: f32,
    awake: bool,
    running: bool,
    error: Option<String>,
}

/// An open microphone: its sound (16 kHz mono, 16-bit little-endian) and what closes it.
struct Mic {
    sound: Box<dyn Read + Send>,
    close: Box<dyn FnOnce()>,
}

/// SC_VOICE_FILE=<raw file or pipe>: recorded speech instead of the microphone, for testing the window.
fn recorded() -> Option<std::io::Result<Mic>> {
    let f = std::env::var_os("SC_VOICE_FILE")?;
    Some(std::fs::File::open(f).map(|f| Mic { sound: Box::new(f), close: Box::new(|| ()) }))
}

#[cfg(not(windows))]
fn microphone(mic: &str) -> std::io::Result<Mic> {
    if let Some(m) = recorded() {
        return m;
    }
    let mut child = record(mic)?;
    let sound = Box::new(child.stdout.take().expect("piped"));
    Ok(Mic { sound, close: Box::new(move || {
        let _ = child.kill(); // the microphone is closed, not just ignored
        let _ = child.wait();
    }) })
}

#[cfg(windows)]
fn microphone(mic: &str) -> std::io::Result<Mic> {
    if let Some(m) = recorded() {
        return m;
    }
    let (open, sound) = crate::mic_win::open(mic)?;
    Ok(Mic { sound, close: Box::new(move || drop(open)) })
}

/// The microphone as 16 kHz mono sound. It's tied to the device itself: sound programs (Easy
/// Effects) move recordings to an input of their own, which may have the game's sound mixed in.
#[cfg(not(windows))]
fn record(mic: &str) -> std::io::Result<std::process::Child> {
    use std::process::{Command, Stdio};
    let rate = voice::RATE.to_string();
    let mic = if mic.is_empty() { default_mic().unwrap_or_else(|| "auto".into()) } else { mic.to_string() };
    Command::new("pw-record")
        .args(["--target", &mic, "-P", "{ node.name=star-panel-voice node.dont-move=true node.dont-reconnect=true }"])
        .args(["--rate", &rate, "--channels", "1", "--format", "s16", "--raw", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        // no PipeWire: whatever ALSA calls the default
        .or_else(|_| Command::new("arecord").args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", &rate]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn())
}

/// What a program says, if it's there and works.
#[cfg(not(windows))]
fn says(program: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(program).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

#[cfg(not(windows))]
fn default_mic() -> Option<String> {
    let s = says("wpctl", &["inspect", "@DEFAULT_AUDIO_SOURCE@"])?;
    s.lines().find_map(|l| Some(l.split_once("node.name = \"")?.1.trim_end_matches('"').to_string()))
}

/// The microphones there are: (the desktop's name for it, as people know it).
#[cfg(not(windows))]
fn mics() -> Vec<(String, String)> {
    let all: Value = says("pw-dump", &[]).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    mics_in(&all)
}
#[cfg(windows)]
fn mics() -> Vec<(String, String)> {
    crate::mic_win::list()
}

#[cfg_attr(windows, allow(dead_code))]
fn mics_in(all: &Value) -> Vec<(String, String)> {
    let nodes = all.as_array().into_iter().flatten().filter_map(|n| n.pointer("/info/props"));
    nodes.filter(|p| p["media.class"] == "Audio/Source").filter_map(|p| Some((p["node.name"].as_str()?.to_string(), p["node.description"].as_str().unwrap_or("?").to_string()))).collect()
}

impl Shared {
    fn talking(&self) -> bool {
        self.talk.iter().any(|t| t.lock().unwrap().is_some_and(|t| t.elapsed() < voice::TALK_LOST))
    }
}

/// Presses keys, one command at a time, on a thread of its own (a hold takes a while).
/// `ready` = key pressing is on: the virtual keyboard is made then, not at the first command, or the
/// game hasn't noticed it yet and misses that one.
/// What the presser does for a command.
enum Order {
    /// press these keys for this long
    Keys(Vec<u16>, u32),
    /// ask the game (command name, action, held ms), with its keys in case the game doesn't take it
    Game(String, String, u32, Option<Vec<u16>>),
}

fn presser(ready: impl Fn() -> bool + Send + 'static, shared: Arc<Shared>) -> mpsc::Sender<Order> {
    let (send, orders) = mpsc::channel::<Order>();
    std::thread::spawn(move || {
        let mut keyboard: Option<Keyboard> = None;
        loop {
            if keyboard.is_none() && ready() {
                keyboard = Keyboard::open().ok();
            }
            let order = match orders.recv_timeout(Duration::from_millis(300)) {
                Ok(o) => o,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            match order {
                Order::Keys(codes, ms) => {
                    if let Some(k) = keyboard.as_mut() {
                        press(k, &codes, ms);
                    }
                }
                Order::Game(name, action, ms, keys) => {
                    let game = crate::actions::shared();
                    let hold = (ms > voice::TAPPED).then(|| Duration::from_millis(ms as u64));
                    let answer = if game.trigger("voice", &action, hold) { game.answer_for("voice", &action) } else { Some(crate::actions::Answer::NotTaken) };
                    let said = match answer {
                        // the game didn't take it: its key, if the game is the window in front
                        Some(crate::actions::Answer::NotTaken) => match (keys, keyboard.as_mut()) {
                            (Some(codes), Some(k)) if voice::game_in_front() != Some(false) => {
                                press(k, &codes, ms);
                                None
                            }
                            _ => Some("the game didn't take it, and no key went".to_string()),
                        },
                        Some(crate::actions::Answer::Refused(why)) => Some(format!("the game: {why}")),
                        None => Some("the game didn't answer".to_string()),
                        _ => None,
                    };
                    if let Some(result) = said {
                        crate::alerts::voice_no();
                        let mut show = shared.show.lock().unwrap();
                        show.last = Some((name.clone(), "no", Instant::now()));
                        show.rows.push_back(Row { at: crate::session::clock(crate::now_secs()), heard: name, result, col: WARN, kind: "", mark: Mark::None });
                    }
                }
            }
        }
    });
    send
}

/// Down, held, up: once.
fn press(k: &mut dyn KeySink, codes: &[u16], ms: u32) {
    k.press(codes);
    std::thread::sleep(Duration::from_millis(ms.clamp(voice::TAPPED, 3000) as u64));
    k.release(codes);
}

/// Turns what was understood into a key press and a line in the window.
struct Hands {
    live: Arc<Mutex<crate::telemetry::Live>>,
    /// what the window knows about the game, as text
    state: Arc<Mutex<String>>,
    bindings: Bindings,
    /// not listening until then: "Please confirm" from a loudspeaker would confirm itself
    deaf: Option<Instant>,
    keys: mpsc::Sender<Order>,
    /// "flight ready": the engines, once the power is on
    ready: voice::Follow,
}

impl Hands {
    /// Send a command to the game. What became of it, its colour, how it went, and whether anything was sent.
    fn send(&mut self, c: &voice::Command, live: &Value, set: &Set, shared: &Shared) -> (String, Color32, &'static str, bool) {
        let game = crate::actions::shared();
        match voice::judge(c, live, &mut self.bindings, &|a| game.offers(a).is_some()) {
            Verdict::Game(action, ms, keys_too) => {
                // no key: the game needn't be the window in front, nor on this PC
                let running = crate::find_game().is_some() || crate::telemetry::game_pc().is_some();
                match voice::may_press(set.settings.press, running, None) {
                    Ok(()) => {
                        let keys = self.bindings.combo(&c.action).filter(|_| keys_too);
                        let _ = self.keys.send(Order::Game(c.name.clone(), action, ms, keys));
                        ("done by the game".into(), OK, "done", true)
                    }
                    Err(_) if !set.settings.press => ("the game would do it".into(), OK, "done", false),
                    Err(why) => (format!("not done: {why}"), WARN, "no", false),
                }
            }
            Verdict::Press(k, ms) => {
                let held = if ms > 100 { format!(" for {:.1} s", ms as f32 / 1000.0) } else { String::new() };
                let k = format!("{}{held}", k.to_uppercase());
                let may = voice::may_press(set.settings.press, crate::find_game().is_some(), if !set.settings.press { None } else if shared.front.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(1200)) { Some(false) } else { voice::game_in_front() });
                match (may, self.bindings.combo(&c.action)) {
                    (Ok(()), Some(codes)) => {
                        let _ = self.keys.send(Order::Keys(codes, ms));
                        (format!("pressed {k}"), OK, "done", true)
                    }
                    (Err(_), _) if !set.settings.press => (format!("would press {k}"), OK, "done", false),
                    (Err(why), _) => (format!("not pressed: {why}"), WARN, "no", false),
                    _ => ("no key bound in the game".into(), WARN, "no", false),
                }
            }
            // (it says itself how it went, once it's done)
            Verdict::Ours => match crate::read_link::read() {
                Ok(()) => ("reading it".into(), OK, "ours", false),
                Err(why) => (format!("not done: {why}"), WARN, "no", false),
            },
            Verdict::Already => ("already so: no key".into(), BLUE, "done", false),
            Verdict::Unsure => ("not pressed: the game doesn't say if it's on or off".into(), WARN, "no", false),
            Verdict::Elsewhere(why) => (format!("not pressed: {why}"), WARN, "no", false),
            Verdict::Unbound => ("no key bound in the game".into(), WARN, "no", false),
        }
    }

    /// The second half of "flight ready", when the ship reports its power. Called all the time.
    fn follow(&mut self, set: &Set, shared: &Shared) {
        if !self.ready.waiting() {
            return;
        }
        let live = self.live.lock().map(|l| l.to_value()).unwrap_or(Value::Null);
        let Some(c) = self.ready.due(&live) else { return };
        let (text, col, how, _) = self.send(&c, &live, set, shared);
        if how == "no" {
            crate::alerts::voice_no();
        }
        let result = format!("engines: {text}");
        log(&c.name, &result);
        let mut show = shared.show.lock().unwrap();
        if how == "no" {
            show.last = Some((c.name.clone(), how, Instant::now()));
        }
        show.rows.push_back(Row { at: crate::session::clock(crate::now_secs()), heard: c.name, result, col, kind: "", mark: Mark::None });
    }

    fn act(&mut self, e: Event, set: &Set, shared: &Shared) {
        let name = |i: usize| set.settings.commands[i].name.clone();
        let (heard, result, col, kind, how) = match e {
            Event::Woke => {
                shared.show.lock().unwrap().woke_at = Some(Instant::now());
                return crate::alerts::listening();
            }
            Event::Command(i, sure) => {
                let state: Value = self.state.lock().ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
                if let Some(log) = state["log"].as_str() {
                    self.bindings.follow(std::path::Path::new(&log));
                }
                let live = self.live.lock().map(|l| l.to_value()).unwrap_or(Value::Null);
                let c = &set.settings.commands[i];
                let own = self.bindings.combo(FLIGHT_READY).is_some() || crate::actions::shared().offers(FLIGHT_READY).is_some();
                let (text, col, how) = match self.ready.said(c, &live, own) {
                    Some(step) => {
                        let (mut text, col, how, sent) = self.send(&step, &live, set, shared);
                        if sent && self.ready.went(c, &step, &live) {
                            text += ", engines next";
                        }
                        (text, col, how)
                    }
                    None => ("already on its way: no key".into(), BLUE, "done"),
                };
                (c.name.clone(), format!("{text}  ·  {:.0}% sure", sure * 100.0), col, "command", how)
            }
            Event::Confirm(i) => (name(i), "say \"confirm\" or \"cancel\"".into(), WARN, "command", "ask"),
            Event::Cancelled => ("Cancelled".into(), "no key".into(), DIM, "", "no"),
            Event::Unknown(_) => ("Not a command".into(), "no key".into(), DIM, "wake", "no"),
            Event::Nothing => ("Nothing followed".into(), "no key".into(), DIM, "wake", ""),
        };
        match how {
            "done" => crate::alerts::voice_done(),
            "ask" => self.deaf = Some(Instant::now() + crate::alerts::voice_ask()),
            "no" => crate::alerts::voice_no(),
            _ => {}
        }
        // what was done about each command, to look back at (never what else was said)
        if kind == "command" {
            log(&heard, &result);
        }
        let mut show = shared.show.lock().unwrap();
        if !how.is_empty() {
            show.last = Some((heard.clone(), how, Instant::now()));
        }
        show.rows.push_back(Row { at: crate::session::clock(crate::now_secs()), heard, result, col, kind, mark: Mark::None });
    }
}

fn log(heard: &str, result: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(voice::folder().join("commands.log")) {
        let _ = writeln!(f, "{}\t{heard}\t{result}", crate::session::clock(crate::now_secs()));
    }
}

/// Answers the deck's Talk and Listen keys.
fn deck(sock: std::net::UdpSocket, shared: Arc<Shared>, ctx: egui::Context) {
    let mut b = [0u8; 32];
    let _ = sock.set_read_timeout(Some(Duration::from_millis(300)));
    while !shared.stop.load(Relaxed) {
        let Ok((n, from)) = sock.recv_from(&mut b) else { continue };
        match &b[..n] {
            b"talk" => *shared.talk[1].lock().unwrap() = Some(Instant::now()),
            b"quiet" => *shared.talk[1].lock().unwrap() = None,
            b"listen" => {
                let mut want = shared.want.lock().unwrap();
                want.listen = !want.listen;
                ctx.request_repaint();
            }
            _ => {}
        }
        let want = shared.want.lock().unwrap().clone();
        let show = shared.show.lock().unwrap();
        let last = show.last.as_ref().filter(|(_, _, t)| t.elapsed() < Duration::from_millis(2500)).map(|(what, how, _)| serde_json::json!({ "what": what, "how": how }));
        let state = serde_json::json!({ "listen": want.listen, "open": show.running, "awake": show.awake, "press": want.set.settings.press, "ready": show.ready, "last": last });
        drop(show);
        let _ = sock.send_to(state.to_string().as_bytes(), from);
    }
}

fn listen(shared: Arc<Shared>, mut hands: Hands, ctx: egui::Context) {
    let fail = |e: String| {
        shared.show.lock().unwrap().error = Some(e);
        shared.want.lock().unwrap().listen = false;
        ctx.request_repaint();
    };
    // loaded at once: it also answers which words it knows
    let mut e = match voice::Ears::open(&voice::folder(), Arc::clone(&shared.want.lock().unwrap().set)) {
        Ok(e) => e,
        Err(x) => return fail(x),
    };
    shared.show.lock().unwrap().ready = true;
    let mut set = Arc::clone(&shared.want.lock().unwrap().set);
    let answer = |e: &voice::Ears| {
        for (w, known) in shared.show.lock().unwrap().words.iter_mut().filter(|(_, k)| k.is_none()) {
            *known = Some(e.knows(w));
        }
    };
    // new commands or another model, as soon as they're chosen
    let refresh = |e: &mut voice::Ears, set: &mut Arc<Set>, new: &Arc<Set>| -> Result<(), String> {
        if Arc::ptr_eq(new, set) {
            return Ok(());
        }
        if new.settings.model != set.settings.model {
            shared.show.lock().unwrap().ready = false;
            *e = voice::Ears::open(&voice::folder(), Arc::clone(new))?;
            let mut show = shared.show.lock().unwrap();
            show.ready = true;
            show.words.clear();
        } else {
            e.set(Arc::clone(new))?;
        }
        *set = Arc::clone(new);
        Ok(())
    };
    // a Talk key is followed a little past its release: the last word is often still being said
    let mut talked: Option<Instant> = None;
    let mut talking = || {
        if shared.talking() {
            talked = Some(Instant::now());
        }
        talked.is_some_and(|t| t.elapsed() < Duration::from_millis(250))
    };
    let mut closed = Instant::now();
    while !shared.stop.load(Relaxed) {
        let want = shared.want.lock().unwrap().clone();
        if let Err(x) = refresh(&mut e, &mut set, &want.set) {
            return fail(x);
        }
        answer(&e);
        hands.follow(&set, &shared);
        if !want.listen && !talking() {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }
        e.skip(closed.elapsed());
        let mut mic = match microphone(&want.set.settings.mic) {
            Ok(m) => m,
            Err(e) => {
                fail(format!("no microphone: {e}"));
                continue;
            }
        };
        let mut sound = std::mem::replace(&mut mic.sound, Box::new(std::io::empty()));
        let mut training = None;
        let mut bytes = [0u8; 3200]; // a tenth of a second
        let mic_name = want.set.settings.mic.clone();
        shared.show.lock().unwrap().running = true;
        loop {
            let want = shared.want.lock().unwrap().clone();
            let held = talking();
            if !(want.listen || held) || want.set.settings.mic != mic_name || shared.stop.load(Relaxed) {
                break;
            }
            if let Err(x) = refresh(&mut e, &mut set, &want.set) {
                return fail(x);
            }
            answer(&e);
            if want.train != training {
                e.clear();
                training = want.train;
            }
            e.wake_on = want.wake_on;
            let mut got = if training.is_none() { e.hold(held) } else { Vec::new() };
            if sound.read_exact(&mut bytes).is_err() {
                fail("the microphone stopped".into());
                break;
            }
            let mut s: Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            if hands.deaf.is_some_and(|t| Instant::now() < t) {
                s.fill(0);
            }
            let take = match training {
                Some(target) => e.train(&s, target),
                None => {
                    got.extend(e.hear(&s));
                    None
                }
            };
            let loud = (s.iter().map(|x| (*x as f32).powi(2)).sum::<f32>() / s.len() as f32).sqrt();
            for x in got {
                hands.act(x, &set, &shared);
            }
            hands.follow(&set, &shared);
            let mut show = shared.show.lock().unwrap();
            // quiet room to loud speech, on a logarithmic scale
            show.level = ((loud.max(1.0).log10() - 1.5) / 2.5).clamp(0.0, 1.0);
            show.awake = e.brain.awake() || held;
            show.takes.extend(take);
            drop(show);
            ctx.request_repaint();
        }
        drop(sound);
        (mic.close)();
        for x in e.hold(false) {
            hands.act(x, &set, &shared);
        }
        if !(e.brain.asking() && training.is_none()) {
            e.clear(); // (a "confirm" may still come with the next press of Talk)
        }
        closed = Instant::now();
        let mut show = shared.show.lock().unwrap();
        (show.running, show.awake, show.level) = (false, false, 0.0);
        ctx.request_repaint();
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Right,
    Wrong,
}

struct Row {
    at: String,
    heard: String,
    result: String,
    col: Color32,
    /// what can be judged: a command, or a wake that came to nothing
    kind: &'static str,
    mark: Mark,
}

pub struct VoiceUi {
    pub open: bool,
    shared: Arc<Shared>,
    live: Arc<Mutex<crate::telemetry::Live>>,
    state: Arc<Mutex<String>>,
    /// its threads are running
    started_up: bool,
    /// the engine or the larger model on its way, and why that went wrong last time
    download: Option<voice_get::Download>,
    download_failed: Option<String>,
    installed: bool,
    /// as last drawn: the microphone's level, open?, listening for a command?, what's wrong
    now: (f32, bool, bool, Option<String>),
    bindings: Bindings,
    rows: VecDeque<Row>,
    /// right, wrong, woke by mistake, missed
    tally: [u32; 4],
    started: Option<Instant>,
    listened: Duration,
    tab: Tab,
    /// as you're editing them; saved and used as soon as nothing is wrong with them
    draft: Settings,
    changed: Option<Instant>,
    chosen: usize,
    /// open the chosen command's heading in the list
    reveal: bool,
    /// the phrases of the chosen command as typed, and the search in the list of game actions
    typed: (usize, String),
    search: String,
    sure_to: Option<Ask>,
    actions: Vec<(&'static str, String)>,
    models: Vec<String>,
    mics: Vec<(String, String)>,
    train: Training,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Trial,
    Commands,
    Training,
}

/// Asked for, and waiting for a second click.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Delete,
    Restore,
}

#[derive(Default)]
struct Training {
    target: Option<usize>,
    /// which of its phrases to say
    phrase: usize,
    takes: Vec<Take>,
    /// going through all of them
    all: bool,
    /// every take of this session, for how sure it must be
    session: Vec<Take>,
    done: String,
}

/// Say each phrase this many times.
const TAKES: usize = 3;

impl VoiceUi {
    fn log(&self, what: &str, row: &Row) {
        let wake = self.shared.want.lock().unwrap().set.settings.wake.clone();
        let model = if self.draft.model.contains("lgraph") { "large" } else { "small" };
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(voice::folder().join("trial.log")) {
            let _ = writeln!(f, "{}\t{model}\t{wake}\t{what}\t{}\t{}", row.at, row.heard, row.result);
        }
    }

    fn judged(&mut self, i: usize, mark: Mark) {
        let k = if mark == Mark::Right { 0 } else if self.rows[i].kind == "wake" { 2 } else { 1 };
        self.rows[i].mark = mark;
        self.tally[k] += 1;
        self.log(["right", "wrong", "woke by mistake"][k], &self.rows[i]);
    }

    /// Status, microphone and switches.
    fn controls(&mut self, ui: &mut Ui) {
        let (level, running, awake, _) = self.now.clone();
        let want = self.shared.want.lock().unwrap().clone();
        let (word, col) = if want.listen && !running { ("Starting…".into(), WARN) } else if !running { ("The microphone is off".to_string(), DIM) } else if awake { ("Listening for a command".into(), OK) } else if want.wake_on { (format!("Waiting for \"{}\"", want.set.settings.wake), BLUE) } else { ("Waiting for push-to-talk".into(), BLUE) };
        ui.label(RichText::new(word).size(16.0).color(col));
        ui.add(egui::ProgressBar::new(level).desired_height(8.0).fill(if awake { OK } else { BLUE }));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (text, col) = if want.listen { ("Stop listening", BAD) } else { ("Start listening", OK) };
            if ui.add_sized([140.0, 32.0], egui::Button::new(RichText::new(text).size(14.0).color(col))).clicked() {
                self.shared.want.lock().unwrap().listen = !want.listen;
            }
            let b = ui.add_sized([120.0, 32.0], egui::Button::new("Hold to talk").sense(egui::Sense::drag())).on_hover_text("Or hold Space on this page, or the deck's Talk key anywhere");
            let typing = ui.memory(|m| m.focused().is_some());
            let held = b.is_pointer_button_down_on() || !typing && ui.input(|i| i.key_down(egui::Key::Space));
            *self.shared.talk[0].lock().unwrap() = held.then(Instant::now);
        });
        ui.add_space(4.0);
        let mut wake = want.wake_on;
        if ui.checkbox(&mut wake, "Wake word").changed() {
            self.shared.want.lock().unwrap().wake_on = wake;
        }
        if ui.checkbox(&mut self.draft.noisy, "People talk around me").on_hover_text("Picks your command out when other voices run into it. In a quiet room leave it off: it also makes sentences that begin like a command count as one.").changed() {
            self.touched();
        }
        let on = self.draft.press;
        if ui.checkbox(&mut self.draft.press, RichText::new("Press my keys in the game").color(if on { OK } else { TEXT })).changed() {
            self.touched();
        }
        ui.add(Label::new(RichText::new(if on && cfg!(windows) { "Only while Star Citizen is the window in front." } else if on { "Not while this window, Discord or another X11 program is in front. Switch it off when you leave the game." } else { "Off: it only shows what it would press." }).size(11.5).color(DIM)).wrap());
        ui.add_space(4.0);
        self.microphones(ui);
        self.model(ui);
        ui.separator();
        let on = self.listened + self.started.map(|t| t.elapsed()).unwrap_or_default();
        let [right, wrong, false_wakes, missed] = self.tally;
        ui.label(RichText::new(format!("Right {right} · Wrong {wrong} · Missed {missed} · Woke by mistake {false_wakes}")).size(12.0).color(DIM));
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Listened {}", crate::session::dur(on.as_secs_f64()))).size(12.0).color(DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Missed me").on_hover_text("You said a command and nothing happened").clicked() {
                    self.tally[3] += 1;
                    self.log("missed", &Row { at: crate::session::clock(crate::now_secs()), heard: String::new(), result: String::new(), col: DIM, kind: "", mark: Mark::None });
                }
            });
        });
    }

    fn heard(&mut self, ui: &mut Ui) {
        let mut mark = None;
        {
            if self.rows.is_empty() {
                ui.label(RichText::new("Nothing yet. Try \"computer, lower landing gear\".").color(DIM));
            }
            for (i, r) in self.rows.iter().take(12).enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&r.at).monospace().size(12.0).color(DIM));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&r.heard).size(16.0).color(TEXT));
                        ui.label(RichText::new(&r.result).size(13.0).color(r.col));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match (r.mark, r.kind) {
                        (Mark::Right, _) => drop(ui.label(RichText::new("right").color(OK))),
                        (Mark::Wrong, "wake") => drop(ui.label(RichText::new("mistake").color(BAD))),
                        (Mark::Wrong, _) => drop(ui.label(RichText::new("wrong").color(BAD))),
                        (_, "command") => {
                            if ui.button("Wrong").clicked() {
                                mark = Some((i, Mark::Wrong));
                            }
                            if ui.button("Right").clicked() {
                                mark = Some((i, Mark::Right));
                            }
                        }
                        (_, "wake") => {
                            if ui.button("Woke by mistake").clicked() {
                                mark = Some((i, Mark::Wrong));
                            }
                        }
                        _ => {}
                    });
                });
                ui.separator();
            }
        }
        if let Some((i, m)) = mark {
            self.judged(i, m);
        }
    }

    /// Does the engine know this word? Yes, until it has answered.
    fn knows(&self, word: &str) -> bool {
        let mut show = self.shared.show.lock().unwrap();
        if !show.ready {
            return true;
        }
        show.words.entry(word.to_string()).or_insert(None).unwrap_or(true)
    }

    fn touched(&mut self) {
        self.changed = Some(Instant::now());
    }

    /// Save the edits and put them to use, once you've stopped typing and nothing is wrong.
    fn keep(&mut self) {
        if self.changed.is_none_or(|t| t.elapsed() < Duration::from_millis(600)) {
            return;
        }
        self.changed = None;
        // a half-made command is kept but not used (a phrase to be trained is only left out)
        let mut live = self.draft.clone();
        for (i, _, _) in self.draft.problems(|w| self.knows(w)).into_iter().filter(|p| p.2) {
            match i {
                Some(i) => live.commands[i].off = true,
                None => live.wake = self.shared.want.lock().unwrap().set.settings.wake.clone(),
            }
        }
        if let Err(e) = self.draft.save() {
            self.shared.show.lock().unwrap().error = Some(format!("couldn't save the commands: {e}"));
        }
        self.shared.want.lock().unwrap().set = Arc::new(Set::new(live));
    }

    fn microphones(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Microphone").color(DIM));
            let name = |id: &str| self.mics.iter().find(|(n, _)| n == id).map(|(_, d)| d.clone()).unwrap_or_else(|| if id.is_empty() { "The desktop's default" } else { "(not connected)" }.into());
            let mut mic = self.draft.mic.clone();
            let menu = egui::ComboBox::from_id_salt("mic").selected_text(name(&mic)).width(190.0).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut mic, String::new(), "The desktop's default");
                for (n, d) in &self.mics {
                    ui.selectable_value(&mut mic, n.clone(), d);
                }
            });
            if menu.response.clicked() {
                self.mics = mics(); // one may have been plugged in since
            }
            if mic != self.draft.mic {
                self.draft.mic = mic;
                self.touched();
            }
        });
    }

    /// The download going on, if there is one: progress, and a way to stop it.
    fn downloading(&mut self, ui: &mut Ui) -> bool {
        if let Some(e) = &self.download_failed {
            ui.add(Label::new(RichText::new(e).color(WARN)).wrap());
        }
        let Some(d) = &self.download else { return false };
        let (done, total) = (d.bytes(), d.total.max(1));
        let text = if done < total { format!("{} of {} MB", done / 1_000_000, total.div_ceil(1_000_000)) } else { "Checking and unpacking…".into() };
        ui.add(egui::ProgressBar::new(done as f32 / total as f32).text(text));
        if ui.button("Stop the download").clicked() {
            d.stop();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        true
    }

    /// Without the engine: what it is, and the button that gets it.
    fn offer(&mut self, ui: &mut Ui) {
        let say = |ui: &mut Ui, s: &str, col: Color32| ui.add(Label::new(RichText::new(s).size(13.0).color(col)).wrap());
        if !voice_get::available() {
            say(ui, "Voice control isn't available on this system yet.", WARN);
            return;
        }
        say(ui, "Say a command and Star-Panel presses your key for it: \"computer, lower landing gear\".", TEXT);
        say(ui, "It needs a speech engine, which isn't part of the Star-Panel download. It runs on this computer: no sound is saved or sent anywhere.", DIM);
        ui.add_space(6.0);
        if self.downloading(ui) {
            return;
        }
        let parts = voice_get::missing(false);
        if ui.add_sized([250.0, 34.0], egui::Button::new(RichText::new(format!("Download voice control ({} MB)", voice_get::megabytes(&parts))).size(14.0).color(OK))).clicked() {
            self.download_failed = None;
            self.download = Some(voice_get::Download::start(parts));
        }
        ui.add_space(4.0);
        say(ui, "Vosk by Alpha Cephei, free and open source (Apache 2.0), from github.com and alphacephei.com.", FAINT);
    }

    /// A download that has ended: use what it brought.
    fn downloaded(&mut self, ctx: &egui::Context) {
        let Some(end) = self.download.as_ref().and_then(|d| d.ended()) else { return };
        self.download = None;
        self.download_failed = end.err().flatten();
        self.models = voice::models();
        if !self.installed && voice::installed() {
            self.installed = true;
            self.draft.on = true;
            let _ = self.draft.save();
            self.start_up(ctx);
        }
    }

    /// Which speech model listens, where there's a choice.
    fn model(&mut self, ui: &mut Ui) {
        if self.models.len() < 2 {
            if !self.downloading(ui) {
                let parts = voice_get::missing(true);
                if ui.button(format!("Get the large speech model ({} MB)", voice_get::megabytes(&parts))).on_hover_text("Stricter with words that aren't commands, but slower and heavier (about 400 MB of memory). The small one is enough for most.").clicked() {
                    self.download = Some(voice_get::Download::start(parts));
                }
            }
            return;
        }
        let now = self.models.iter().find(|m| **m == self.draft.model).unwrap_or(&self.models[0]).clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Speech model").color(DIM));
            for m in self.models.clone() {
                let name = if m.contains("small") { "Small" } else if m.contains("lgraph") { "Large" } else { &m };
                if ui.selectable_label(m == now, name).on_hover_text(&m).clicked() && m != now {
                    self.draft.model = m.clone();
                    self.touched();
                }
            }
            if !self.shared.show.lock().unwrap().ready {
                ui.label(RichText::new("loading…").color(WARN));
            }
        });
    }

    fn key(&mut self, action: &str) -> Option<String> {
        if action == crate::read_link::ACTION {
            return Some("STAR-PANEL".into());
        }
        if crate::actions::shared().offers(action).is_some() {
            return Some("GAME ACTION".into());
        }
        self.bindings.combo(action).and_then(|_| self.bindings.keyboard(action)).map(|k| k.to_uppercase())
    }

    /// The commands and their keys; click one to choose it.
    fn list(&mut self, ui: &mut Ui) {
        let problems = self.draft.problems(|w| self.knows(w));
        // under their headings, in the order the headings first come
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, c) in self.draft.commands.iter().enumerate() {
            match groups.iter_mut().find(|(g, _)| *g == c.group) {
                Some((_, v)) => v.push(i),
                None => groups.push((c.group.clone(), vec![i])),
            }
        }
        for (group, members) in groups {
            let title = if group.is_empty() { "Your own" } else { &group };
            let bad = members.iter().any(|i| problems.iter().any(|(p, ..)| *p == Some(*i)));
            // chosen from elsewhere (training, a new command): its heading opens
            let reveal = (self.reveal && members.contains(&self.chosen)).then_some(true);
            let head = RichText::new(format!("{title}  ·  {}", members.len())).size(14.0).color(if bad { WARN } else { TEXT });
            egui::CollapsingHeader::new(head).id_salt(("voice-group", &group)).open(reveal).show(ui, |ui| {
            for i in members {
                let action = self.draft.commands[i].action.clone();
                let key = self.key(&action);
                let c = &self.draft.commands[i];
                let bad = problems.iter().any(|(p, ..)| *p == Some(i));
                let picked = self.tab != Tab::Trial && self.chosen == i;
                let col = if c.off { DIM } else if bad { WARN } else { TEXT };
                let first = c.say.first().map(|s| s.replace(['[', ']'], "")).unwrap_or_default();
                let text = if self.tab == Tab::Trial { first } else if c.name.is_empty() { "(no name)".into() } else { c.name.clone() };
                let tip = c.phrases().join("\n");
                let r = ui
                    .horizontal(|ui| {
                        let r = ui.selectable_label(picked, RichText::new(text).size(14.0).color(col));
                        if c.confirm {
                            ui.label(RichText::new("confirm").size(11.0).color(WARN));
                        }
                        if !c.heard.is_empty() {
                            ui.label(RichText::new("trained").size(11.0).color(OK));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            match key {
                            _ if c.off => ui.label(RichText::new("off").color(DIM)),
                            Some(k) => ui.label(RichText::new(k).monospace().color(BLUE)),
                            None => ui.label(RichText::new("no key").color(WARN)),
                        }});
                        r
                    })
                    .inner
                    .on_hover_text(tip);
                if r.clicked() {
                    self.chosen = i;
                    self.sure_to = None;
                    self.start_training(Some(i), false);
                }
            }
            });
        }
        self.reveal = false;
    }

    fn editor(&mut self, ui: &mut Ui) {
        let before = self.draft.clone();
        let i = self.chosen;
        if i >= self.draft.commands.len() {
            ui.label(RichText::new("Choose a command, or add one.").color(DIM));
            return;
        }
        if self.typed.0 != i {
            self.typed = (i, self.draft.commands[i].say.join("\n"));
        }
        let action = self.draft.commands[i].action.clone();
        let key = self.key(&action);
        let label = |ui: &mut Ui, s: &str| {
            ui.add_space(6.0);
            ui.label(RichText::new(s).size(12.0).color(DIM));
        };
        {
            let c = &mut self.draft.commands[i];
            label(ui, "Name");
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(f32::INFINITY));
            label(ui, "What you say, one way per line. A word in [brackets] may be left out.");
            if ui.add(egui::TextEdit::multiline(&mut self.typed.1).desired_rows(4).desired_width(f32::INFINITY)).changed() {
                c.say = self.typed.1.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
            }
            label(ui, "What it does in the game");
            ui.horizontal(|ui| {
                action_menu(ui, &self.actions, &mut c.action, &mut self.search);
                match &key {
                    Some(k) => ui.label(RichText::new(k).monospace().color(BLUE)),
                    None if c.action.is_empty() => ui.label(""),
                    None => ui.label(RichText::new("no key in the game: bind one there").color(WARN)),
                };
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut hold = c.hold > TAP;
                ui.selectable_value(&mut hold, false, "Tap");
                ui.selectable_value(&mut hold, true, "Hold");
                if !hold {
                    c.hold = TAP;
                } else {
                    let mut s = if c.hold <= TAP { 0.4 } else { c.hold as f32 / 1000.0 };
                    ui.add(egui::Slider::new(&mut s, 0.1..=3.0).step_by(0.1).suffix(" s"));
                    c.hold = (s * 1000.0).round() as u32;
                }
            });
            label(ui, "Press nothing when");
            let now = STATES.iter().find(|s| s.0 == c.unless).map(|s| s.1).unwrap_or("(always press)");
            egui::ComboBox::from_id_salt("unless").selected_text(now).width(250.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut c.unless, String::new(), "(always press)");
                for (id, text, ..) in STATES {
                    ui.selectable_value(&mut c.unless, id.to_string(), *text);
                }
            });
            label(ui, "Works");
            ui.horizontal(|ui| {
                for (id, text) in [("", "anywhere"), ("ship", "in a seat"), ("foot", "on foot")] {
                    ui.selectable_value(&mut c.place, id.to_string(), text);
                }
            });
            if cfg!(unix) && key.as_ref().is_some_and(|k| k.contains("RALT")) {
                ui.add(Label::new(RichText::new("Right Alt doesn't reach the game properly in Wine's Wayland version (it adds Right Control). If this does nothing, bind another key in the game.").size(11.5).color(WARN)).wrap());
            }
            ui.add_space(6.0);
            ui.checkbox(&mut c.confirm, "Ask me to say \"confirm\" first");
            let mut on = !c.off;
            ui.checkbox(&mut on, "In use");
            c.off = !on;
            if !c.heard.is_empty() {
                label(ui, "Learned from your voice: the engine also takes these for it");
                let mut gone = None;
                for (k, h) in c.heard.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("\"{h}\""));
                        if ui.small_button("Forget").clicked() {
                            gone = Some(k);
                        }
                    });
                }
                if let Some(k) = gone {
                    c.heard.remove(k);
                }
            }
            ui.add_space(8.0);
            for (_, p, _) in self.draft.problems(|w| self.knows(w)).into_iter().filter(|(p, ..)| *p == Some(i)) {
                ui.label(RichText::new(p).color(WARN));
            }
            ui.horizontal(|ui| {
                if ui.button("Train this command").clicked() {
                    self.tab = Tab::Training;
                    self.start_training(Some(i), false);
                }
                let sure = self.sure_to == Some(Ask::Delete);
                if ui.button(RichText::new(if sure { "Click again to delete" } else { "Delete" }).color(BAD)).clicked() {
                    if sure {
                        self.draft.commands.remove(i);
                        self.chosen = i.saturating_sub(1);
                        self.typed.0 = usize::MAX;
                        self.start_training(Some(self.chosen), false);
                    }
                    self.sure_to = (!sure).then_some(Ask::Delete);
                }
            });
        }
        if self.draft != before {
            self.touched();
        }
    }

    /// Adding commands, and back to the start.
    fn tools(&mut self, ui: &mut Ui) {
        if ui.button("Add a command").clicked() {
            self.draft.commands.push(Command { name: "New command".into(), hold: TAP, ..Default::default() });
            self.chosen = self.draft.commands.len() - 1;
            self.reveal = true;
            self.start_training(Some(self.chosen), false);
            self.touched();
        }
        let sure = self.sure_to == Some(Ask::Restore);
        if ui.button(if sure { "Click again: your changes and training go" } else { "Back to the built-in commands" }).clicked() {
            if sure {
                self.draft = Settings { on: true, model: self.draft.model.clone(), mic: self.draft.mic.clone(), ..Default::default() };
                self.chosen = 0;
                self.typed.0 = usize::MAX;
                self.start_training(Some(0), false);
                self.touched();
            }
            self.sure_to = (!sure).then_some(Ask::Restore);
        }
        ui.label(RichText::new(if self.changed.is_some() { "Saving…" } else { "Your changes are saved by themselves." }).size(11.5).color(DIM));
    }

    /// Worth training with the rest: in use, with words, and a key to press.
    fn trainable(&mut self, i: usize) -> bool {
        let c = &self.draft.commands[i];
        !c.off && !c.say.is_empty() && (c.action == crate::read_link::ACTION || self.bindings.combo(&c.action).is_some() || crate::actions::shared().offers(&c.action).is_some())
    }

    fn start_training(&mut self, target: Option<usize>, all: bool) {
        self.train = Training { target, all, session: std::mem::take(&mut self.train.session), ..Default::default() };
        self.shared.show.lock().unwrap().takes.clear();
    }

    /// Keep what these takes taught, then go on to the next phrase or command.
    fn learned(&mut self) {
        let t = self.train.target;
        let (new, not) = voice::learn(&self.draft, t, &self.train.takes);
        let mut said = if new.is_empty() { "It understands you already.".to_string() } else { format!("Learned: {}.", new.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ")) };
        if !not.is_empty() {
            said = format!("{said} Not used: {}.", not.join("; "));
        }
        if !new.is_empty() {
            match t {
                Some(i) => self.draft.commands[i].heard.extend(new),
                None => self.draft.wake_heard.extend(new),
            }
        }
        self.train.session.append(&mut self.train.takes);
        if let Some(c) = voice::cut_off(&self.train.session) {
            self.draft.sure = c;
        }
        self.touched();
        let phrases = t.map(|i| self.draft.commands[i].say.len()).unwrap_or(1);
        let all = self.train.all;
        if self.train.phrase + 1 < phrases && !all {
            self.train.phrase += 1;
        } else if all {
            // the next one in use that has a key, its first phrase
            let from = t.map(|i| i + 1).unwrap_or(0);
            let next = (from..self.draft.commands.len()).find(|i| self.trainable(*i));
            match next {
                Some(i) => {
                    self.chosen = i;
                    self.reveal = true;
                    self.start_training(Some(i), true);
                }
                None => {
                    self.start_training(None, false);
                    self.shared.want.lock().unwrap().listen = false;
                    said = format!("{said} That was the last one: training is done.");
                }
            }
        } else {
            self.train.phrase = 0;
            self.shared.want.lock().unwrap().listen = false;
            said = format!("{said} Done with this one.");
        }
        self.train.done = said;
    }

    /// The wake word, how sure it must be, and training all of it.
    fn training_setup(&mut self, ui: &mut Ui) {
        ui.add(egui::ProgressBar::new(self.now.0).desired_height(8.0).fill(if self.now.1 { OK } else { BLUE }));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let n = (0..self.draft.commands.len()).filter(|i| self.trainable(*i)).count() + 1;
            let tip = format!("The wake word, then the first phrase of every command that has a key, {TAKES} times each: about {} minutes. Stop whenever you like. Only needed if it misunderstands you.", (n * TAKES * 4).div_ceil(60));
            if ui.button("Train everything").on_hover_text(tip).clicked() {
                self.start_training(None, true);
                self.shared.want.lock().unwrap().listen = true;
            }
            if ui.selectable_label(self.train.target.is_none(), "The wake word").clicked() {
                self.start_training(None, false);
            }
        });
        ui.add_space(4.0);
        self.microphones(ui);
        self.model(ui);
        ui.separator();
        ui.label(RichText::new("Wake word").size(12.0).color(DIM));
        ui.horizontal_wrapped(|ui| {
            let mut changed = ui.add(egui::TextEdit::singleline(&mut self.draft.wake).desired_width(130.0)).changed();
            for w in WAKES {
                if ui.selectable_label(self.draft.wake == *w, *w).clicked() && self.draft.wake != *w {
                    self.draft.wake = w.to_string();
                    changed = true;
                }
            }
            if changed {
                self.draft.wake_heard.clear(); // what was learned was for the old one
                self.touched();
            }
        });
        for (_, p, _) in self.draft.problems(|w| self.knows(w)).into_iter().filter(|(p, ..)| p.is_none()) {
            ui.label(RichText::new(p).color(WARN));
        }
        if !self.draft.wake_heard.is_empty() {
            ui.horizontal(|ui| {
                ui.label(format!("also woken by: {}", self.draft.wake_heard.join(", ")));
                if ui.small_button("Forget").clicked() {
                    self.draft.wake_heard.clear();
                    self.touched();
                }
            });
        }
        ui.add_space(6.0);
        ui.label(RichText::new("How sure it must be of a command (set by training)").size(12.0).color(DIM));
        if ui.add(egui::Slider::new(&mut self.draft.sure, 0.5..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0))).changed() {
            self.touched();
        }
    }

    /// What to say, and what it made of it.
    fn training(&mut self, ui: &mut Ui) {
        let running = self.now.1;
        let takes = std::mem::take(&mut self.shared.show.lock().unwrap().takes);
        self.train.takes.extend(takes);
        let text = match self.train.target {
            Some(i) => self.draft.commands.get(i).and_then(|c| c.say.get(self.train.phrase)).map(|s| s.replace(['[', ']'], "")),
            None => Some(self.draft.wake.clone()),
        };
        let Some(text) = text else {
            ui.label(RichText::new("This command has nothing to say yet: add it under Commands.").color(WARN));
            return;
        };
        ui.label(RichText::new("Say").color(DIM));
        ui.label(RichText::new(format!("\"{text}\"")).size(26.0).color(TEXT));
        let n = self.train.takes.len();
        ui.label(RichText::new(if !running { if self.train.target.is_some() { "Press Start, then say it in your normal voice, without the wake word.".into() } else { "Press Start, then say it in your normal voice.".into() } } else if n < TAKES { format!("Time {} of {TAKES}: say it, then pause", n + 1) } else { "Look at what it heard, then keep it or try again.".into() }).size(15.0).color(if running { OK } else { DIM }));
        ui.add_space(8.0);
        let mut drop = None;
        for (k, t) in self.train.takes.iter().enumerate() {
            ui.horizontal(|ui| {
                let good = t.right && t.sure >= self.draft.sure;
                ui.label(RichText::new(if good { format!("understood, {:.0}% sure", t.sure * 100.0) } else { format!("heard \"{}\"", t.heard) }).size(15.0).color(if good { OK } else { WARN }));
                if ui.small_button("Not me").on_hover_text("Noise, or you said something else: drop this one").clicked() {
                    drop = Some(k);
                }
            });
        }
        if let Some(k) = drop {
            self.train.takes.remove(k);
        }
        ui.add_space(8.0);
        let mut keep = false;
        ui.horizontal(|ui| {
            let listening = self.shared.want.lock().unwrap().listen;
            if ui.button(if listening { "Stop" } else { "Start" }).clicked() {
                self.shared.want.lock().unwrap().listen = !listening;
            }
            keep = ui.add_enabled(n > 0, egui::Button::new("Keep what it learned")).clicked();
            if ui.add_enabled(n > 0, egui::Button::new("Again")).clicked() {
                self.train.takes.clear();
            }
        });
        // all understood: nothing to decide, so on it goes
        let fine = n >= TAKES && self.train.takes.iter().all(|t| t.right && t.sure >= self.draft.sure);
        if keep || fine {
            self.learned();
        }
        if !self.train.done.is_empty() {
            ui.label(RichText::new(&self.train.done).color(BLUE));
        }
    }
}

fn bindings() -> Bindings {
    Bindings::new(crate::keys::actionmaps_near(&crate::default_log(crate::find_game().as_ref())))
}

/// The list of game actions, with a search; a pick closes it.
fn action_menu(ui: &mut Ui, actions: &[(&'static str, String)], action: &mut String, search: &mut String) {
    let title = actions.iter().find(|(a, _)| *a == action.as_str()).map(|(_, t)| t.clone()).unwrap_or_else(|| "Choose…".into());
    egui::ComboBox::from_id_salt("action").selected_text(title).width(250.0).height(320.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        ui.add(egui::TextEdit::singleline(search).hint_text("Search").desired_width(230.0)).request_focus();
        let find = search.to_lowercase();
        for (a, t) in actions.iter().filter(|(a, t)| t.to_lowercase().contains(&find) || a.contains(&find)) {
            if ui.selectable_label(*a == action.as_str(), t).on_hover_text(*a).clicked() {
                *action = a.to_string();
                search.clear();
                ui.memory_mut(|m| m.close_popup()); // (close_menu does nothing in a combo box)
            }
        }
    });
}

impl VoiceUi {
    pub fn new(ctx: &egui::Context, live: Arc<Mutex<crate::telemetry::Live>>, state: Arc<Mutex<String>>) -> Self {
        let draft = Settings::load();
        // SC_VOICE_TAB=commands / training: open there (for pictures of the window)
        let tab = match std::env::var("SC_VOICE_TAB").as_deref() {
            Ok("commands") => Tab::Commands,
            Ok("training") => Tab::Training,
            _ => Tab::Trial,
        };
        let mut v = VoiceUi {
            open: std::env::args().any(|a| a == "--voice"),
            shared: Self::share(&draft),
            live,
            state,
            started_up: false,
            // SC_VOICE_GET: as if the button had been pressed, for testing
            download: std::env::var_os("SC_VOICE_GET").map(|_| voice_get::Download::start(voice_get::missing(false))),
            installed: voice::installed(),
            download_failed: None,
            now: Default::default(),
            bindings: bindings(),
            rows: VecDeque::new(),
            tally: [0; 4],
            started: None,
            listened: Duration::ZERO,
            tab,
            changed: None,
            chosen: 0,
            reveal: true,
            typed: (usize::MAX, String::new()),
            search: String::new(),
            sure_to: None,
            actions: std::iter::once((crate::read_link::ACTION, "Star-Panel: read the refinery terminal".to_string())).chain(crate::opendeck::actions()).collect(),
            models: voice::models(),
            mics: Vec::new(),
            train: Training { target: Some(0), ..Default::default() },
            draft,
        };
        if v.draft.on {
            v.start_up(ctx);
        }
        v
    }

    fn share(draft: &Settings) -> Arc<Shared> {
        // the microphone stays off until you press Start (or hold Talk)
        let testing = std::env::var_os("SC_VOICE_FILE").is_some();
        let want = Want { listen: testing, wake_on: true, set: Arc::new(Set::new(draft.clone())), train: None };
        Arc::new(Shared { want: Mutex::new(want), show: Default::default(), talk: Default::default(), front: Default::default(), stop: AtomicBool::new(false) })
    }

    fn start_up(&mut self, ctx: &egui::Context) {
        if self.started_up || !voice::installed() {
            return;
        }
        self.started_up = true;
        self.shared = Self::share(&self.draft);
        self.touched(); // half-made commands are sorted out once the engine says which words it knows
        let shared = Arc::clone(&self.shared);
        let keys = presser(
            {
                let shared = Arc::clone(&shared);
                move || shared.want.lock().unwrap().set.settings.press
            },
            Arc::clone(&shared),
        );
        let hands = Hands { live: Arc::clone(&self.live), state: Arc::clone(&self.state), bindings: bindings(), deaf: None, keys, ready: Default::default() };
        match voice::link_open() {
            Ok(sock) => {
                let (shared, ctx) = (Arc::clone(&shared), ctx.clone());
                std::thread::spawn(move || deck(sock, shared, ctx));
            }
            Err(_) => shared.show.lock().unwrap().error = Some("The deck's voice keys can't reach this window: is Star-Panel open twice?".into()),
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || listen(shared, hands, ctx));
    }

    /// Stop listening and unload the engine.
    pub fn shut_down(&mut self) {
        self.shared.stop.store(true, Relaxed);
        if std::mem::take(&mut self.started_up) && self.now.1 {
            std::thread::sleep(Duration::from_millis(250)); // let the microphone close
        }
        self.now = Default::default();
    }

    /// Every frame, whichever page is showing.
    pub fn tick(&mut self, ctx: &egui::Context, snap: &Value) {
        *self.shared.front.lock().unwrap() = ctx.input(|i| i.focused).then(Instant::now);
        if let Some(log) = snap["log"].as_str() {
            self.bindings.follow(std::path::Path::new(log));
        }
        let training = self.open && self.tab == Tab::Training;
        {
            let mut want = self.shared.want.lock().unwrap();
            if want.train.is_some() && !training {
                want.listen = false; // that was for training
            }
            want.train = training.then_some(self.train.target);
        }
        if !(self.open && self.tab == Tab::Trial) {
            *self.shared.talk[0].lock().unwrap() = None;
        } else if self.shared.talk[0].lock().unwrap().is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let rows = {
            let mut s = self.shared.show.lock().unwrap();
            let awake = s.awake || s.woke_at.is_some_and(|t| t.elapsed() < Duration::from_millis(600));
            self.now = (s.level, s.running, awake, s.error.clone());
            std::mem::take(&mut s.rows)
        };
        for r in rows {
            self.rows.push_front(r);
            self.rows.truncate(60);
        }
        match (self.now.1, self.started) {
            (true, None) => {
                self.started = Some(Instant::now());
                self.shared.show.lock().unwrap().error = None;
            }
            (false, Some(t)) => {
                self.listened += t.elapsed();
                self.started = None;
            }
            _ => {}
        }
        self.keep();
        self.downloaded(ctx);
    }

    /// What the top bar should say about it, if anything, and whether that's good.
    pub fn status(&self) -> Option<(&'static str, bool)> {
        match &self.now {
            (_, _, true, _) => Some(("speak", true)),
            (_, true, ..) => Some(("listening", true)),
            (_, _, _, Some(_)) => Some(("voice problem", false)),
            _ => None,
        }
    }

    pub fn is_on(&self) -> bool {
        self.started_up
    }

    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.sure_to = None;
        self.shared.want.lock().unwrap().listen = false; // each starts its own
        self.start_training(Some(self.chosen), false);
    }

    pub fn view(&mut self, ui: &mut Ui, full: Vec2, gap: f32) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && ui.memory(|m| m.focused().is_none()) {
            self.open = false;
        }
        if self.mics.is_empty() {
            self.mics = mics();
        }
        let side = 330.0;
        let mid = (full.x - 2.0 * side - 2.0 * gap).max(360.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            column(ui, "voice-left", side, full.y, |ui| {
                card(ui, |ui| {
                    header(ui, "Voice control", |_| {});
                    if !self.installed {
                        return self.offer(ui);
                    }
                    let mut on = self.draft.on;
                    if ui.checkbox(&mut on, "Voice control on").on_hover_text("Loads the speech engine with Star-Panel, so the deck's Talk key works on any page").changed() {
                        self.draft.on = on;
                        if on {
                            self.start_up(ui.ctx());
                        } else {
                            self.shut_down();
                        }
                        if let Err(e) = self.draft.save() {
                            self.now.3 = Some(format!("couldn't save: {e}"));
                        }
                    }
                    if let Some(e) = &self.now.3 {
                        ui.add(Label::new(RichText::new(e).color(BAD)).wrap());
                    }
                    if !self.started_up {
                        return;
                    }
                    ui.horizontal(|ui| {
                        for (t, name) in [(Tab::Trial, "Listen"), (Tab::Commands, "Commands"), (Tab::Training, "Training")] {
                            if ui.selectable_label(self.tab == t, RichText::new(name).size(15.0)).clicked() && self.tab != t {
                                self.show(t);
                            }
                        }
                    });
                    ui.separator();
                    match self.tab {
                        Tab::Trial => self.controls(ui),
                        Tab::Commands => self.tools(ui),
                        Tab::Training => self.training_setup(ui),
                    }
                });
            });
            if !self.started_up {
                return;
            }
            column(ui, "voice-mid", mid, full.y, |ui| {
                card(ui, |ui| match self.tab {
                    Tab::Trial => {
                        header(ui, "What it heard", |_| {});
                        self.heard(ui);
                    }
                    Tab::Commands => {
                        header(ui, "Command", |_| {});
                        self.editor(ui);
                    }
                    Tab::Training => {
                        header(ui, "Say this", |_| {});
                        self.training(ui);
                    }
                });
            });
            column(ui, "voice-right", side, full.y, |ui| {
                card(ui, |ui| {
                    header(ui, if self.tab == Tab::Trial { "What you can say" } else { "Commands" }, |_| {});
                    self.list(ui);
                });
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder(Vec<(bool, Vec<u16>, Option<Instant>)>);
    impl KeySink for Recorder {
        fn press(&mut self, c: &[u16]) {
            self.0.push((true, c.to_vec(), Some(Instant::now())));
        }
        fn release(&mut self, c: &[u16]) {
            self.0.push((false, c.to_vec(), Some(Instant::now())));
        }
    }

    #[test]
    fn microphones_are_the_sources() {
        let all = serde_json::json!([
            { "info": { "props": { "media.class": "Audio/Source", "node.name": "alsa_input.headset", "node.description": "Headset" } } },
            { "info": { "props": { "media.class": "Audio/Sink", "node.name": "alsa_output.headset", "node.description": "Headset" } } },
            { "info": null }, { "type": "link" }
        ]);
        assert_eq!(mics_in(&all), [("alsa_input.headset".to_string(), "Headset".to_string())]);
        assert!(mics_in(&Value::Null).is_empty());
    }

    #[test]
    fn picking_an_action_closes_its_list() {
        let screen = super::super::clicks::Screen::new();
        let actions = [("v_gear", "Landing gear".to_string()), ("v_lights", "Headlights".to_string())];
        let (mut action, mut search) = (String::new(), String::new());
        screen.click("Choose…", &mut |u| action_menu(u, &actions, &mut action, &mut search));
        assert!(screen.read(&mut |u| action_menu(u, &actions, &mut action, &mut search)).iter().any(|t| t == "Landing gear"), "open");
        search = "head".into();
        screen.click("Headlights", &mut |u| action_menu(u, &actions, &mut action, &mut search));
        assert_eq!((action.as_str(), search.as_str()), ("v_lights", ""));
        let seen = screen.read(&mut |u| action_menu(u, &actions, &mut action, &mut search));
        assert!(seen.iter().any(|t| t == "Headlights") && !seen.iter().any(|t| t == "Landing gear"), "closed: {seen:?}");
    }

    #[test]
    fn one_press_held_as_long_as_asked() {
        for (ms, at_least, at_most) in [(TAP, 100, 220), (400, 400, 600)] {
            let mut r = Recorder::default();
            press(&mut r, &[65], ms);
            assert_eq!(r.0.iter().map(|e| e.0).collect::<Vec<_>>(), [true, false]);
            let held = r.0[1].2.unwrap().duration_since(r.0[0].2.unwrap()).as_millis();
            assert!((at_least..at_most).contains(&held), "{held}");
        }
    }

    /// The deck's keys and the window, over the real link.
    #[test]
    fn the_deck_talks_to_the_window() {
        let sock = voice::link_open().expect("the link (is a voice window open?)");
        let set = Arc::new(Set::new(Settings::default()));
        let shared = Arc::new(Shared { want: Mutex::new(Want { listen: false, wake_on: true, set, train: None }), show: Default::default(), talk: Default::default(), front: Default::default(), stop: AtomicBool::new(false) });
        {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || deck(sock, shared, egui::Context::default()));
        }
        let wait = || std::thread::sleep(Duration::from_millis(60));
        let mut link = voice::Link::default();
        assert!(link.poll().is_null(), "no answer yet");
        wait();
        assert_eq!(link.poll()["listen"], false);
        link.listen();
        link.talk("a", true);
        wait();
        assert!(shared.talking());
        assert_eq!(link.poll()["listen"], true);
        link.talk("a", false);
        wait();
        assert!(!shared.talking());
        // a plugin that dies with the key down doesn't keep the microphone open
        link.talk("a", true);
        wait();
        assert!(shared.talking());
        std::thread::sleep(voice::TALK_LOST);
        assert!(!shared.talking());
    }
}
