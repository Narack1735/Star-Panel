//! One picture of the game's window, when the user asks for it (Refinery page, "Read the terminal").
//!
//! On Linux the desktop hands it over: its screen sharing portal asks which window to share, once,
//! and remembers the answer. Sharing is on only while the picture is taken. Star-Panel gets that one
//! window, not the screen, and the picture is never written to disk. This works for a game on
//! Wayland itself as well as through X11, and with other windows in front of it.
//!
//! On Windows it's Windows Graphics Capture, the system's own way to picture one window (as OBS does),
//! also with others in front; where that doesn't work, the part of the screen the window covers.
//!
//! On Linux the picture comes through PipeWire, whose library is part of any desktop that has the portal. It's
//! loaded when needed (nothing to install or build against); the few structures used here are
//! part of its stable interface.

use std::path::PathBuf;

use image::RgbImage;

/// Can this system give a picture of one window?
pub fn available() -> bool {
    cfg!(any(target_os = "linux", windows))
}

/// Does the desktop ask which window? (Windows finds the game's by itself.)
pub fn asks() -> bool {
    cfg!(target_os = "linux")
}

/// The portal's token for the window chosen before: it's good for one use, and gives the next.
fn token_file() -> PathBuf {
    crate::dirs::config().join("shared-window.txt")
}

/// Has a window been chosen before?
pub fn chosen() -> bool {
    !asks() || token_file().is_file()
}

/// Ask which window again, next time.
pub fn forget() {
    let _ = std::fs::remove_file(token_file());
}

/// The picture.
#[cfg(windows)]
pub fn window() -> Result<RgbImage, String> {
    let (pid, _) = crate::win::find_game().ok_or("Star Citizen isn't running.")?;
    windows_::picture(pid).map(|(i, _)| i)
}

