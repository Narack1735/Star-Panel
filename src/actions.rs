//! Game actions (5.0): the game's own way for a tool to do one of its actions (TriggerGameAction,
//! github.com/cig-oss/starcitizen-sdk), used for the deck keys and voice commands in place of a key
//! press when the game offers that action.
//!
//! Only ever for a key you press or a command you give: nothing here triggers an action by itself.
//! It needs Star-Panel's setting (off at first) and, in the game, Options > FOIP, at the bottom:
//! Game Telemetry Actions. Everything the game doesn't offer, or won't take, is still a key press.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::telemetry::pb;
use pb::game_telemetry_service_client::GameTelemetryServiceClient;
use pb::TriggerGameActionStatus as S;

type Client = GameTelemetryServiceClient<tonic::transport::Channel>;

/// The game drops a second trigger of one action within this time (its trigger_debounce_ms).
const DEBOUNCE: Duration = Duration::from_millis(200);
/// The longest hold the game takes; it shortens anything longer.
pub const MAX_HOLD: Duration = Duration::from_secs(10);
/// A deck key held at least this long is a hold, not a tap.
pub const HOLD_FROM: Duration = Duration::from_millis(300);
/// How often the list of actions is asked again (a new patch, the game restarted, the option turned on).
const RELIST: Duration = Duration::from_secs(15);
const RPC_TIMEOUT: Duration = Duration::from_secs(3);

// ---------------------------------------------------------------- the setting

fn setting_file() -> std::path::PathBuf {
    crate::dirs::config().join("game-actions")
}

/// Star-Panel's setting: use game actions where the game offers them. Off until turned on.
pub fn wanted() -> bool {
    std::fs::read_to_string(setting_file()).is_ok_and(|s| s.trim() == "on")
}

pub fn set_wanted(on: bool) {
    let _ = crate::dirs::save(&setting_file(), if on { "on" } else { "off" });
}

/// The game's own switch (Game Telemetry Actions) as the profile of the channel played on this PC
/// says; None when that can't be read here (a game PC elsewhere, LIVE 4.10, no profile).
fn game_switch() -> Option<bool> {
    if crate::telemetry::game_pc().is_some() {
        return None;
    }
    let c = crate::game_install::current().filter(crate::game_install::Channel::own_switch)?;
    crate::game_install::settings(&c.dir)?.actions
}

/// The window's one (voice commands, the Telemetry check), started at its first use.
pub fn shared() -> GameActions {
    static ONE: std::sync::OnceLock<GameActions> = std::sync::OnceLock::new();
    ONE.get_or_init(GameActions::start).clone()
}

// ---------------------------------------------------------------- what the game says

/// What became of one trigger.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// the game did it
    Done,
    /// too soon after the last one: dropped, as a key the game ignores
    Busy,
    /// the game heard it and won't do it now (why, in a few words)
    Refused(&'static str),
    /// the game didn't take it at all (not an action it knows, not reachable): press the key instead
    NotTaken,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// who asked: a deck key's context, or "voice"
    pub ctx: String,
    pub action: String,
    pub answer: Answer,
}

/// Where things stand, for the Telemetry check and the voice page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// Star-Panel's setting is on
    pub wanted: bool,
    /// the game's own switch, where it can be read
    pub switch: Option<bool>,
    /// the actions the game offers now: name -> holdable
    pub names: HashMap<String, bool>,
    /// why there's no list, if there's none
    pub error: Option<String>,
    /// the game has been asked at least once
    pub asked: bool,
}

impl Known {
    pub fn on(&self) -> bool {
        self.wanted && self.switch != Some(false) && !self.names.is_empty()
    }
}

fn answer(status: i32) -> Answer {
    match S::try_from(status).unwrap_or(S::Unspecified) {
        S::Ok => Answer::Done,
        S::RateLimited => Answer::Busy,
        S::UnknownAction => Answer::NotTaken,
        S::MapInactive => Answer::Refused("not where you are now"),
        S::Filtered => Answer::Refused("the game held it back"),
        S::HoldNotAllowed => Answer::Refused("can't be held"),
        S::Failed => Answer::Refused("the game couldn't"),
        S::Unspecified => Answer::Refused("no answer"),
    }
}

