//! "Read the terminal" from outside the Refinery page: a spoken command, or a deck key (the plugin,
//! a program of its own, asks over a port on this PC only). Both start the same reading as the page's
//! button; what was read waits on that page to be checked, and nothing else happens by itself.
//!
//! None of it waits for the window to be drawn: a window behind the game may not be.

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::terminal_read as tr;

const PORT: &str = if cfg!(test) { "127.0.0.1:29447" } else { "127.0.0.1:29446" };
/// The voice command's action: ours, not the game's.
pub const ACTION: &str = "app:read_terminal";

static SHOW: AtomicBool = AtomicBool::new(false);

/// True once after a reading was asked for from outside: the window turns to the Refinery page.
pub fn take_show() -> bool {
    SHOW.swap(false, Relaxed)
}

/// Read the terminal now. Err: why not, in a few words.
pub fn read() -> Result<(), &'static str> {
    if !crate::capture::available() {
        return Err("not on this system yet: use a screenshot");
    }
    tr::job().start_outside().map(|()| SHOW.store(true, Relaxed))
}

/// How it's going, for the key.
fn state() -> Value {
    match tr::job().state() {
        tr::State::Busy(what) => json!({ "state": if what == tr::CHOOSE { "choose" } else { "busy" } }),
        _ => match tr::job().last() {
            Some((what, how)) => json!({ "state": how, "what": what }),
            None => json!({ "state": "idle" }),
        },
    }
}

/// The window's end: answers for as long as the program runs.
pub fn serve(ctx: eframe::egui::Context) {
    // (a second Star-Panel window finds the port taken: the first one answers)
    let Ok(sock) = UdpSocket::bind(PORT) else { return };
    std::thread::spawn(move || answer(&sock, &|| {
        let _ = read();
        ctx.request_repaint();
    }));
}

fn answer(sock: &UdpSocket, read: &dyn Fn()) {
    let mut b = [0u8; 16];
    loop {
        match sock.recv_from(&mut b) {
            Ok((n, from)) => {
                if &b[..n] == b"read" {
                    read();
                }
                let _ = sock.send_to(state().to_string().as_bytes(), from);
            }
            // (Windows reports an earlier answer's lost reader here)
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The plugin's end.
#[derive(Default)]
pub struct Link {
    sock: Option<UdpSocket>,
    state: Value,
    at: Option<Instant>,
}

impl Link {
    fn send(&mut self, what: &str) {
        if self.sock.is_none() {
            self.sock = UdpSocket::bind("127.0.0.1:0").ok().filter(|s| s.set_nonblocking(true).is_ok() && s.connect(PORT).is_ok());
        }
        if let Some(s) = &self.sock {
            let _ = s.send(what.as_bytes());
        }
    }

    pub fn read(&mut self) {
        self.send("read");
    }

    /// Ask how it's going and take the last answer. Null = the window isn't open.
    pub fn poll(&mut self) -> Value {
        self.send("?");
        let mut b = [0u8; 512];
        while let Some(Ok(n)) = self.sock.as_ref().map(|s| s.recv(&mut b)) {
            if let Ok(v) = serde_json::from_slice(&b[..n]) {
                (self.state, self.at) = (v, Some(Instant::now()));
            }
        }
        if self.at.is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) { self.state.clone() } else { Value::Null }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_deck_key_asks_and_is_answered() {
        let sock = UdpSocket::bind(PORT).unwrap();
        let asked = Arc::new(AtomicBool::new(false));
        let a = Arc::clone(&asked);
        std::thread::spawn(move || answer(&sock, &|| a.store(true, Relaxed)));
        let wait = || std::thread::sleep(Duration::from_millis(60));
        let mut l = Link::default();
        assert!(l.poll().is_null(), "no answer yet");
        wait();
        assert_eq!(l.poll()["state"], "idle");
        assert!(!asked.load(Relaxed), "asking how it goes starts nothing");
        l.read();
        wait();
        assert!(asked.load(Relaxed));
    }
}