/// `--window-picture <program.exe> <file.png>`: the same for any program, to try it out. Says how the
/// picture was taken.
#[cfg(windows)]
pub fn try_out(exe: &str, file: &str) -> Result<String, String> {
    let (pid, _) = crate::win::find_process(exe).ok_or(format!("{exe} isn't running"))?;
    let (i, how) = windows_::picture(pid)?;
    i.save(file).map_err(|e| e.to_string())?;
    Ok(format!("{}x{} by {how}", i.width(), i.height()))
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn window() -> Result<RgbImage, String> {
    Err("Taking the picture isn't available on this system yet: use a screenshot.".into())
}

/// The picture. Waits for the user's choice when the desktop asks for one.
#[cfg(target_os = "linux")]
pub fn window() -> Result<RgbImage, String> {
    let token = std::fs::read_to_string(token_file()).ok();
    let share = portal::Share::open(token.as_deref().map(str::trim).filter(|t| !t.is_empty()))?;
    match &share.token {
        Some(t) => {
            let _ = crate::dirs::save(&token_file(), t);
        }
        None => forget(),
    }
    let fd = share.pipewire()?;
    pipewire::one_frame(Some(fd), share.node)
}

// ---------------------------------------------------------------- the portal

#[cfg(target_os = "linux")]
mod portal {
    use std::collections::HashMap;
    use std::os::fd::OwnedFd;

    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    const BUS: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const CAST: &str = "org.freedesktop.portal.ScreenCast";
    const WINDOW: u32 = 2; // a window, not a monitor

    /// A window being shared; sharing ends when this goes.
    pub struct Share {
        bus: Connection,
        session: OwnedObjectPath,
        pub node: u32,
        pub token: Option<String>,
    }

    type Options<'a> = HashMap<&'a str, Value<'a>>;

    fn none(e: zbus::Error) -> String {
        eprintln!("star-panel: screen sharing: {e}");
        "This desktop can't share a window with Star-Panel. Use a screenshot instead.".into()
    }

    /// A call the portal answers later, with a signal on an object named after our token.
    fn ask(bus: &Connection, cast: &Proxy, method: &str, n: u32, call: impl FnOnce(&Proxy, Value<'static>) -> zbus::Result<OwnedObjectPath>) -> Result<HashMap<String, OwnedValue>, String> {
        let me = bus.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        let handle = format!("starpanel{}_{n}", std::process::id());
        let path = format!("{PATH}/request/{me}/{handle}");
        let request = Proxy::new(bus, BUS, path, "org.freedesktop.portal.Request").map_err(none)?;
        let mut answers = request.receive_signal("Response").map_err(none)?; // (listening before it's asked)
        call(cast, Value::from(handle)).map_err(none)?;
        let m = answers.next().ok_or("The desktop didn't answer.")?;
        let (code, results): (u32, HashMap<String, OwnedValue>) = m.body().deserialize().map_err(none)?;
        match code {
            0 => Ok(results),
            1 => Err("No window was shared, so no picture was taken.".into()),
            _ => Err(format!("The desktop ended the window sharing ({method}). Try again.")),
        }
    }

    impl Share {
        pub fn open(token: Option<&str>) -> Result<Self, String> {
            let bus = Connection::session().map_err(none)?;
            // tell the desktop who's asking, so it can show our name (newer portals only)
            if let Ok(r) = Proxy::new(&bus, BUS, PATH, "org.freedesktop.host.portal.Registry") {
                let _ = r.call_method("Register", &("star-panel", Options::new()));
            }
            let cast = Proxy::new(&bus, BUS, PATH, CAST).map_err(none)?;
            let kinds: u32 = cast.get_property("AvailableSourceTypes").map_err(none)?;
            if kinds & WINDOW == 0 {
                return Err("This desktop can't share a single window. Use a screenshot instead.".into());
            }
            let version: u32 = cast.get_property("version").unwrap_or(1);

            let made = ask(&bus, &cast, "CreateSession", 1, |c, h| c.call("CreateSession", &(Options::from([("handle_token", h), ("session_handle_token", Value::from(format!("starpanel{}", std::process::id())))]),)))?;
            let session = made.get("session_handle").and_then(|v| match &**v {
                Value::Str(s) => ObjectPath::try_from(s.as_str()).ok().map(OwnedObjectPath::from),
                Value::ObjectPath(p) => Some(p.to_owned().into()),
                _ => None,
            });
            let session = session.ok_or("The desktop didn't start the window sharing.")?;
            let mut share = Share { bus: bus.clone(), session, node: 0, token: None };

            ask(&bus, &cast, "SelectSources", 2, |c, h| {
                let mut o = Options::from([("handle_token", h), ("types", Value::from(WINDOW)), ("multiple", Value::from(false))]);
                if version >= 4 {
                    o.insert("persist_mode", Value::from(2u32)); // until the user takes it back
                    if let Some(t) = token {
                        o.insert("restore_token", Value::from(t.to_string()));
                    }
                }
                c.call("SelectSources", &(&share.session, o))
            })?;
            let started = ask(&bus, &cast, "Start", 3, |c, h| c.call("Start", &(&share.session, "", Options::from([("handle_token", h)]))))?;
            let streams = started.get("streams").and_then(|v| Vec::<(u32, HashMap<String, OwnedValue>)>::try_from(v.try_clone().ok()?).ok());
            share.node = streams.and_then(|s| s.first().map(|s| s.0)).ok_or("The desktop shared no window.")?;
            share.token = started.get("restore_token").and_then(|v| <&str>::try_from(v).ok()).map(String::from);
            Ok(share)
        }

        pub fn pipewire(&self) -> Result<OwnedFd, String> {
            let cast = Proxy::new(&self.bus, BUS, PATH, CAST).map_err(none)?;
            let fd: zbus::zvariant::OwnedFd = cast.call("OpenPipeWireRemote", &(&self.session, Options::new())).map_err(none)?;
            Ok(fd.into())
        }
    }

    impl Drop for Share {
        fn drop(&mut self) {
            if let Ok(s) = Proxy::new(&self.bus, BUS, self.session.as_ref(), "org.freedesktop.portal.Session") {
                let _ = s.call_method("Close", &());
            }
        }
    }

    /// Everything up to the question itself, which the user would see.
    #[cfg(test)]
    pub fn reachable() -> Result<String, String> {
        let bus = Connection::session().map_err(none)?;
        let cast = Proxy::new(&bus, BUS, PATH, CAST).map_err(none)?;
        let made = ask(&bus, &cast, "CreateSession", 1, |c, h| c.call("CreateSession", &(Options::from([("handle_token", h), ("session_handle_token", Value::from("starpaneltest"))]),)))?;
        let s = made.get("session_handle").and_then(|v| <&str>::try_from(v).ok()).ok_or("no session")?.to_string();
        let share = Share { bus: bus.clone(), session: ObjectPath::try_from(s.as_str()).map_err(|e| e.to_string())?.into(), node: 0, token: None };
        ask(&bus, &cast, "SelectSources", 2, |c, h| c.call("SelectSources", &(&share.session, Options::from([("handle_token", h), ("types", Value::from(WINDOW)), ("persist_mode", Value::from(2u32))]))))?;
        Ok(s)
    }
}

// ---------------------------------------------------------------- PipeWire

#[cfg(target_os = "linux")]
mod pipewire {
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::os::fd::{IntoRawFd, OwnedFd};
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use image::RgbImage;
    use libloading::Library;

    type P = *mut c_void;

    // spa/utils/type.h, spa/param/*.h: numbers that are part of the protocol
    const T_ID: u32 = 3;
    const T_INT: u32 = 4;
    const T_RECT: u32 = 10;
    const T_FRACTION: u32 = 11;
    const T_OBJECT: u32 = 15;
    const T_CHOICE: u32 = 19;
    const O_FORMAT: u32 = 0x40003;
    const O_BUFFERS: u32 = 0x40004;
    const PARAM_ENUM_FORMAT: u32 = 3;
    const PARAM_FORMAT: u32 = 4;
    const PARAM_BUFFERS: u32 = 5;
    const K_MEDIA: u32 = 1;
    const K_SUBTYPE: u32 = 2;
    const K_FORMAT: u32 = 0x20001;
    const K_SIZE: u32 = 0x20003;
    const K_RATE: u32 = 0x20004;
    const K_DATA_TYPE: u32 = 6;
    const RGBX: u32 = 7;
    const BGRX: u32 = 8;
    const RGBA: u32 = 11;
    const BGRA: u32 = 12;
    const RANGE: u32 = 1;
    const ENUM: u32 = 3;
    const FLAGS: u32 = 4;

    #[repr(C)]
    struct Hook {
        _d: [usize; 6],
    }
    /// pw_stream_events, version 2
    #[repr(C)]
    struct Events {
        version: u32,
        destroy: Option<unsafe extern "C" fn(P)>,
        state_changed: Option<unsafe extern "C" fn(P, c_int, c_int, *const c_char)>,
        control_info: Option<unsafe extern "C" fn(P, u32, P)>,
        io_changed: Option<unsafe extern "C" fn(P, u32, P, u32)>,
        param_changed: Option<unsafe extern "C" fn(P, u32, *const u8)>,
        add_buffer: Option<unsafe extern "C" fn(P, P)>,
        remove_buffer: Option<unsafe extern "C" fn(P, P)>,
        process: Option<unsafe extern "C" fn(P)>,
        drained: Option<unsafe extern "C" fn(P)>,
        command: Option<unsafe extern "C" fn(P, P)>,
        trigger_done: Option<unsafe extern "C" fn(P)>,
    }
    #[repr(C)]
    struct PwBuffer {
        buffer: *mut Buffer,
        // (more follows)
    }
    #[repr(C)]
    struct Buffer {
        n_metas: u32,
        n_datas: u32,
        metas: P,
        datas: *mut Data,
    }
    #[repr(C)]
    struct Data {
        kind: u32,
        flags: u32,
        fd: i64,
        offset: u32,
        max: u32,
        data: *const u8,
        chunk: *const Chunk,
    }
    #[repr(C)]
    struct Chunk {
        offset: u32,
        size: u32,
        stride: i32,
        flags: i32,
    }

    macro_rules! api {
        ($($name:ident: fn($($a:ty),*) $(-> $r:ty)?;)*) => {
            struct Api { $($name: unsafe extern "C" fn($($a),*) $(-> $r)?,)* _lib: Library }
            impl Api {
                fn load() -> Result<Self, libloading::Error> {
                    // SAFETY: the system's PipeWire library; the signatures are those of its headers
                    unsafe {
                        let lib = Library::new("libpipewire-0.3.so.0")?;
                        Ok(Api { $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes())?,)* _lib: lib })
                    }
                }
            }
        };
    }
    api! {
        pw_init: fn(*mut c_int, P);
        pw_thread_loop_new: fn(*const c_char, P) -> P;
        pw_thread_loop_get_loop: fn(P) -> P;
        pw_thread_loop_start: fn(P) -> c_int;
        pw_thread_loop_lock: fn(P);
        pw_thread_loop_unlock: fn(P);
        pw_thread_loop_stop: fn(P);
        pw_thread_loop_destroy: fn(P);
        pw_context_new: fn(P, P, usize) -> P;
        pw_context_destroy: fn(P);
        pw_context_connect: fn(P, P, usize) -> P;
        pw_context_connect_fd: fn(P, c_int, P, usize) -> P;
        pw_core_disconnect: fn(P) -> c_int;
        pw_properties_new_string: fn(*const c_char) -> P;
        pw_stream_new: fn(P, *const c_char, P) -> P;
        pw_stream_add_listener: fn(P, *mut Hook, *const Events, P);
        pw_stream_connect: fn(P, c_int, u32, c_int, *mut *const u8, u32) -> c_int;
        pw_stream_update_params: fn(P, *mut *const u8, u32) -> c_int;
        pw_stream_dequeue_buffer: fn(P) -> *mut PwBuffer;
        pw_stream_queue_buffer: fn(P, *mut PwBuffer) -> c_int;
        pw_stream_destroy: fn(P);
    }

    // ---- pods: PipeWire's own little data format (size, type, value, padded to 8 bytes)

    fn pod(kind: u32, body: &[u8]) -> Vec<u8> {
        let mut v = [(body.len() as u32).to_ne_bytes(), kind.to_ne_bytes()].concat();
        v.extend(body);
        v.resize(v.len().next_multiple_of(8), 0);
        v
    }
    fn u32s(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_ne_bytes()).collect()
    }
    /// The first value is the one we'd like, the rest what we take.
    fn choice(how: u32, kind: u32, values: &[Vec<u8>]) -> Vec<u8> {
        let mut b = u32s(&[how, 0, values[0].len() as u32, kind]);
        b.extend(values.concat());
        pod(T_CHOICE, &b)
    }
    fn object(kind: u32, id: u32, props: &[(u32, Vec<u8>)]) -> Aligned {
        let mut b = u32s(&[kind, id]);
        for (key, value) in props {
            b.extend(u32s(&[*key, 0]));
            b.extend(value);
        }
        Aligned::of(&pod(T_OBJECT, &b))
    }
    /// Pods have to start on 8 bytes.
    struct Aligned(Vec<u64>);
    impl Aligned {
        fn of(b: &[u8]) -> Self {
            Aligned(b.chunks(8).map(|c| u64::from_ne_bytes(std::array::from_fn(|k| c.get(k).copied().unwrap_or(0)))).collect())
        }
        fn ptr(&self) -> *const u8 {
            self.0.as_ptr().cast()
        }
    }

    fn formats() -> Aligned {
        object(
            O_FORMAT,
            PARAM_ENUM_FORMAT,
            &[
                (K_MEDIA, pod(T_ID, &u32s(&[2]))),   // video
                (K_SUBTYPE, pod(T_ID, &u32s(&[1]))), // raw
                (K_FORMAT, choice(ENUM, T_ID, &[BGRX, BGRX, RGBX, BGRA, RGBA].map(|f| u32s(&[f])))),
                (K_SIZE, choice(RANGE, T_RECT, &[u32s(&[1920, 1080]), u32s(&[1, 1]), u32s(&[16_384, 16_384])])),
                (K_RATE, choice(RANGE, T_FRACTION, &[u32s(&[30, 1]), u32s(&[0, 1]), u32s(&[1000, 1])])),
            ],
        )
    }

    /// The format, width and height PipeWire settled on.
    fn settled(b: &[u8]) -> Option<(u32, u32, u32)> {
        let at = |k: usize| Some(u32::from_ne_bytes(b.get(k..k + 4)?.try_into().ok()?));
        let (mut format, mut size) = (None, None);
        let end = 8 + at(0)? as usize;
        let mut k = 16;
        while k + 16 <= end {
            let (key, len, mut kind, mut value) = (at(k)?, at(k + 8)? as usize, at(k + 12)?, k + 16);
            if kind == T_CHOICE {
                kind = at(value + 12)?;
                value += 16;
            }
            match (key, kind) {
                (K_FORMAT, T_ID) => format = at(value),
                (K_SIZE, T_RECT) => size = Some((at(value)?, at(value + 4)?)),
                _ => {}
            }
            k = (k + 16 + len).next_multiple_of(8);
        }
        let (w, h) = size?;
        Some((format?, w, h))
    }

    /// Rows of 4-byte pixels as a picture.
    fn picture((format, w, h): (u32, u32, u32), stride: usize, d: &[u8]) -> Option<RgbImage> {
        let row = w as usize * 4;
        if w == 0 || h == 0 || stride < row || d.len() < stride * (h as usize - 1) + row {
            return None;
        }
        let bgr = matches!(format, BGRX | BGRA);
        if !bgr && !matches!(format, RGBX | RGBA) {
            return None;
        }
        let mut out = Vec::with_capacity(w as usize * h as usize * 3);
        for y in 0..h as usize {
            for p in d[y * stride..y * stride + row].chunks_exact(4) {
                out.extend(if bgr { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] });
            }
        }
        RgbImage::from_raw(w, h, out)
    }

    struct Got {
        api: Api,
        stream: P,
        format: Mutex<Option<(u32, u32, u32)>>,
        end: Mutex<Option<Result<RgbImage, String>>>,
        bell: Condvar,
    }

    impl Got {
        fn finish(&self, r: Result<RgbImage, String>) {
            if let Ok(mut e) = self.end.lock() {
                e.get_or_insert(r);
                self.bell.notify_all();
            }
        }
    }

    // SAFETY (all three): called by PipeWire on its loop's thread, one at a time, with the Got that
    // one_frame keeps alive until that thread has stopped.
    unsafe extern "C" fn state_changed(d: P, _old: c_int, new: c_int, error: *const c_char) {
        let g = unsafe { &*d.cast::<Got>() };
        if new < 0 {
            let why = if error.is_null() { String::new() } else { unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned() };
            g.finish(Err(format!("The window's picture didn't come through: {why}")));
        }
    }

    unsafe extern "C" fn param_changed(d: P, id: u32, param: *const u8) {
        if id != PARAM_FORMAT || param.is_null() {
            return;
        }
        let g = unsafe { &*d.cast::<Got>() };
        let len = 8 + unsafe { param.cast::<u32>().read_unaligned() } as usize;
        if let Ok(mut f) = g.format.lock() {
            *f = settled(unsafe { std::slice::from_raw_parts(param, len) });
        }
        // in ordinary memory, please, not on the graphics card
        let b = object(O_BUFFERS, PARAM_BUFFERS, &[(K_DATA_TYPE, choice(FLAGS, T_INT, &[u32s(&[1 << 1 | 1 << 2])]))]);
        let mut p = [b.ptr()];
        unsafe { (g.api.pw_stream_update_params)(g.stream, p.as_mut_ptr(), 1) };
    }

    unsafe extern "C" fn process(d: P) {
        let g = unsafe { &*d.cast::<Got>() };
        loop {
            let b = unsafe { (g.api.pw_stream_dequeue_buffer)(g.stream) };
            if b.is_null() {
                return;
            }
            let img = unsafe { frame(g, (*b).buffer) };
            unsafe { (g.api.pw_stream_queue_buffer)(g.stream, b) };
            if let Some(i) = img {
                g.finish(Ok(i));
            }
        }
    }

    /// None: nothing in this one (only the pointer moved, or it's marked as spoiled).
    unsafe fn frame(g: &Got, b: *mut Buffer) -> Option<RgbImage> {
        if g.end.lock().ok()?.is_some() {
            return None;
        }
        let b = unsafe { b.as_ref() }.filter(|b| b.n_datas > 0)?;
        let d = unsafe { b.datas.as_ref() }.filter(|d| !d.data.is_null())?;
        let c = unsafe { d.chunk.as_ref() }.filter(|c| c.size > 0 && c.flags & 3 == 0)?;
        let f = (*g.format.lock().ok()?)?;
        let stride = if c.stride > 0 { c.stride as usize } else { f.1 as usize * 4 };
        let from = c.offset.min(d.max) as usize;
        picture(f, stride, unsafe { std::slice::from_raw_parts(d.data.add(from), d.max as usize - from) })
    }

    /// The next frame of a video node. `fd`: the portal's connection; None = the user's own (tests).
    pub fn one_frame(fd: Option<OwnedFd>, node: u32) -> Result<RgbImage, String> {
        let api = Api::load().map_err(|e| {
            eprintln!("star-panel: PipeWire: {e}");
            "PipeWire isn't on this system, so the picture can't be taken. Use a screenshot instead."
        })?;
        const BAD: &str = "The window's picture didn't come through. Try again.";
        let mut g = Box::new(Got { api, stream: std::ptr::null_mut(), format: Mutex::new(None), end: Mutex::new(None), bell: Condvar::new() });
        let events = Events { version: 2, destroy: None, state_changed: Some(state_changed), control_info: None, io_changed: None, param_changed: Some(param_changed), add_buffer: None, remove_buffer: None, process: Some(process), drained: None, command: None, trigger_done: None };
        let mut hook = Hook { _d: [0; 6] };
        // SAFETY: the calls and their order are those of PipeWire's own examples. Everything they point
        // to (g, events, hook) outlives the loop's thread, which is stopped before anything goes.
        unsafe {
            (g.api.pw_init)(std::ptr::null_mut(), std::ptr::null_mut());
            let main = (g.api.pw_thread_loop_new)(c"star-panel".as_ptr(), std::ptr::null_mut());
            if main.is_null() {
                return Err(BAD.into());
            }
            let ctx = (g.api.pw_context_new)((g.api.pw_thread_loop_get_loop)(main), std::ptr::null_mut(), 0);
            let mut core: P = std::ptr::null_mut();
            let mut going = false;
            if !ctx.is_null() && (g.api.pw_thread_loop_start)(main) == 0 {
                going = true;
                (g.api.pw_thread_loop_lock)(main);
                core = match fd {
                    Some(fd) => (g.api.pw_context_connect_fd)(ctx, fd.into_raw_fd(), std::ptr::null_mut(), 0),
                    None => (g.api.pw_context_connect)(ctx, std::ptr::null_mut(), 0),
                };
                if !core.is_null() {
                    let props = (g.api.pw_properties_new_string)(c"media.type=Video media.category=Capture media.role=Screen".as_ptr());
                    g.stream = (g.api.pw_stream_new)(core, c"star-panel".as_ptr(), props);
                }
                if g.stream.is_null() {
                    g.finish(Err(BAD.into()));
                } else {
                    let data: P = (&mut *g as *mut Got).cast();
                    (g.api.pw_stream_add_listener)(g.stream, &mut hook, &events, data);
                    let f = formats();
                    let mut p = [f.ptr()];
                    // into us (0), by itself (1), with its memory mapped (4)
                    if (g.api.pw_stream_connect)(g.stream, 0, node, 1 | 4, p.as_mut_ptr(), 1) < 0 {
                        g.finish(Err(BAD.into()));
                    }
                }
                (g.api.pw_thread_loop_unlock)(main);
            }
            let until = Instant::now() + Duration::from_secs(if going { 8 } else { 0 });
            let out = {
                let mut e = g.end.lock().map_err(|_| BAD)?;
                while e.is_none() && Instant::now() < until {
                    e = g.bell.wait_timeout(e, until.saturating_duration_since(Instant::now())).map_err(|_| BAD)?.0;
                }
                e.take().unwrap_or_else(|| Err("The window sent no picture. Is Star Citizen running and not minimised?".into()))
            };
            if going {
                (g.api.pw_thread_loop_stop)(main);
            }
            if !g.stream.is_null() {
                (g.api.pw_stream_destroy)(g.stream);
            }
            if !core.is_null() {
                (g.api.pw_core_disconnect)(core);
            }
            if !ctx.is_null() {
                (g.api.pw_context_destroy)(ctx);
            }
            (g.api.pw_thread_loop_destroy)(main);
            out
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn formats_and_pictures() {
            // what we ask for reads back: its first choice, and the size we'd like
            let f = formats();
            let b = unsafe { std::slice::from_raw_parts(f.ptr(), f.0.len() * 8) };
            assert_eq!(settled(b), Some((BGRX, 1920, 1080)));
            assert_eq!(settled(&b[..20]), None);
            // two pixels a row, padded to 12 bytes; the last row may stop short
            let d = [3, 2, 1, 0, 6, 5, 4, 0, 9, 9, 9, 9, 30, 20, 10, 0, 60, 50, 40, 0];
            assert_eq!(picture((BGRX, 2, 2), 12, &d).unwrap().into_raw(), [1, 2, 3, 4, 5, 6, 10, 20, 30, 40, 50, 60]);
            assert_eq!(picture((RGBA, 2, 2), 12, &d).unwrap().into_raw()[..3], [3, 2, 1]);
            assert!(picture((BGRX, 2, 3), 12, &d).is_none(), "not enough rows");
            assert!(picture((2, 2, 2), 12, &d).is_none(), "a kind that wasn't asked for");
        }

        /// Needs a video source: SC_NETMON_NODE=<PipeWire node> cargo test ... one_real_frame -- --ignored
        #[test]
        #[ignore]
        fn one_real_frame() {
            let node = std::env::var("SC_NETMON_NODE").unwrap().parse().unwrap();
            for _ in 0..3 {
                let t = Instant::now();
                let i = one_frame(None, node).unwrap();
                println!("{}x{} in {:.0?}, first pixel {:?}", i.width(), i.height(), t.elapsed(), i.get_pixel(5, 5));
                i.save(std::env::temp_dir().join("star-panel-frame.png")).unwrap();
            }
        }

        /// The portal answers up to where it would ask the user (nothing is shown).
        #[test]
        #[ignore]
        fn the_portal_answers() {
            println!("{}", super::super::portal::reachable().unwrap());
        }
    }
}

