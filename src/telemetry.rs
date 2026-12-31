//! Live reader for the game's local Game Telemetry service
//! (`sc.game.telemetry.v1.GameTelemetryService` on 127.0.0.1:2942).
//!
//! Read-only: it only calls `TelemetryStream`. On this PC it connects only while the monitor sees
//! the game listening on the port. It can also read the game on another PC of the network (5.0:
//! Options > FOIP > Local Services Access: External there), then it simply keeps trying.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

pub mod pb {
    tonic::include_proto!("sc.game.telemetry.v1");
}
use pb::game_event::GameEventType;
use pb::game_telemetry_service_client::GameTelemetryServiceClient;
use pb::{TelemetryStreamRequest, TelemetryStreamResponse};

const LOCAL: &str = "127.0.0.1:2942";

/// The game PC's address as set in the Telemetry check, or None for this PC.
pub fn game_pc() -> Option<String> {
    std::fs::read_to_string(game_pc_file()).ok().and_then(|s| address(&s))
}

fn game_pc_file() -> std::path::PathBuf {
    crate::dirs::config().join("telemetry-address")
}

/// "192.168.1.20", "gamepc.local:2943", "[fe80::1]" -> host:port; None for this PC or nonsense.
pub fn address(typed: &str) -> Option<String> {
    let t = typed.trim();
    if t.is_empty() || t.len() > 100 || !t.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c)) {
        return None;
    }
    let (host, port) = match t.rsplit_once(':') {
        // a port after a name or IPv4, or after ]
        // the game accepts ports from 1024 (grpc.client.server.port)
        Some((h, p)) if !h.is_empty() && (!h.contains(':') || h.ends_with(']')) => (h, p.parse::<u16>().ok().filter(|p| *p >= 1024)?),
        _ => (t, 2942),
    };
    if matches!(host, "localhost" | "127.0.0.1" | "[::1]") && port == 2942 {
        return None;
    }
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() };
    Some(format!("{host}:{port}"))
}

/// Set (or with an empty text, clear) the game PC. False if it isn't an address.
pub fn set_game_pc(s: &str) -> bool {
    if s.trim().is_empty() {
        let _ = std::fs::remove_file(game_pc_file());
        return true;
    }
    match address(s) {
        Some(a) => crate::dirs::save(&game_pc_file(), a).is_ok(),
        None => false,
    }
}
/// A section not refreshed for this long is treated as gone (e.g. you left the seat).
const STALE: Duration = Duration::from_secs(3);
/// No frame for this long means the stream has stalled; reconnect.
const SILENT: Duration = Duration::from_secs(10);
const MAX_EVENTS: usize = 100;

#[derive(Default)]
pub struct Live {
    connected: bool,
    /// the game still has its telemetry port open (false = it was closed, or left the verse)
    port_up: bool,
    /// reading the game on another PC: its address
    remote: Option<String>,
    status: String,
    frames: u64,
    rate: f32,
    window: Option<(Instant, u32)>,
    connected_at: Option<u64>,
    /// section name -> (latest data, when it was last received)
    sections: BTreeMap<&'static str, (Value, Instant)>,
    events: VecDeque<(u64, String)>,
    /// every event ever received, so readers can tell which ones are new
    events_total: u64,
    /// the tracked contract's details: the game sends them once per revision ("keep the last
    /// details received", CIG's SDK), and frames after that carry only the revision
    contract: Option<Value>,
}

impl Live {
    fn event(&mut self, text: String) {
        self.events.push_back((crate::now_secs(), text));
        self.events_total += 1;
        while self.events.len() > MAX_EVENTS {
            self.events.pop_front();
        }
    }