// ---------------------------------------------------------------- the worker

enum Order {
    Trigger { ctx: String, action: String, hold_ms: Option<u32> },
    Relist,
}

/// Where the game is and whether to use it (the real ones read Star-Panel's files; tests set their own).
struct Source {
    address: Box<dyn Fn() -> String + Send>,
    passphrase: Box<dyn Fn() -> Option<String> + Send>,
    wanted: Box<dyn Fn() -> bool + Send>,
    switch: Box<dyn Fn() -> Option<bool> + Send>,
}

impl Default for Source {
    fn default() -> Self {
        Source {
            address: Box::new(|| crate::telemetry::game_pc().unwrap_or_else(|| "127.0.0.1:2942".into())),
            passphrase: Box::new(crate::telemetry::passphrase),
            wanted: Box::new(wanted),
            switch: Box::new(game_switch),
        }
    }
}

struct Shared {
    known: Mutex<Known>,
    outcomes: Mutex<Vec<Outcome>>,
    last: Mutex<HashMap<String, Instant>>,
}

/// The game's actions, for one process (the plugin, the window). Cheap to clone.
#[derive(Clone)]
pub struct GameActions {
    shared: Arc<Shared>,
    orders: mpsc::Sender<Order>,
}

impl GameActions {
    pub fn start() -> Self {
        Self::start_with(Source::default())
    }