// ---------------------------------------------------------------- Windows

/// Nothing on it: what a window that can't be pictured this way gives.
#[cfg_attr(not(windows), allow(dead_code))]
fn blank(i: &RgbImage) -> bool {
    i.pixels().step_by(97).all(|p| p.0.iter().all(|c| *c < 10))
}

#[cfg(windows)]
mod windows_ {
    use std::time::{Duration, Instant};

    use image::RgbImage;
    use windows::core::{factory, Interface, Result as Win};
    use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Foundation::{HMODULE, HWND};
    use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
        D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi as gdi;
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;

    /// The program's largest window that's showing.
    fn window_of(pid: u32) -> Option<windows_sys::Win32::Foundation::HWND> {
        struct Find {
            pid: u32,
            best: Option<(i64, windows_sys::Win32::Foundation::HWND)>,
        }
        unsafe extern "system" fn each(w: windows_sys::Win32::Foundation::HWND, f: isize) -> i32 {
            // SAFETY: f is the Find below, for as long as EnumWindows runs
            let f = unsafe { &mut *(f as *mut Find) };
            let (mut pid, mut r) = (0, RECT { left: 0, top: 0, right: 0, bottom: 0 });
            unsafe {
                wm::GetWindowThreadProcessId(w, &mut pid);
                if pid != f.pid || wm::IsWindowVisible(w) == 0 || wm::GetClientRect(w, &mut r) == 0 {
                    return 1;
                }
            }
            let area = r.right as i64 * r.bottom as i64;
            if area > 0 && f.best.is_none_or(|b| area > b.0) {
                f.best = Some((area, w));
            }
            1
        }
        let mut f = Find { pid, best: None };
        unsafe { wm::EnumWindows(Some(each), &mut f as *mut Find as isize) };
        f.best.map(|b| b.1)
    }