    fn frame(&mut self, f: TelemetryStreamResponse) {
        let now = Instant::now();
        self.frames += 1;
        match &mut self.window {
            Some((start, n)) => {
                *n += 1;
                let dt = now.duration_since(*start).as_secs_f32();
                if dt >= 1.0 {
                    self.rate = *n as f32 / dt;
                    self.window = Some((now, 0));
                }
            }
            None => self.window = Some((now, 0)),
        }
        // proto3: a section present in a frame is complete; absent fields are zero/false.
        let mut put = |name: &'static str, v: Value| {
            self.sections.insert(name, (v, now));
        };
        if let Some(a) = &f.actor {
            let mut j = json!(a);
            name_seat(&mut j);
            keep_contract(&mut j, &mut self.contract);
            put("actor", j);
        }
        if let Some(v) = &f.vehicle {
            let mut j = json!(v);
            name_vehicle(&mut j);
            put("vehicle", j);
        }
        if let Some(w) = &f.weapons {
            let mut j = json!(w);
            name_weapons(&mut j);
            put("weapons", j);
        }
        if let Some(ff) = &f.force_feedback {
            put("force_feedback", json!(ff));
        }
        if let Some(t) = &f.turret {
            put("turret", json!(t));
        }
        // game state, menu, client/server performance, network (5.0 schema; LIVE may send part)
        if let Some(g) = &f.game {
            put("game", json!(g));
        }
        if let Some(ev) = f.events {
            for e in ev.events {
                let name = GameEventType::try_from(e.r#type)
                    .map(|t| t.as_str_name().trim_start_matches("GAME_EVENT_TYPE_").replace('_', " ").to_lowercase())
                    .unwrap_or_else(|_| format!("event {}", e.r#type));
                self.event(name);
            }
        }
    }

    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    pub fn to_value(&self) -> Value {
        let now = Instant::now();
        let sections: serde_json::Map<String, Value> = self
            .sections
            .iter()
            .map(|(k, (v, at))| {
                let age = now.duration_since(*at);
                (k.to_string(), json!({ "age_ms": age.as_millis() as u64, "stale": age > STALE, "data": v }))
            })
            .collect();
        let events: Vec<Value> = self
            .events
            .iter()
            .map(|(t, text)| json!({ "time": crate::hms(*t), "text": text }))
            .collect();
        json!({
            "connected": self.connected,
            "port_up": self.port_up,
            "remote": self.remote,
            "status": self.status,
            "frames": self.frames,
            "rate": (self.rate * 10.0).round() / 10.0,
            "connected_at": self.connected_at.map(crate::hms),
            "sections": sections,
            "events": events,
            "events_total": self.events_total,
        })
    }
}

// The game sends instance names such as "ANVL_Arrow_970500544709". Swap in the names
// from the game files and keep the original as `name_raw`.

/// Ships and vehicles with no VTOL (data/vtol.tsv, from the game files).
fn no_vtol(class: &str) -> bool {
    use std::collections::HashSet;
    use std::sync::OnceLock;
    static NONE: OnceLock<HashSet<&'static str>> = OnceLock::new();
    NONE.get_or_init(|| crate::datapack::text("vtol.tsv", crate::built_in!("vtol.tsv")).lines().filter_map(|l| l.strip_suffix("\tno")).collect())
        .contains(class.trim().to_lowercase().as_str())
}

/// VTOL is Off on a ship that has none: the game sends "deployed" for some of them (the Hurricane)
/// and nothing for others. If it ever reports VTOL moving on such a ship, the list is wrong, so the
/// game is believed for that ship from then on.
fn settle_vtol(class: &str, ship: &str, st: &mut serde_json::Map<String, Value>) {
    static MOVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if !no_vtol(class) {
        return;
    }
    let Some(flight) = st.get_mut("flight").and_then(|f| f.get_mut("state")).and_then(Value::as_object_mut) else { return };
    let Ok(mut moved) = MOVED.lock() else { return };
    if matches!(flight.get("vtol").and_then(Value::as_i64), Some(2 | 4)) && !moved.iter().any(|s| s == ship) {
        moved.push(ship.to_string());
    }
    if !moved.iter().any(|s| s == ship) {
        flight.insert("vtol".into(), json!(1)); // retracted = Off
    }
}

/// A ship called to a pad stands there switched off, but the game says its power plant is on, with the
/// coolers and life support (Nomad, 2026-12-29); switched off from the seat, everything is off. With
/// nothing else running the plant is given as off, and "standby" says why. One press of ship power
/// starts it. Only ships (type 1): what a ground vehicle sends there isn't known.
pub(crate) fn settle_power(st: &mut serde_json::Map<String, Value>) {
    if st.get("type").and_then(Value::as_i64) != Some(1) {
        return;
    }
    let Some(p) = st.get_mut("power").and_then(Value::as_object_mut) else { return };
    let is = |k: &str, on: bool| p.get(k).and_then(Value::as_bool) == Some(on);
    if is("powerplants", true) && ["sensors", "weapons", "shield_generators", "shield_emitters", "engines"].iter().all(|k| is(k, false)) {
        p.insert("powerplants".into(), json!(false));
        p.insert("standby".into(), json!(true));
    }
}

/// With its engines off the game sends no quantum fuel and 0 hydrogen, whatever is in the tanks: keep
/// what this ship last had ("fuel_held"), or say nothing if that isn't known.
fn settle_fuel(ship: &str, st: &mut serde_json::Map<String, Value>) {
    static LAST: Mutex<Option<(String, Value, Value)>> = Mutex::new(None);
    let engines = st.get("power").and_then(|p| p.get("engines")).and_then(Value::as_bool);
    let Some(f) = st.get_mut("flight").and_then(|f| f.get_mut("instruments")).and_then(Value::as_object_mut) else { return };
    let Ok(mut last) = LAST.lock() else { return };
    let (h2, qt) = (f.get("hydrogen_fuel").cloned().unwrap_or(Value::Null), f.get("quantum_fuel").cloned().unwrap_or(Value::Null));
    if engines != Some(false) || !qt.is_null() || h2.as_f64().is_some_and(|x| x > 0.0) {
        if !qt.is_null() || h2.as_f64().is_some_and(|x| x > 0.0) {
            *last = Some((ship.to_string(), h2, qt));
        }
        return;
    }
    let (h2, qt) = last.as_ref().filter(|l| l.0 == ship).map_or((Value::Null, Value::Null), |l| (l.1.clone(), l.2.clone()));
    f.insert("fuel_held".into(), json!(!h2.is_null()));
    f.insert("hydrogen_fuel".into(), h2);
    f.insert("quantum_fuel".into(), qt);
}

fn name_vehicle(v: &mut Value) {
    let Some(st) = v.get_mut("state").and_then(Value::as_object_mut) else { return };
    let raw = st.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let class = st.get("class_name").and_then(Value::as_str).unwrap_or("").to_string();
    let names = crate::names::get();
    let hit = names.lookup(&raw).or_else(|| names.lookup(&class));
    let display = hit.map(|h| h.0.to_string()).unwrap_or_else(|| crate::names::tidy(if class.is_empty() { &raw } else { &class }));
    let mfr_raw = st.get("manufacturer").and_then(Value::as_str).unwrap_or("").to_string();
    let mfr = if mfr_raw.is_empty() { hit.map(|h| h.1.to_string()).unwrap_or_default() } else { names.manufacturer(&mfr_raw).to_string() };
    settle_vtol(&class, &raw, st);
    settle_fuel(&raw, st);
    settle_power(st);
    st.insert("name_raw".into(), Value::String(raw));
    st.insert("name".into(), Value::String(display));
    st.insert("manufacturer".into(), Value::String(mfr));
}

fn name_weapons(w: &mut Value) {
    let names = crate::names::get();
    if let Some(list) = w.get_mut("weapons").and_then(Value::as_array_mut) {
        for x in list.iter_mut().filter_map(Value::as_object_mut) {
            let raw = x.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let display = names.lookup(&raw).map(|h| h.0.to_string()).unwrap_or_else(|| crate::names::tidy(&raw));
            x.insert("name_raw".into(), Value::String(raw));
            x.insert("name".into(), Value::String(display));
        }
    }
}

fn name_seat(a: &mut Value) {
    let Some(st) = a.get_mut("state").and_then(Value::as_object_mut) else { return };
    let raw = st.get("seat_name").and_then(Value::as_str).unwrap_or("").to_string();
    if !raw.is_empty() {
        st.insert("seat_name".into(), Value::String(crate::names::seat(&raw)));
        st.insert("seat_name_raw".into(), Value::String(raw));
    }
}

/// The passphrase pasted in the Telemetry check (5.0: Options > FOIP, at the bottom: Game Telemetry
/// Passphrase). It only goes to the game: this PC's, or the game PC set there.
pub fn typed_passphrase() -> Option<String> {
    std::fs::read_to_string(passphrase_file()).ok().and_then(|s| clean(&s))
}

/// The passphrase to send: the one pasted in the Telemetry check, else the one the game saved in
/// its player profile on this PC (not for a game on another PC: this PC's profile isn't its).
pub fn passphrase() -> Option<String> {
    typed_passphrase().or_else(|| if game_pc().is_none() { crate::game_install::saved_passphrase() } else { None })
}

fn passphrase_file() -> std::path::PathBuf {
    crate::dirs::config().join("telemetry-passphrase")
}

/// Keep it (empty: forget it). True if it can be one.
pub fn set_passphrase(s: &str) -> bool {
    if s.trim().is_empty() {
        let _ = std::fs::remove_file(passphrase_file());
        return true;
    }
    let Some(p) = clean(s) else { return false };
    let file = passphrase_file();
    if crate::dirs::save(&file, p).is_err() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    true
}

/// Up to 128 printable characters, as the game takes them.
fn clean(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.len() <= 128 && s.bytes().all(|b| (0x21..=0x7e).contains(&b))).then(|| s.to_string())
}

fn request(passphrase: Option<&str>) -> tonic::Request<TelemetryStreamRequest> {
    let mut r = tonic::Request::new(TelemetryStreamRequest {});
    if let Some(v) = passphrase.and_then(|p| format!("Bearer {p}").parse().ok()) {
        r.metadata_mut().insert("authorization", v);
    }
    r
}

/// The tracked contract's details stay between the frames that carry only its revision; no
/// tracked contract (the field gone) forgets them.
fn keep_contract(actor: &mut Value, kept: &mut Option<Value>) {
    let Some(tc) = actor.pointer_mut("/state/tracked_contract") else { return };
    if tc.is_null() {
        *kept = None;
        return;
    }
    match tc.get("details").filter(|d| !d.is_null()) {
        Some(d) => *kept = Some(d.clone()),
        None => {
            if let Some(d) = kept {
                tc["details"] = d.clone();
            }
        }
    }
}

/// What `status` starts with when the game wants a passphrase, or another one.
pub const LOCKED: &str = "the game wants its telemetry passphrase";

/// Run the reader on its own thread. `port_up` is set by the monitor when the game listens on 2942.
pub fn spawn(live: Arc<Mutex<Live>>, port_up: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(run(live, port_up));
    });
}