    /// Wait for the game's answer to this caller's trigger of this action (the voice presser's own
    /// thread). None if none came in time. Other answers that came meanwhile are kept.
    pub fn answer_for(&self, ctx: &str, action: &str) -> Option<Answer> {
        let until = Instant::now() + RPC_TIMEOUT + Duration::from_millis(500);
        while Instant::now() < until {
            if let Ok(mut o) = self.shared.outcomes.lock() {
                if let Some(i) = o.iter().position(|x| x.ctx == ctx && x.action == action) {
                    return Some(o.remove(i).answer);
                }
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }

    /// Never on (tests of the key presses).
    #[cfg(test)]
    pub fn idle() -> Self {
        Self::start_with(Source { address: Box::new(String::new), passphrase: Box::new(|| None), wanted: Box::new(|| false), switch: Box::new(|| None) })
    }

    fn start_with(src: Source) -> Self {
        let shared = Arc::new(Shared { known: Mutex::new(Known::default()), outcomes: Mutex::new(Vec::new()), last: Mutex::new(HashMap::new()) });
        let (orders, rx) = mpsc::channel();
        let s = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("game-actions".into())
            .spawn(move || work(src, s, rx))
            .expect("game actions thread");
        GameActions { shared, orders }
    }

    /// Where things stand now.
    pub fn known(&self) -> Known {
        self.shared.known.lock().map(|k| k.clone()).unwrap_or_default()
    }

    /// Does the game take this action now? Some(holdable) if so.
    pub fn offers(&self, action: &str) -> Option<bool> {
        let k = self.shared.known.lock().ok()?;
        if !k.on() {
            return None;
        }
        k.names.get(action).copied()
    }

    /// Ask the game to do it (held for `hold` if it's holdable and asked). False if the game doesn't
    /// offer it now: press the key instead. The answer comes later, through `outcomes`.
    pub fn trigger(&self, ctx: &str, action: &str, hold: Option<Duration>) -> bool {
        let Some(holdable) = self.offers(action) else { return false };
        {
            let mut last = self.shared.last.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            if last.get(action).is_some_and(|t| now.duration_since(*t) < DEBOUNCE) {
                return true; // the game would drop it too: a double press of one key
            }
            last.insert(action.to_string(), now);
        }
        let hold_ms = hold.filter(|_| holdable).map(|d| d.min(MAX_HOLD).as_millis() as u32).filter(|ms| *ms > 0);
        self.orders.send(Order::Trigger { ctx: ctx.to_string(), action: action.to_string(), hold_ms }).is_ok()
    }

    /// The answers that came since the last call.
    pub fn outcomes(&self) -> Vec<Outcome> {
        self.shared.outcomes.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default()
    }

    /// Ask the game for its list again now (the setting was changed).
    pub fn relist(&self) {
        let _ = self.orders.send(Order::Relist);
    }
}

fn authed<T>(msg: T, passphrase: Option<&str>) -> tonic::Request<T> {
    let mut r = tonic::Request::new(msg);
    if let Some(v) = passphrase.and_then(|p| format!("Bearer {p}").parse().ok()) {
        r.metadata_mut().insert("authorization", v);
    }
    r
}

async fn connect(address: &str) -> Result<Client, String> {
    let channel = tonic::transport::Endpoint::from_shared(format!("http://{address}"))
        .map_err(|e| format!("not an address ({e})"))?
        .connect_timeout(Duration::from_secs(2))
        .connect()
        .await
        .map_err(|_| "the game isn't reachable".to_string())?;
    Ok(GameTelemetryServiceClient::new(channel))
}

/// The game's list, once: (name, category, holdable), sorted.
pub async fn list_at(address: &str, passphrase: Option<&str>) -> Result<Vec<(String, String, bool)>, String> {
    let mut client = connect(address).await?;
    let r = tokio::time::timeout(RPC_TIMEOUT, client.list_triggerable_actions(authed(pb::ListTriggerableActionsRequest {}, passphrase)))
        .await
        .map_err(|_| "the game didn't answer".to_string())?
        .map_err(refused)?
        .into_inner();
    let mut v: Vec<_> = r.actions.into_iter().map(|a| (a.action_name, a.category, a.holdable)).collect();
    v.sort();
    Ok(v)
}

/// The running game's list, for `star-panel --game-actions`.
pub async fn list() -> Result<Vec<(String, String, bool)>, String> {
    let src = Source::default();
    list_at(&(src.address)(), (src.passphrase)().as_deref()).await
}

/// Trigger one action on the running game and say what it answered (`star-panel --game-action`).
pub async fn trigger_once(action: &str, hold: Option<Duration>) -> Result<String, String> {
    let src = Source::default();
    let mut client = None;
    let hold_ms = hold.map(|d| d.min(MAX_HOLD).as_millis() as u32);
    match trigger_with(&mut client, &(src.address)(), (src.passphrase)().as_deref(), action, hold_ms).await {
        Ok(a) => Ok(format!("{a:?}")),
        Err(Some(e)) => Err(e),
        Err(None) => Err("the game didn't answer".into()),
    }
}

fn refused(s: tonic::Status) -> String {
    match s.code() {
        tonic::Code::Unauthenticated => "the game wants its telemetry passphrase".into(),
        tonic::Code::PermissionDenied => "the game turned it down: Game Telemetry Actions is off".into(),
        tonic::Code::Unimplemented => "this game has no game actions (before 5.0)".into(),
        _ => format!("the game said: {}", s.message()),
    }
}

fn work(src: Source, shared: Arc<Shared>, orders: mpsc::Receiver<Order>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let mut client: Option<(String, Client)> = None;
    let mut listed_at: Option<Instant> = None;
    loop {
        let wait = listed_at.map(|t| RELIST.saturating_sub(t.elapsed())).unwrap_or(Duration::ZERO);
        let order = match orders.recv_timeout(wait) {
            Ok(o) => o,
            Err(mpsc::RecvTimeoutError::Timeout) => Order::Relist,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let address = (src.address)();
        let passphrase = (src.passphrase)();
        match order {
            Order::Relist => {
                listed_at = Some(Instant::now());
                let mut k = Known { wanted: (src.wanted)(), switch: (src.switch)(), asked: true, ..Default::default() };
                if k.wanted && k.switch != Some(false) {
                    match rt.block_on(list_with(&mut client, &address, passphrase.as_deref())) {
                        Ok(list) => k.names = list.into_iter().map(|(n, _, h)| (n, h)).collect(),
                        Err(e) => {
                            client = None;
                            k.error = Some(e);
                        }
                    }
                } else {
                    client = None; // nothing open while it isn't used
                }
                if let Ok(mut known) = shared.known.lock() {
                    *known = k;
                }
            }
            Order::Trigger { ctx, action, hold_ms } => {
                let got = rt.block_on(trigger_with(&mut client, &address, passphrase.as_deref(), &action, hold_ms));
                let answer = match got {
                    Ok(a) => a,
                    // not reached, or turned away before it acted: the key does it, and the list is
                    // asked again before the next press goes this way
                    Err(Some(e)) => {
                        client = None;
                        if let Ok(mut k) = shared.known.lock() {
                            k.names.clear();
                            k.error = Some(e);
                        }
                        listed_at = Some(Instant::now());
                        Answer::NotTaken
                    }
                    Err(None) => Answer::Refused("the game didn't answer"),
                };
                if answer == Answer::NotTaken {
                    if let Ok(mut k) = shared.known.lock() {
                        k.names.remove(&action); // e.g. gone in a new patch: keys from now on
                    }
                }
                if let Ok(mut o) = shared.outcomes.lock() {
                    o.push(Outcome { ctx, action, answer });
                }
            }
        }
    }
}

async fn client_for<'a>(client: &'a mut Option<(String, Client)>, address: &str) -> Result<&'a mut Client, String> {
    if client.as_ref().is_none_or(|(a, _)| a != address) {
        *client = Some((address.to_string(), connect(address).await?));
    }
    Ok(&mut client.as_mut().expect("just set").1)
}

async fn list_with(client: &mut Option<(String, Client)>, address: &str, passphrase: Option<&str>) -> Result<Vec<(String, String, bool)>, String> {
    let c = client_for(client, address).await?;
    let r = tokio::time::timeout(RPC_TIMEOUT, c.list_triggerable_actions(authed(pb::ListTriggerableActionsRequest {}, passphrase)))
        .await
        .map_err(|_| "the game didn't answer".to_string())?
        .map_err(refused)?
        .into_inner();
    Ok(r.actions.into_iter().map(|a| (a.action_name, a.category, a.holdable)).collect())
}

/// Ok(answer) when the game answered; Err(Some(why)) when it surely didn't act (unreachable,
/// refused the call); Err(None) when it can't be told (no answer in time).
async fn trigger_with(client: &mut Option<(String, Client)>, address: &str, passphrase: Option<&str>, action: &str, hold_ms: Option<u32>) -> Result<Answer, Option<String>> {
    let c = client_for(client, address).await.map_err(Some)?;
    let req = authed(pb::TriggerGameActionRequest { action_name: action.to_string(), hold_ms }, passphrase);
    match tokio::time::timeout(RPC_TIMEOUT, c.trigger_game_action(req)).await {
        Ok(Ok(r)) => Ok(answer(r.into_inner().status)),
        Ok(Err(s)) if matches!(s.code(), tonic::Code::DeadlineExceeded | tonic::Code::Cancelled) => Err(None),
        Ok(Err(s)) => Err(Some(refused(s))),
        Err(_) => Err(None),
    }
}

// ---------------------------------------------------------------- tests: a stand-in game

#[cfg(test)]
pub(crate) mod fake {
    //! A stand-in for the game's service: answers the list and records each trigger.
    use super::pb;
    use pb::game_telemetry_service_server::{GameTelemetryService, GameTelemetryServiceServer};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    pub struct Game {
        pub actions: Vec<(&'static str, bool)>,
        /// what each trigger gets back, by action (else OK)
        pub answers: Vec<(&'static str, pb::TriggerGameActionStatus)>,
        pub passphrase: Option<&'static str>,
        /// (action, hold_ms) of every trigger, in order
        pub calls: Mutex<Vec<(String, Option<u32>)>>,
    }

    pub struct Svc(pub Arc<Game>);

    impl Svc {
        fn check<T>(&self, r: &tonic::Request<T>) -> Result<(), tonic::Status> {
            let Some(p) = self.0.passphrase else { return Ok(()) };
            let got = r.metadata().get("authorization").and_then(|v| v.to_str().ok());
            if got == Some(&format!("Bearer {p}")) { Ok(()) } else { Err(tonic::Status::unauthenticated("passphrase")) }
        }
    }

    #[tonic::async_trait]
    impl GameTelemetryService for Svc {
        type TelemetryStreamStream = std::pin::Pin<Box<dyn tokio_stream::Stream<Item = Result<pb::TelemetryStreamResponse, tonic::Status>> + Send>>;
        async fn telemetry_stream(&self, _: tonic::Request<pb::TelemetryStreamRequest>) -> Result<tonic::Response<Self::TelemetryStreamStream>, tonic::Status> {
            Err(tonic::Status::unimplemented("not in this stand-in"))
        }
        async fn trigger_game_action(&self, r: tonic::Request<pb::TriggerGameActionRequest>) -> Result<tonic::Response<pb::TriggerGameActionResponse>, tonic::Status> {
            self.check(&r)?;
            let r = r.into_inner();
            self.0.calls.lock().unwrap().push((r.action_name.clone(), r.hold_ms));
            let status = if !self.0.actions.iter().any(|(a, _)| *a == r.action_name) {
                pb::TriggerGameActionStatus::UnknownAction
            } else {
                self.0.answers.iter().find(|(a, _)| *a == r.action_name).map(|(_, s)| *s).unwrap_or(pb::TriggerGameActionStatus::Ok)
            };
            Ok(tonic::Response::new(pb::TriggerGameActionResponse { status: status as i32, message: String::new() }))
        }
        async fn list_triggerable_actions(&self, r: tonic::Request<pb::ListTriggerableActionsRequest>) -> Result<tonic::Response<pb::ListTriggerableActionsResponse>, tonic::Status> {
            self.check(&r)?;
            let actions = self.0.actions.iter().map(|(a, h)| pb::TriggerableAction { action_name: a.to_string(), category: "test".into(), holdable: *h }).collect();
            Ok(tonic::Response::new(pb::ListTriggerableActionsResponse { actions }))
        }
    }

    /// Serve it on a free local port, in its own thread; returns "127.0.0.1:port".
    pub fn serve(game: Arc<Game>) -> String {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(tonic::transport::Server::builder().add_service(GameTelemetryServiceServer::new(Svc(game))).serve(addr)).unwrap();
        });
        // up once it accepts
        for _ in 0..100 {
            if std::net::TcpStream::connect(addr).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        format!("127.0.0.1:{port}")
    }
}

#[cfg(test)]
pub(crate) fn for_test(address: String, wanted: bool, switch: Option<bool>, passphrase: Option<&'static str>) -> GameActions {
    let a = GameActions::start_with(Source {
        address: Box::new(move || address.clone()),
        passphrase: Box::new(move || passphrase.map(String::from)),
        wanted: Box::new(move || wanted),
        switch: Box::new(move || switch),
    });
    a.wait_listed();
    a
}

#[cfg(test)]
impl GameActions {
    /// Wait for the first list (tests).
    pub(crate) fn wait_listed(&self) {
        for _ in 0..250 {
            if self.known().asked {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for `n` answers (tests).
    pub(crate) fn wait_outcomes(&self, n: usize) -> Vec<Outcome> {
        let mut got = Vec::new();
        for _ in 0..250 {
            got.extend(self.outcomes());
            if got.len() >= n {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        got
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fake::Game;

    fn game(actions: Vec<(&'static str, bool)>) -> Arc<Game> {
        Arc::new(Game { actions, ..Default::default() })
    }

    #[test]
    fn triggers_what_the_game_offers_and_nothing_else() {
        let g = game(vec![("v_lights", false), ("v_invoke_ping", true)]);
        let a = for_test(fake::serve(Arc::clone(&g)), true, Some(true), None);
        assert_eq!(a.offers("v_lights"), Some(false));
        assert_eq!(a.offers("v_invoke_ping"), Some(true));
        assert_eq!(a.offers("crouch"), None, "not offered: the caller presses the key");
        assert!(!a.trigger("k1", "crouch", None));
        assert!(a.trigger("k1", "v_lights", Some(Duration::from_secs(2))), "a hold on a tap action is a tap");
        assert!(a.trigger("k2", "v_invoke_ping", Some(Duration::from_millis(1500))));
        let got = a.wait_outcomes(2);
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|o| o.answer == Answer::Done), "{got:?}");
        assert_eq!(*g.calls.lock().unwrap(), vec![("v_lights".to_string(), None), ("v_invoke_ping".to_string(), Some(1500))]);
    }

    #[test]
    fn holds_are_cut_at_ten_seconds() {
        let g = game(vec![("v_scanning_trigger_scan", true)]);
        let a = for_test(fake::serve(Arc::clone(&g)), true, None, None);
        assert!(a.trigger("k", "v_scanning_trigger_scan", Some(Duration::from_secs(30))));
        a.wait_outcomes(1);
        assert_eq!(g.calls.lock().unwrap()[0].1, Some(10_000));
    }

    #[test]
    fn off_in_star_panel_or_in_the_game_means_keys() {
        let addr = fake::serve(game(vec![("v_lights", false)]));
        let off = for_test(addr.clone(), false, Some(true), None);
        assert_eq!(off.offers("v_lights"), None);
        assert!(!off.trigger("k", "v_lights", None));
        let game_off = for_test(addr.clone(), true, Some(false), None);
        assert_eq!(game_off.offers("v_lights"), None);
        assert!(game_off.known().wanted && game_off.known().switch == Some(false));
        let on = for_test(addr, true, Some(true), None);
        assert!(on.known().on());
    }

    #[test]
    fn no_game_means_keys() {
        // a port nothing listens on
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let a = for_test(format!("127.0.0.1:{port}"), true, Some(true), None);
        assert_eq!(a.offers("v_lights"), None);
        assert!(a.known().error.is_some());
    }

    #[test]
    fn the_passphrase_goes_with_every_call() {
        let g = Arc::new(Game { actions: vec![("v_lights", false)], passphrase: Some("amber-words"), ..Default::default() });
        let addr = fake::serve(Arc::clone(&g));
        let wrong = for_test(addr.clone(), true, None, Some("nope"));
        assert_eq!(wrong.offers("v_lights"), None);
        assert_eq!(wrong.known().error.as_deref(), Some("the game wants its telemetry passphrase"));
        let right = for_test(addr, true, None, Some("amber-words"));
        assert!(right.trigger("k", "v_lights", None));
        assert_eq!(right.wait_outcomes(1)[0].answer, Answer::Done);
    }

    #[test]
    fn answers_the_game_gives() {
        let g = Arc::new(Game {
            actions: vec![("v_lights", false), ("v_self_destruct", false), ("v_ifcs_toggle", false)],
            answers: vec![("v_lights", S::MapInactive), ("v_self_destruct", S::Filtered), ("v_ifcs_toggle", S::RateLimited)],
            ..Default::default()
        });
        let a = for_test(fake::serve(g), true, None, None);
        for x in ["v_lights", "v_self_destruct", "v_ifcs_toggle"] {
            assert!(a.trigger("k", x, None));
        }
        let got = a.wait_outcomes(3);
        let of = |x: &str| got.iter().find(|o| o.action == x).map(|o| o.answer.clone());
        assert_eq!(of("v_lights"), Some(Answer::Refused("not where you are now")));
        assert_eq!(of("v_self_destruct"), Some(Answer::Refused("the game held it back")));
        assert_eq!(of("v_ifcs_toggle"), Some(Answer::Busy));
    }

    #[test]
    fn an_action_gone_from_the_game_goes_back_to_its_key() {
        // listed, then the game says it doesn't know it (a patch changed it under a running plugin)
        let g = Arc::new(Game { actions: vec![("v_lights", false)], answers: vec![("v_lights", S::UnknownAction)], ..Default::default() });
        let a = for_test(fake::serve(g), true, None, None);
        assert!(a.trigger("k", "v_lights", None));
        assert_eq!(a.wait_outcomes(1)[0].answer, Answer::NotTaken);
        assert_eq!(a.offers("v_lights"), None, "the key from now on");
    }

    #[test]
    fn a_double_press_is_one_trigger() {
        let g = game(vec![("v_lights", false)]);
        let a = for_test(fake::serve(Arc::clone(&g)), true, None, None);
        assert!(a.trigger("k", "v_lights", None));
        assert!(a.trigger("k", "v_lights", None), "taken, and dropped as the game would");
        std::thread::sleep(DEBOUNCE + Duration::from_millis(50));
        assert!(a.trigger("k", "v_lights", None));
        a.wait_outcomes(2);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(g.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn status_words() {
        assert_eq!(answer(S::Ok as i32), Answer::Done);
        assert_eq!(answer(S::HoldNotAllowed as i32), Answer::Refused("can't be held"));
        assert_eq!(answer(99), Answer::Refused("no answer"));
    }
}