    /// The picture, and how it was taken.
    pub fn picture(pid: u32) -> Result<(RgbImage, &'static str), String> {
        let w = window_of(pid).ok_or("Star Citizen has no window to picture. Is it minimised?")?;
        if unsafe { wm::IsIconic(w) } != 0 {
            return Err("Star Citizen is minimised, so there's nothing to picture.".into());
        }
        match by_capture(w) {
            Ok(Some(i)) if !super::blank(&i) => return Ok((i, "Windows Graphics Capture")),
            Ok(_) => eprintln!("star-panel: window capture gave nothing: trying the screen"),
            Err(e) => eprintln!("star-panel: window capture: {e}: trying the screen"),
        }
        match from_screen(w) {
            Some(i) if !super::blank(&i) => Ok((i, "the screen")),
            _ => Err("Windows gave no picture of the game's window. Set the game to borderless or windowed, or use a screenshot.".into()),
        }
    }

    fn device() -> Win<(ID3D11Device, ID3D11DeviceContext)> {
        let make = |kind| {
            let (mut d, mut c) = (None, None);
            // SAFETY: both are filled in when this succeeds
            unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))? };
            Ok((d.unwrap(), c.unwrap()))
        };
        make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_: windows::core::Error| make(D3D_DRIVER_TYPE_WARP))
    }

    /// One frame of the window alone. None: none came.
    fn by_capture(w: windows_sys::Win32::Foundation::HWND) -> Win<Option<RgbImage>> {
        // SAFETY: plain COM calls; the texture is read while it's mapped, within its own pitch and height
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED); // (already done on this thread is fine)
            if !GraphicsCaptureSession::IsSupported()? {
                return Ok(None);
            }
            let (dev, ctx) = device()?;
            let d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(HWND(w))?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, item.Size()?)?;
            let session = pool.CreateCaptureSession(&item)?;
            // without the pointer, and the yellow border where Windows allows (not on every version)
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            session.StartCapture()?;
            let until = Instant::now() + Duration::from_secs(4);
            let frame = loop {
                if let Ok(f) = pool.TryGetNextFrame() {
                    break Some(f);
                }
                if Instant::now() > until {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            let img = match &frame {
                None => None,
                Some(f) => {
                    let tex: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                    let mut t = D3D11_TEXTURE2D_DESC::default();
                    tex.GetDesc(&mut t);
                    let size = f.ContentSize()?;
                    t.Usage = D3D11_USAGE_STAGING;
                    t.BindFlags = 0;
                    t.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    t.MiscFlags = 0;
                    let mut copy = None;
                    dev.CreateTexture2D(&t, None, Some(&mut copy))?;
                    let copy = copy.unwrap();
                    ctx.CopyResource(&copy, &tex);
                    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                    ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                    let (w, h) = ((size.Width.max(0) as u32).min(t.Width), (size.Height.max(0) as u32).min(t.Height));
                    let all = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * t.Height as usize);
                    let img = bgr(all, m.RowPitch as usize, w, h);
                    ctx.Unmap(&copy, 0);
                    img
                }
            };
            let _ = session.Close();
            let _ = pool.Close();
            Ok(img)
        }
    }

    /// Rows of blue, green, red, unused as a picture.
    fn bgr(d: &[u8], pitch: usize, w: u32, h: u32) -> Option<RgbImage> {
        if w == 0 || h == 0 || pitch < w as usize * 4 || d.len() < pitch * (h as usize - 1) + w as usize * 4 {
            return None;
        }
        let px = (0..h as usize).flat_map(|y| d[y * pitch..y * pitch + w as usize * 4].chunks_exact(4)).flat_map(|p| [p[2], p[1], p[0]]).collect();
        RgbImage::from_raw(w, h, px)
    }

    /// What the screen shows where the window is (with whatever is in front of it).
    fn from_screen(w: windows_sys::Win32::Foundation::HWND) -> Option<RgbImage> {
        let (mut r, mut at) = (RECT { left: 0, top: 0, right: 0, bottom: 0 }, POINT { x: 0, y: 0 });
        // SAFETY: plain GDI calls; the buffer is as large as the header says, and each handle is let go
        unsafe {
            if wm::GetClientRect(w, &mut r) == 0 || gdi::ClientToScreen(w, &mut at) == 0 || r.right <= 0 || r.bottom <= 0 {
                return None;
            }
            let screen = gdi::GetDC(std::ptr::null_mut());
            let mem = gdi::CreateCompatibleDC(screen);
            let bmp = gdi::CreateCompatibleBitmap(screen, r.right, r.bottom);
            let was = gdi::SelectObject(mem, bmp);
            let ok = gdi::BitBlt(mem, 0, 0, r.right, r.bottom, screen, at.x, at.y, gdi::SRCCOPY) != 0;
            gdi::SelectObject(mem, was);
            let mut info: gdi::BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<gdi::BITMAPINFOHEADER>() as u32;
            (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (r.right, -r.bottom); // top row first
            (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
            let mut buf = vec![0u8; r.right as usize * r.bottom as usize * 4];
            let rows = gdi::GetDIBits(mem, bmp, 0, r.bottom as u32, buf.as_mut_ptr().cast(), &mut info, gdi::DIB_RGB_COLORS);
            gdi::DeleteObject(bmp);
            gdi::DeleteDC(mem);
            gdi::ReleaseDC(std::ptr::null_mut(), screen);
            (ok && rows == r.bottom).then(|| bgr(&buf, r.right as usize * 4, r.right as u32, r.bottom as u32)).flatten()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_nothing_is_noticed() {
        let mut i = RgbImage::new(640, 400);
        assert!(blank(&i));
        for p in i.pixels_mut().skip(100_000) {
            *p = image::Rgb([40, 40, 40]);
        }
        assert!(!blank(&i));
    }
}