fn set(live: &Arc<Mutex<Live>>, f: impl FnOnce(&mut Live)) {
    if let Ok(mut l) = live.lock() {
        f(&mut l);
    }
}

async fn run(live: Arc<Mutex<Live>>, port_up: Arc<AtomicBool>) {
    loop {
        let remote = game_pc();
        set(&live, |l| l.remote = remote.clone());
        if remote.is_none() && !port_up.load(Ordering::Relaxed) {
            set(&live, |l| {
                l.connected = false;
                l.port_up = false;
                l.status = "waiting for the game to open 127.0.0.1:2942".into();
            });
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }

        let result = stream_once(&live, &port_up, remote.as_deref()).await;
        set(&live, |l| {
            if l.connected {
                l.event(format!("telemetry stream lost: {}", result.as_ref().err().map(String::as_str).unwrap_or("ended")));
            }
            l.connected = false;
            l.rate = 0.0;
            l.window = None;
            l.status = match &result {
                Ok(()) => "stream ended; reconnecting".into(),
                Err(e) => format!("{e}; retrying"),
            };
        });
        // reconnect in 2 s; meanwhile keep saying whether the game itself is still there. A wrong
        // passphrase isn't tried over and over: every 30 s, or as soon as there's another one
        let locked = result.as_ref().is_err_and(|e| e == LOCKED);
        let tried = passphrase();
        for k in 0..if locked { 300 } else if remote.is_some() { 30 } else { 20 } {
            if locked && (remote.is_none() && !port_up.load(Ordering::Relaxed) || k % 10 == 9 && passphrase() != tried) {
                break;
            }
            // the address changed in the Telemetry check: try the new one now
            if k % 10 == 9 && game_pc() != remote {
                break;
            }
            set(&live, |l| l.port_up = remote.is_some() || port_up.load(Ordering::Relaxed));
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

fn refused(s: tonic::Status) -> String {
    match s.code() {
        tonic::Code::Unauthenticated | tonic::Code::PermissionDenied => LOCKED.into(),
        c => format!("game refused the stream ({c}: {})", s.message()),
    }
}

async fn stream_once(live: &Arc<Mutex<Live>>, port_up: &Arc<AtomicBool>, remote: Option<&str>) -> Result<(), String> {
    let at = format!("http://{}", remote.unwrap_or(LOCAL));
    let channel = tonic::transport::Endpoint::from_shared(at)
        .map_err(|e| format!("not an address ({e})"))?
        .connect_timeout(Duration::from_secs(if remote.is_some() { 4 } else { 2 }))
        .connect()
        .await
        .map_err(|e| format!("connect failed ({e})"))?;
    let mut client = GameTelemetryServiceClient::new(channel);
    let mut stream = client
        .telemetry_stream(request(passphrase().as_deref()))
        .await
        .map_err(refused)?
        .into_inner();

    set(live, |l| {
        l.connected = true;
        l.port_up = true;
        l.connected_at = Some(crate::now_secs());
        l.status = "streaming".into();
        l.event("telemetry stream connected".into());
    });

    loop {
        if remote.is_none() && !port_up.load(Ordering::Relaxed) {
            return Err("game closed the port".into());
        }
        if game_pc().as_deref() != remote {
            return Err("the game PC changed".into());
        }
        match tokio::time::timeout(SILENT, stream.message()).await {
            Err(_) => return Err(format!("no data for {}s", SILENT.as_secs())),
            Ok(Err(s)) if matches!(s.code(), tonic::Code::Unauthenticated | tonic::Code::PermissionDenied) => return Err(refused(s)),
            Ok(Err(s)) => return Err(format!("stream error ({}: {})", s.code(), s.message())),
            Ok(Ok(None)) => return Ok(()),
            Ok(Ok(Some(frame))) => set(live, |l| l.frame(frame)),
        }
    }
}

/// A full 5.0 frame built from the game's own message types and run through the real decoder
/// (Live::frame + to_value), so every feature can be tested against what 5.0 will send.
/// `contract`: include a tracked contract with details (false = the block without details,
/// as the game sends when nothing is tracked). Also the window's SC_NETMON_DEMO data.
pub fn sample_50(contract: bool) -> Value {
    use pb::*;
    let place = |n: &str| LocationName { id: n.to_lowercase(), display_name: n.into() };
    let now_ms = crate::now_secs() as i64 * 1000;
    let f = TelemetryStreamResponse {
        actor: Some(ActorFrame {
            vitals: Some(ActorVitals {
                health: Some(Gauge { current: 80.0, max: 100.0 }),
                oxygen: Some(Gauge { current: 1.0, max: 1.0 }),
                body_temperature: Some(Gauge { current: 36.6, max: 100.0 }),
                ..Default::default()
            }),
            state: Some(ActorState {
                locomotion: ActorLocomotionState::Seated as i32,
                crew_role: ActorCrewRole::Pilot as i32,
                seat_name: "MISC_Prospector_Seat_Pilot_970500544743".into(),
                uec_balance: 125_000,
                operator_mode: Some(ActorOperatorMode::Mining as i32),
                location: Some(ActorLocation {
                    hierarchy: vec![place("Stanton"), place("Crusader"), place("Daymar")],
                    jurisdiction: Some(place("Crusader Industries")),
                    armistice_zone: false,
                }),
                tracked_contract: Some(ActorContract {
                    revision: 3,
                    details: contract.then(|| ContractDetails {
                        contract_id: "c-1".into(),
                        title: "Deliver ore".into(),
                        giver_name: "Shubin".into(),
                        current_objective: Some(ContractObjective { text: "Mine 10 SCU of Agricium".into() }),
                        objectives_completed: 1,
                        objectives_total: 3,
                        ends_at_unix_ms: Some(now_ms + 15 * 60 * 1000),
                    }),
                }),
                crime_stat: 0,
                player_name: "Tester".into(),
            }),
            environment: Some(ActorEnvironment { external_temperature: -20.0, ambient_radiation_rate: 0.0, breathable_atmosphere: false }),
        }),
        vehicle: Some(VehicleFrame {
            state: Some(VehicleState {
                name: "MISC_Prospector_970500544709".into(),
                class_name: "MISC_Prospector".into(),
                r#type: VehicleType::Spaceship as i32,
                power: Some(VehiclePowerState { powerplants: true, engines: true, ..Default::default() }),
                shields: Some(VehicleShields { level: 0.8, faces: vec![0.9, 0.7, 0.8, 0.8] }),
                health: Some(0.95),
                master_mode: Some(VehicleMasterModeState { mode: VehicleMasterMode::Scm as i32, spooled: true }),
                quantum_travel: Some(VehicleQuantumTravel {
                    state: QuantumTravelState::Traveling as i32,
                    spool_ratio: 1.0,
                    calibration_ratio: 1.0,
                    destination: Some(place("Yela")),
                    eta_seconds: Some(42.0),
                    remaining_distance_m: Some(1.2e9),
                }),
                flight: Some(VehicleFlight {
                    state: Some(VehicleFlightState { is_landed: false, gear: Some(1), ..Default::default() }),
                    instruments: Some(VehicleFlightInstruments { speed: 3.0e7, hydrogen_fuel: 0.9, ..Default::default() }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        }),
        game: Some(GameFrame {
            state: GameState::InGame as i32,
            menu_open: false,
            game_mode: "SC_Default".into(),
            debug: Some(GameDebugInfo {
                fps: 58.0,
                frame_time_ms: 17.2,
                main_thread_ms: 12.4,
                render_thread_ms: 9.8,
                gpu_ms: Some(11.5),
                vram: Some(VideoMemory { used_mb: 9800, budget_mb: 12000 }),
                network: Some(NetworkStats { ping_ms: 62.0, packet_loss_percent: 0.0, bits_per_second_in: 480_000, bits_per_second_out: 96_000 }),
                server: Some(ServerPerformance { fps: 24.0, min_frame_time_ms: 30.0, max_frame_time_ms: 90.0, hitch_count: 2 }),
                universe_time_unix_ms: now_ms,
                shard_id: Some("pub_euw1b_11218823_110".into()),
                shard_name: Some("EU West 1B".into()),
            }),
        }),
        ..Default::default()
    };
    let mut live = Live::default();
    live.frame(f);
    live.to_value()
}

#[cfg(test)]
mod stream50_tests {
    use serde_json::Value;

    #[test]
    fn vtol_is_off_on_ships_without_it() {
        use super::name_vehicle;
        use serde_json::{json, Value};
        let vtol = |class: &str, id: &str, sent: Value| {
            let mut v = json!({ "state": { "class_name": class, "name": format!("{class}_{id}"), "flight": { "state": { "vtol": sent } } } });
            name_vehicle(&mut v);
            v["state"]["flight"]["state"]["vtol"].clone()
        };
        // as the game sent it for a Hurricane on 2026-12-12: "deployed" on a ship with no VTOL
        assert_eq!(vtol("ANVL_Hurricane", "100001", json!(3)), json!(1));
        assert_eq!(vtol("ANVL_Hurricane", "100001", Value::Null), json!(1));
        // ships with VTOL, and ones the list doesn't know, keep what the game says
        for class in ["DRAK_Cutlass_Black", "ANVL_Valkyrie", "RSI_Perseus", "NEW_Ship"] {
            assert_eq!(vtol(class, "100002", json!(3)), json!(3), "{class}");
            assert_eq!(vtol(class, "100002", Value::Null), Value::Null, "{class}");
        }
        // seen moving: the list is wrong for this ship, so believe the game
        assert_eq!(vtol("ANVL_Arrow", "100003", json!(2)), json!(2));
        assert_eq!(vtol("ANVL_Arrow", "100003", json!(3)), json!(3));
        assert_eq!(vtol("ANVL_Arrow", "100004", json!(3)), json!(1));
    }

    #[test]
    fn decoder_keeps_every_50_field() {
        let v = super::sample_50(true);
        let a = &v["sections"]["actor"]["data"]["state"];
        assert_eq!(a["location"]["hierarchy"][2]["display_name"], "Daymar");
        assert_eq!(a["tracked_contract"]["details"]["title"], "Deliver ore");
        assert_eq!(a["operator_mode"], 7);
        assert_eq!(a["seat_name"], "Pilot seat");
        let s = &v["sections"]["vehicle"]["data"]["state"];
        assert_eq!(s["quantum_travel"]["state"], 4);
        assert_eq!(s["quantum_travel"]["destination"]["display_name"], "Yela");
        assert_eq!(s["master_mode"]["mode"], 2);
        assert_eq!(s["shields"]["faces"].as_array().map(Vec::len), Some(4));
        assert!(s["name"].as_str().unwrap_or("").contains("Prospector"), "{}", s["name"]);
        let g = &v["sections"]["game"]["data"];
        assert_eq!(g["state"], 3);
        assert_eq!(g["debug"]["server"]["fps"], 24.0);
        assert_eq!(g["debug"]["network"]["ping_ms"], 62.0);
        assert_eq!(g["debug"]["shard_name"], "EU West 1B");
        // blocks the game doesn't send come out as null, not missing
        let none = super::sample_50(false);
        assert!(none["sections"]["actor"]["data"]["state"]["tracked_contract"]["details"].is_null());
        assert_eq!(none["sections"]["vehicle"]["data"]["state"]["doors"], Value::Null);
    }

    /// Every consumer reads the 5.0 frame: Auto profile states, insights, session log,
    /// resources (location + ship type).
    #[test]
    fn features_read_the_50_frame() {
        let v = super::sample_50(true);
        let mut ins = crate::smart::Insights::default();
        ins.update(&v);
        assert!(ins.quantum, "quantum travel state 4");
        assert!(!ins.powered_off, "power block says the plant is on");
        let sit = crate::autoprofile::situation_with(&v, &ins);
        for tag in ["pilot", "seated", "mining", "quantum"] {
            assert!(sit.tags.contains(tag), "missing {tag}: {:?}", sit.tags);
        }
        assert_eq!((sit.career.as_str(), sit.role.as_str()), ("Industrial", "Light Mining"));
        assert_eq!(crate::resources::place_from_game(&v).as_deref(), Some("daymar"));
        assert_eq!(crate::resources::category(&v).map(|c| c.0), Some("ship"));
        let mut s = crate::session::Session::new(false);
        s.update(&v, &ins);
        assert!(s.timeline.iter().any(|(_, t)| t == "Contract: Deliver ore"), "{:?}", s.timeline);
        assert_eq!(s.wallet, Some(125_000));
        // a contract block without details must not log a phantom contract
        let mut s2 = crate::session::Session::new(false);
        s2.update(&super::sample_50(false), &ins);
        assert!(!s2.timeline.iter().any(|(_, t)| t.starts_with("Contract")), "{:?}", s2.timeline);
    }

    /// The 4.10 LIVE shape: no power block (null) must not read as "powered off".
    #[test]
    fn missing_power_block_is_not_powered_off() {
        let mut v = super::sample_50(false);
        v["sections"]["vehicle"]["data"]["state"]["power"] = Value::Null;
        let mut ins = crate::smart::Insights::default();
        ins.update(&v);
        assert!(!ins.powered_off);
    }

    /// 5.0 features built on the sample: notices, performance, crime stat, shield faces, states.
    #[test]
    fn features_50_batch() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let base = super::sample_50(true);
        let mut ins = crate::smart::Insights::default();
        let mut sess = crate::session::Session::new(false);
        // performance history and the new Auto states
        for k in 0..3 {
            ins.update_at(&base, at(k));
            sess.update_at(&base, &ins, at(k));
        }
        assert!(ins.perf.ping.len() >= 2 && ins.perf.server_fps.iter().all(|f| *f == 24.0));
        assert!(!ins.server_degraded);
        let sit = crate::autoprofile::situation_with(&base, &ins);
        assert!(sit.tags.contains("scm"), "{:?}", sit.tags);
        assert_eq!(sess.shard.as_deref(), Some("EU West 1B"));
        // contract ends in 15 min: no warning yet
        assert!(!sess.notices.iter().any(|(k, _)| k.starts_with("contract")));
        // armistice entry + new jurisdiction + crime stat up + rear shields down
        let mut v = base.clone();
        let st = &mut v["sections"]["actor"]["data"]["state"];
        st["location"]["armistice_zone"] = serde_json::json!(true);
        st["location"]["jurisdiction"]["display_name"] = serde_json::json!("Hurston Dynamics");
        st["crime_stat"] = serde_json::json!(2);
        st["tracked_contract"]["details"]["ends_at_unix_ms"] = serde_json::json!((crate::now_secs() as i64 + 90) * 1000);
        v["sections"]["vehicle"]["data"]["state"]["shields"]["faces"] = serde_json::json!([0.9, 0.1, 0.8, 0.8]);
        ins.update_at(&v, at(4));
        sess.update_at(&v, &ins, at(4));
        let keys: Vec<&str> = sess.notices.iter().map(|(k, _)| *k).collect();
        for k in ["entering_armistice", "jurisdiction_change", "crime_stat_increased", "contract_2min"] {
            assert!(keys.contains(&k), "missing {k}: {keys:?}");
        }
        assert!(crate::autoprofile::situation_with(&v, &ins).tags.contains("armistice"));
        assert_eq!(ins.faces_down, vec!["back".to_string()]);
        assert_eq!(ins.last_hit_face.map(|(i, _)| i), Some(1));
        assert!(ins.threat >= crate::smart::Level::Amber);
        // the location trail: Daymar after 15 s there
        for k in 5..25 {
            ins.update_at(&v, at(k));
            sess.update_at(&v, &ins, at(k));
        }
        assert_eq!(sess.trail(), ["Daymar".to_string()]);
        // server under 10 fps for 10 s: degraded
        let mut slow = v.clone();
        slow["sections"]["game"]["data"]["debug"]["server"]["fps"] = serde_json::json!(6.0);
        for k in 30..42 {
            ins.update_at(&slow, at(k));
        }
        assert!(ins.server_degraded);
    }
}

#[cfg(test)]
mod record_tool {
    use super::*;

    /// Plays such a recording (SC_REPLAY=<file>) through the states and the session, and prints what they made of it.
    #[test]
    #[ignore = "a tool"]
    fn replay_the_ship() {
        let t0 = Instant::now();
        let (mut ins, mut s) = (crate::smart::Insights::default(), crate::session::Session::new(false));
        let (mut combat, mut quantum) = (false, false);
        for l in std::fs::read_to_string(std::env::var("SC_REPLAY").unwrap()).unwrap().lines() {
            let r: Value = serde_json::from_str(l).unwrap();
            let (t, x) = (r["t"].as_f64().unwrap(), &r["s"]);
            let state = json!({ "name": x["class"], "class_name": x["class"], "quantum_travel": x["q"], "master_mode": x["mode"], "shields": { "level": x["shields"], "faces": [x["shields"]] },
                "power": x["power"], "annunciators": x["lights"], "health": x["health"], "flight": { "state": x["flight"], "instruments": x["in"] } });
            let live = json!({ "connected": true, "sections": { "vehicle": { "stale": false, "data": { "state": state } }, "force_feedback": { "stale": x["ff"].is_null(), "data": x["ff"] },
                "actor": { "stale": false, "data": { "state": { "operator_mode": x["op"], "uec_balance": 1 } } } } });
            let now = t0 + Duration::from_secs_f64(t);
            ins.update_at(&live, now);
            s.update_at(&live, &ins, now);
            if ins.combat != combat {
                combat = ins.combat;
                println!("{t:.2} combat {combat} {}", ins.combat_sign);
            }
            if ins.quantum != quantum {
                quantum = ins.quantum;
                println!("{t:.2} quantum {quantum}");
            }
        }
        for j in &s.jumps {
            println!("{j:?}");
        }
        println!("{}", s.report());
    }

    /// Writes what the ship says, each time it changes, to SC_RECORD=<file> for SC_RECORD_SECS seconds.
    #[test]
    #[ignore = "a tool"]
    fn record_the_ship() {
        use std::io::Write;
        let secs: u64 = std::env::var("SC_RECORD_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
        let mut out = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var("SC_RECORD").unwrap()).unwrap();
        let live = Arc::new(Mutex::new(Live::default()));
        spawn(Arc::clone(&live), Arc::new(AtomicBool::new(true)));
        let t0 = Instant::now();
        let mut last = Value::Null;
        while t0.elapsed().as_secs() < secs {
            std::thread::sleep(Duration::from_millis(50));
            let v = live.lock().unwrap().to_value();
            let veh = &v["sections"]["vehicle"];
            let st = &veh["data"]["state"];
            if veh["stale"].as_bool() != Some(false) || st.is_null() {
                continue;
            }
            let now = json!({ "class": st["class_name"], "q": st["quantum_travel"], "mode": st["master_mode"], "shields": st["shields"]["level"], "power": st["power"], "lights": st["annunciators"],
                "health": st["health"], "flight": st["flight"]["state"], "in": st["flight"]["instruments"], "ff": v["sections"]["force_feedback"]["data"], "op": v["sections"]["actor"]["data"]["state"]["operator_mode"] });
            if now != last {
                writeln!(out, "{}", json!({ "t": t0.elapsed().as_secs_f64(), "s": now })).unwrap();
                last = now;
            }
        }
    }
}

#[cfg(test)]
mod power_tests {
    use super::*;

    /// What the game sent on 2026-12-28 and 29, and what counts as the ship being on.
    #[test]
    fn a_called_ship_on_standby_is_off() {
        const ALL: [&str; 9] = ["powerplants", "engines", "weapons", "coolers", "life_support", "gravity_generators", "sensors", "shield_generators", "shield_emitters"];
        let ship = |kind: i64, on: &[&str]| {
            let power: serde_json::Map<String, Value> = ALL.iter().map(|k| (k.to_string(), json!(on.contains(k)))).collect();
            let mut st = json!({ "type": kind, "power": power });
            settle_power(st.as_object_mut().unwrap());
            (st["power"]["powerplants"] == json!(true), st["power"]["standby"] == json!(true))
        };
        let called = ["powerplants", "coolers", "life_support"];
        assert_eq!(ship(1, &called), (false, true), "Nomad, just called");
        assert_eq!(ship(1, &[]), (false, false), "Spirit, switched off from the seat");
        assert_eq!(ship(1, &["powerplants", "coolers", "life_support", "sensors", "weapons", "shield_generators", "shield_emitters"]), (true, false), "Nomad after one press");
        assert_eq!(ship(1, &["powerplants", "coolers", "life_support", "sensors", "weapons"]), (true, false), "MOLE parked in NAV");
        assert_eq!(ship(1, &["powerplants", "engines"]), (true, false), "the rest switched off by hand");
        assert_eq!(ship(2, &called), (true, false), "a ground vehicle: as sent");
        // nothing sent, or only part of it: as it is
        for power in [Value::Null, json!({ "powerplants": true })] {
            let mut st = json!({ "type": 1, "power": power });
            settle_power(st.as_object_mut().unwrap());
            assert_eq!(st["power"], power);
        }
    }
}

#[cfg(test)]
mod fuel_tests {
    use super::*;

    #[test]
    fn a_parked_ship_keeps_its_last_fuel() {
        let ship = |name: &str, engines: bool, h2: f64, qt: Option<f64>| {
            let mut st = json!({ "power": { "engines": engines }, "flight": { "instruments": { "hydrogen_fuel": h2, "quantum_fuel": qt } } });
            settle_fuel(name, st.as_object_mut().unwrap());
            let i = &st["flight"]["instruments"];
            (i["hydrogen_fuel"].as_f64(), i["quantum_fuel"].as_f64(), i["fuel_held"].as_bool())
        };
        assert_eq!(ship("mole", false, 0.0, None), (None, None, Some(false)), "not known yet: nothing, not 0 %");
        assert_eq!(ship("mole", true, 0.9, Some(0.6)), (Some(0.9), Some(0.6), None));
        assert_eq!(ship("mole", false, 0.0, None), (Some(0.9), Some(0.6), Some(true)));
        assert_eq!(ship("arrow", false, 0.0, None), (None, None, Some(false)), "another ship");
        assert_eq!(ship("mole", true, 0.0, Some(0.6)), (Some(0.0), Some(0.6), None), "really empty");
    }
}

#[cfg(test)]
mod address_tests {
    use super::address;

    #[test]
    fn game_pc_addresses() {
        assert_eq!(address("192.168.1.20").as_deref(), Some("192.168.1.20:2942"));
        assert_eq!(address(" gamepc.local:2943 ").as_deref(), Some("gamepc.local:2943"));
        assert_eq!(address("[fe80::1]").as_deref(), Some("[fe80::1]:2942"));
        assert_eq!(address("[fe80::1]:3000").as_deref(), Some("[fe80::1]:3000"));
        assert_eq!(address("fe80::1").as_deref(), Some("[fe80::1]:2942"));
        // this PC is the default, and nonsense is nothing
        for t in ["", "127.0.0.1", "localhost:2942", "http://x", "a b", "pc:0", "pc:80", "pc:99999", "pc;rm"] {
            assert_eq!(address(t), None, "{t}");
        }
        assert_eq!(address("127.0.0.1:2943").as_deref(), Some("127.0.0.1:2943"), "this PC on another port");
    }
}

#[cfg(test)]
mod contract_tests {
    use super::keep_contract;
    use serde_json::json;

    #[test]
    fn details_stay_between_revisions() {
        let mut kept = None;
        let frame = |d: serde_json::Value, rev: u32| json!({ "state": { "tracked_contract": { "revision": rev, "details": d } } });
        // the first frame of revision 1 brings the details; the next ones only the revision
        let mut f = frame(json!({ "title": "Deliver ore" }), 1);
        keep_contract(&mut f, &mut kept);
        let mut f = frame(json!(null), 1);
        keep_contract(&mut f, &mut kept);
        assert_eq!(f.pointer("/state/tracked_contract/details/title").and_then(|t| t.as_str()), Some("Deliver ore"));
        // a new revision with its details replaces them
        let mut f = frame(json!({ "title": "Deliver ore", "objectives_completed": 1 }), 2);
        keep_contract(&mut f, &mut kept);
        let mut f = frame(json!(null), 2);
        keep_contract(&mut f, &mut kept);
        assert_eq!(f.pointer("/state/tracked_contract/details/objectives_completed"), Some(&json!(1)));
        // nothing tracked any more: forgotten
        let mut f = json!({ "state": { "tracked_contract": null } });
        keep_contract(&mut f, &mut kept);
        assert!(kept.is_none());
        let mut f = frame(json!(null), 3);
        keep_contract(&mut f, &mut kept);
        assert!(f.pointer("/state/tracked_contract/details").unwrap().is_null());
    }
}

#[cfg(test)]
mod passphrase_tests {
    use super::*;

    #[test]
    fn the_passphrase_is_sent_as_the_game_wants_it() {
        assert!(request(None).metadata().get("authorization").is_none(), "LIVE 4.10 has none");
        assert_eq!(request(Some("able-Baker-42")).metadata().get("authorization").unwrap(), "Bearer able-Baker-42");
        assert_eq!(clean("  able-Baker-42\r\n").as_deref(), Some("able-Baker-42"));
        for bad in ["", "  ", "two words", "line\nbreak", "caf\u{e9}", &"x".repeat(129)] {
            assert_eq!(clean(bad), None, "{bad:?}");
        }
        assert_eq!(refused(tonic::Status::unauthenticated("no")), LOCKED);
        assert!(refused(tonic::Status::unavailable("busy")).contains("busy"));
    }
}
