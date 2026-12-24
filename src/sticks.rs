//! Your joysticks, throttles and button boxes as they report themselves, and (with LIVE on in the
//! Keybinds page) what you're pressing on them right now. Keyboards and mice are never read.
//!  - Linux: the evdev devices udev marks as joysticks (/dev/input/by-id/*-event-joystick), which
//!    a desktop user can read.
//!  - Windows: the HID devices that are joysticks, gamepads or multi-axis controllers (usage page
//!    1, usage 4 / 5 / 8), read the way DirectInput (and so the game) sees them.
//!
//! Numbering follows the game: button N is the device's Nth button (Linux: button code in order;
//! Windows: HID button usage), axes are X, Y, Z, X turn (rotx), Y turn (roty), twist (rotz), then
//! sliders; the first hat is hat1. A device is matched to the game's joystick number by its USB
//! vendor and product id (in the device id actionmaps.xml keeps with each name), else by name.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(target_os = "linux")]
use std::time::Instant;

/// One device as it reports itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub name: String,
    pub path: String,
    /// USB vendor and product id (0 when unknown)
    pub vid: u16,
    pub pid: u16,
    /// button codes in order: button 1 is the first
    pub buttons: Vec<u16>,
    /// (abs code, min, max) of the axes, hats left out
    pub axes: Vec<(u16, i32, i32)>,
    /// how many hats (pairs of HAT0X / HAT0Y ...)
    pub hats: usize,
    /// the game sees the axes renamed in order (X, Y, Z, X turn, Y turn, twist, sliders): Wine
    /// does that for a device whose raw HID node it can't open (Linux)
    pub in_order: bool,
}

impl Device {
    /// The game's name for each axis, in `axes` order.
    pub fn axis_names(&self) -> Vec<String> {
        if self.in_order {
            const ORDER: [&str; 6] = ["x", "y", "z", "rotx", "roty", "rotz"];
            return (0..self.axes.len()).map(|k| ORDER.get(k).map(|s| s.to_string()).unwrap_or_else(|| format!("slider{}", k - 5))).collect();
        }
        self.axes.iter().map(|a| axis_name(a.0, &self.axes)).collect()
    }
}

/// The game's name for an axis code ("x", "rotz", "slider1"), counting sliders in order.
pub fn axis_name(code: u16, axes: &[(u16, i32, i32)]) -> String {
    match code {
        0 => "x".into(),
        1 => "y".into(),
        2 => "z".into(),
        3 => "rotx".into(),
        4 => "roty".into(),
        5 => "rotz".into(),
        _ => {
            let n = axes.iter().filter(|a| a.0 > 5 && a.0 <= code).count();
            format!("slider{}", n.max(1))
        }
    }
}

const ABS_HAT0X: u16 = 0x10;
const ABS_HAT3Y: u16 = 0x17;

/// Does a device's name stand for the game's name of a joystick? The game lists it without the
/// maker's prefix ("R-VPC WarBRD Base" for "VIRPIL Controls CONF_A01 R-VPC WarBRD Base").
pub fn same_device(evdev: &str, game: &str) -> bool {
    let (e, g) = (evdev.trim().to_lowercase(), game.trim().to_lowercase());
    !e.is_empty() && !g.is_empty() && (e == g || e.ends_with(&format!(" {g}")) || g.ends_with(&format!(" {e}")))
}

/// The USB (vendor, product) in the device id actionmaps.xml keeps with a joystick's name:
/// "{40D53344-0000-0000-0000-504944564944}" is product 40D5, vendor 3344 (DirectInput's "PIDVID").
pub fn game_ids(guid: &str) -> Option<(u16, u16)> {
    let g = guid.trim().trim_start_matches('{');
    if !g.to_uppercase().ends_with("504944564944}") && !g.to_uppercase().ends_with("504944564944") {
        return None;
    }
    let pid = u16::from_str_radix(g.get(0..4)?, 16).ok()?;
    let vid = u16::from_str_radix(g.get(4..8)?, 16).ok()?;
    Some((vid, pid))
}

/// Is this plugged-in device the game's joystick with that name and id? By USB ids when both are
/// known (names can differ between systems), else by name.
pub fn is_game_device(d: &Device, game_name: &str, game_id: Option<(u16, u16)>) -> bool {
    match game_id {
        Some(id) if d.vid != 0 => id == (d.vid, d.pid),
        _ => same_device(&d.name, game_name),
    }
}

/// What's held right now, per device (by path).
#[derive(Clone, Debug, Default)]
pub struct State {
    pub pressed: Vec<bool>,
    /// axis values 0..1 (in Device::axes order)
    pub axes: Vec<f32>,
    /// per hat: (x, y) in -1..1
    pub hats: Vec<(i32, i32)>,
}

/// The last button or hat press: (device path, the game's input name "button15" / "hat1_up").
#[derive(Clone, Debug)]
pub struct Press {
    pub path: String,
    pub input: String,
}

#[derive(Default)]
pub struct Live {
    pub devices: Vec<Device>,
    pub state: std::collections::HashMap<String, State>,
    pub last: Option<Press>,
    /// a press nobody has looked at yet (the page follows it once)
    pub fresh: bool,
}

fn live() -> &'static Arc<Mutex<Live>> {
    static L: OnceLock<Arc<Mutex<Live>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

fn running() -> &'static AtomicBool {
    static R: AtomicBool = AtomicBool::new(false);
    &R
}

/// Is live input available on this system?
pub const SUPPORTED: bool = cfg!(any(target_os = "linux", windows));

/// Read what's pressed (while on). Turning it off stops the reader.
pub fn set_live(on: bool) {
    if on && !running().swap(true, Ordering::SeqCst) {
        #[cfg(target_os = "linux")]
        std::thread::spawn(linux::reader);
        #[cfg(windows)]
        std::thread::spawn(win::reader);
    } else if !on {
        running().store(false, Ordering::SeqCst);
    }
}

pub fn is_live() -> bool {
    running().load(Ordering::SeqCst)
}

/// A copy of what's held and the last press.
pub fn snapshot() -> (Vec<Device>, std::collections::HashMap<String, State>, Option<Press>, bool) {
    let mut l = live().lock().unwrap();
    let fresh = std::mem::take(&mut l.fresh);
    (l.devices.clone(), l.state.clone(), l.last.clone(), fresh)
}

/// The same without taking the "fresh" mark (for drawing).
pub fn snapshot_peek() -> (Vec<Device>, std::collections::HashMap<String, State>, Option<Press>) {
    let l = live().lock().unwrap();
    (l.devices.clone(), l.state.clone(), l.last.clone())
}

/// The devices plugged in (no reading of what's pressed; cheap enough to call every few seconds).
pub fn devices() -> Vec<Device> {
    #[cfg(target_os = "linux")]
    return linux::scan();
    #[cfg(windows)]
    return win::scan();
    #[cfg(not(any(target_os = "linux", windows)))]
    Vec::new()
}

/// A press in the game's words: "button15", "hat1_up"; None for a release.
fn press_name(dev: &Device, code: u16, value: i32, kind: u16) -> Option<String> {
    match kind {
        1 if value == 1 => dev.buttons.iter().position(|&c| c == code).map(|k| format!("button{}", k + 1)),
        3 if (ABS_HAT0X..=ABS_HAT3Y).contains(&code) && value != 0 => {
            let hat = (code - ABS_HAT0X) / 2 + 1;
            let dir = match ((code - ABS_HAT0X) % 2, value.signum()) {
                (0, -1) => "left",
                (0, _) => "right",
                (_, -1) => "up",
                _ => "down",
            };
            Some(format!("hat{hat}_{dir}"))
        }
        _ => None,
    }
}

/// A HID hat switch value as (x, y) in -1..1: 0 is up, then clockwise in eighths; anything outside
/// 0..=7 (after the logical minimum) is centred.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn hat_xy(value: i32, min: i32) -> (i32, i32) {
    match value - min {
        0 => (0, -1),
        1 => (1, -1),
        2 => (1, 0),
        3 => (1, 1),
        4 => (0, 1),
        5 => (-1, 1),
        6 => (-1, 0),
        7 => (-1, -1),
        _ => (0, 0),
    }
}

/// Take one event into the state; true if it was a press.
fn apply(l: &mut Live, path: &str, kind: u16, code: u16, value: i32) -> bool {
    let Some(dev) = l.devices.iter().find(|d| d.path == path).cloned() else { return false };
    let st = l.state.entry(path.to_string()).or_insert_with(|| State {
        pressed: vec![false; dev.buttons.len()],
        axes: vec![0.5; dev.axes.len()],
        hats: vec![(0, 0); dev.hats],
    });
    match kind {
        1 => {
            if let Some(k) = dev.buttons.iter().position(|&c| c == code) {
                st.pressed[k] = value != 0;
            }
        }
        3 if (ABS_HAT0X..=ABS_HAT3Y).contains(&code) => {
            let h = ((code - ABS_HAT0X) / 2) as usize;
            if let Some(hat) = st.hats.get_mut(h) {
                if (code - ABS_HAT0X) % 2 == 0 {
                    hat.0 = value.signum();
                } else {
                    hat.1 = value.signum();
                }
            }
        }
        3 => {
            if let Some(k) = dev.axes.iter().position(|a| a.0 == code) {
                let (_, lo, hi) = dev.axes[k];
                st.axes[k] = if hi > lo { ((value - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0) } else { 0.5 };
            }
        }
        _ => {}
    }
    if let Some(input) = press_name(&dev, code, value, kind) {
        l.last = Some(Press { path: path.to_string(), input });
        l.fresh = true;
        return true;
    }
    false
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;

    const fn ioc(dir: u64, nr: u64, size: u64) -> u64 {
        (dir << 30) | (size << 16) | ((b'E' as u64) << 8) | nr
    }

    fn bits(fd: i32, ev: u64, bytes: usize) -> Vec<u16> {
        let mut b = vec![0u8; bytes];
        let r = unsafe { libc::ioctl(fd, ioc(2, 0x20 + ev, bytes as u64) as _, b.as_mut_ptr()) };
        if r < 0 {
            return Vec::new();
        }
        (0..bytes * 8).filter(|i| b[i / 8] >> (i % 8) & 1 == 1).map(|i| i as u16).collect()
    }

    fn open(path: &str) -> Option<std::fs::File> {
        std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()
    }

    fn describe(path: &str) -> Option<Device> {
        let f = open(path)?;
        let fd = f.as_raw_fd();
        let mut name = [0u8; 256];
        unsafe { libc::ioctl(fd, ioc(2, 0x06, 256) as _, name.as_mut_ptr()) };
        let name = String::from_utf8_lossy(name.split(|&c| c == 0).next().unwrap_or(&[])).trim().to_string();
        // joystick buttons (BTN_JOYSTICK..BTN_DEAD, BTN_TRIGGER_HAPPY*) and gamepad ones (BTN_SOUTH..)
        let buttons: Vec<u16> = bits(fd, 1, 96).into_iter().filter(|&c| (0x120..=0x13f).contains(&c) || (0x2c0..=0x2e7).contains(&c) || (0x130..=0x13e).contains(&c)).collect();
        let mut axes = Vec::new();
        let mut hats = 0;
        for code in bits(fd, 3, 8) {
            if (ABS_HAT0X..=ABS_HAT3Y).contains(&code) {
                if (code - ABS_HAT0X) % 2 == 0 {
                    hats += 1;
                }
                continue;
            }
            if code > 0x0a {
                continue; // pressure, distance, tilt...: not a stick axis
            }
            let mut info = [0i32; 6]; // value, min, max, fuzz, flat, resolution
            let r = unsafe { libc::ioctl(fd, ioc(2, 0x40 + code as u64, 24) as _, info.as_mut_ptr()) };
            if r >= 0 {
                axes.push((code, info[1], info[2]));
            }
        }
        // struct input_id: bustype, vendor, product, version
        let mut id = [0u16; 4];
        unsafe { libc::ioctl(fd, ioc(2, 0x02, 8) as _, id.as_mut_ptr()) };
        let in_order = !raw_hid_readable(path);
        (!buttons.is_empty() || !axes.is_empty()).then_some(Device { name, path: path.to_string(), vid: id[1], pid: id[2], buttons, axes, hats, in_order })
    }

    /// Can this event device's raw HID node (/dev/hidrawN, found through sysfs) be opened? Wine reads
    /// the device's own HID description through it; when it can't, Wine builds one from the
    /// joystick's axes in order, and the game sees them renamed X, Y, Z ...
    fn raw_hid_readable(event_path: &str) -> bool {
        let Some(ev) = std::path::Path::new(event_path).file_name() else { return true };
        let hid = std::path::Path::new("/sys/class/input").join(ev).join("device/device/hidraw");
        let Some(node) = std::fs::read_dir(hid).ok().and_then(|mut d| d.next()).and_then(|e| e.ok()).map(|e| e.file_name()) else {
            return true; // not a HID device: nothing to rename
        };
        std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(std::path::Path::new("/dev").join(node)).is_ok()
    }

    pub fn scan() -> Vec<Device> {
        let Ok(rd) = std::fs::read_dir("/dev/input/by-id") else { return Vec::new() };
        let mut v: Vec<Device> = rd
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with("-event-joystick"))
            .filter_map(|e| std::fs::canonicalize(e.path()).ok())
            .filter_map(|p| describe(&p.to_string_lossy()))
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v.dedup_by(|a, b| a.path == b.path);
        v
    }

    /// Read every device until LIVE is turned off; plugged / unplugged devices are picked up.
    pub fn reader() {
        let mut files: Vec<(String, std::fs::File)> = Vec::new();
        let mut scanned: Option<Instant> = None;
        let mut buf = [0u8; 24 * 64];
        while running().load(Ordering::SeqCst) {
            if scanned.is_none_or(|t| t.elapsed().as_secs() >= 3) {
                scanned = Some(Instant::now());
                let devs = scan();
                files.retain(|(p, _)| devs.iter().any(|d| &d.path == p));
                for d in &devs {
                    if !files.iter().any(|(p, _)| p == &d.path) {
                        if let Some(f) = open(&d.path) {
                            files.push((d.path.clone(), f));
                        }
                    }
                }
                let mut l = live().lock().unwrap();
                l.state.retain(|p, _| devs.iter().any(|d| &d.path == p));
                l.devices = devs;
            }
            if files.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(300));
                continue;
            }
            let mut fds: Vec<libc::pollfd> = files.iter().map(|(_, f)| libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, 200) };
            if n <= 0 {
                continue;
            }
            let mut gone = Vec::new();
            for (k, p) in fds.iter().enumerate() {
                if p.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
                    gone.push(k);
                    continue;
                }
                if p.revents & libc::POLLIN == 0 {
                    continue;
                }
                let got = unsafe { libc::read(p.fd, buf.as_mut_ptr() as *mut _, buf.len()) };
                if got <= 0 {
                    continue;
                }
                let path = files[k].0.clone();
                let mut l = live().lock().unwrap();
                // struct input_event: timeval (16), type u16, code u16, value i32
                for e in buf[..got as usize].chunks_exact(24) {
                    let kind = u16::from_ne_bytes([e[16], e[17]]);
                    let code = u16::from_ne_bytes([e[18], e[19]]);
                    let value = i32::from_ne_bytes([e[20], e[21], e[22], e[23]]);
                    if kind == 1 || kind == 3 {
                        apply(&mut l, &path, kind, code, value);
                    }
                }
            }
            for k in gone.into_iter().rev() {
                files.remove(k);
            }
        }
        let mut l = live().lock().unwrap();
        l.state.clear();
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

    /// A HID device open for its descriptions, and how to read its reports.
    struct Hid {
        dev: Device,
        pp: PHIDP_PREPARSED_DATA,
        report_len: usize,
        /// (usage, Device axis code, logical min, bit size)
        axes: Vec<(u16, u16, i32, u16)>,
        /// (usage, logical min) of each hat switch
        hats: Vec<(u16, i32)>,
    }

    impl Drop for Hid {
        fn drop(&mut self) {
            unsafe { HidD_FreePreparsedData(self.pp) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open(path: &str, access: u32, flags: u32) -> Option<HANDLE> {
        let h = unsafe { CreateFileW(wide(path).as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, flags, std::ptr::null_mut()) };
        (h != INVALID_HANDLE_VALUE).then_some(h)
    }

    /// The device paths of every HID interface present.
    fn paths() -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let mut guid = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let set = SetupDiGetClassDevsW(&guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if set == INVALID_HANDLE_VALUE as HDEVINFO {
                return out;
            }
            for i in 0.. {
                let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
                data.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
                if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, i, &mut data) == 0 {
                    break;
                }
                let mut need = 0u32;
                SetupDiGetDeviceInterfaceDetailW(set, &data, std::ptr::null_mut(), 0, &mut need, std::ptr::null_mut());
                if need < 8 {
                    continue;
                }
                // u32-aligned buffer: cbSize, then the path as UTF-16 up to a 0
                let mut buf = vec![0u32; need as usize / 4 + 1];
                let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(set, &data, detail, need, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                    continue;
                }
                let p = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
                let len = (0..(need as usize / 2)).take_while(|&k| *p.add(k) != 0).count();
                out.push(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        out
    }

    fn describe(path: &str) -> Option<Hid> {
        let h = open(path, 0, 0)?;
        let hid = unsafe { describe_open(path, h) };
        unsafe { CloseHandle(h) };
        hid
    }

    unsafe fn describe_open(path: &str, h: HANDLE) -> Option<Hid> {
        let mut pp: PHIDP_PREPARSED_DATA = 0;
        if HidD_GetPreparsedData(h, &mut pp) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        // joysticks, gamepads and multi-axis controllers only (never keyboards or mice)
        if HidP_GetCaps(pp, &mut caps) != HIDP_STATUS_SUCCESS || caps.UsagePage != 1 || ![4, 5, 8].contains(&caps.Usage) {
            HidD_FreePreparsedData(pp);
            return None;
        }
        let mut attrs: HIDD_ATTRIBUTES = std::mem::zeroed();
        attrs.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
        HidD_GetAttributes(h, &mut attrs);
        let mut name = [0u16; 128];
        HidD_GetProductString(h, name.as_mut_ptr() as *mut _, (name.len() * 2) as u32);
        let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let name = String::from_utf16_lossy(&name[..n]).trim().to_string();
        // buttons: the usages on the button page, in order
        let mut buttons = Vec::new();
        let mut nb = caps.NumberInputButtonCaps;
        if nb > 0 {
            let mut bc: Vec<HIDP_BUTTON_CAPS> = vec![std::mem::zeroed(); nb as usize];
            if HidP_GetButtonCaps(HidP_Input, bc.as_mut_ptr(), &mut nb, pp) == HIDP_STATUS_SUCCESS {
                for c in &bc[..nb as usize] {
                    if c.UsagePage != 9 {
                        continue;
                    }
                    if c.IsRange != 0 {
                        buttons.extend(c.Anonymous.Range.UsageMin..=c.Anonymous.Range.UsageMax);
                    } else {
                        buttons.push(c.Anonymous.NotRange.Usage);
                    }
                }
            }
        }
        buttons.sort();
        buttons.dedup();
        // axes and hats on the generic desktop page
        let (mut axes, mut dev_axes, mut hats) = (Vec::new(), Vec::new(), Vec::new());
        let mut nv = caps.NumberInputValueCaps;
        if nv > 0 {
            let mut vc: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); nv as usize];
            if HidP_GetValueCaps(HidP_Input, vc.as_mut_ptr(), &mut nv, pp) == HIDP_STATUS_SUCCESS {
                let mut sliders = 0u16;
                for c in &vc[..nv as usize] {
                    if c.UsagePage != 1 {
                        continue;
                    }
                    let usage = if c.IsRange != 0 { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
                    let code = match usage {
                        0x30..=0x35 => usage - 0x30, // X Y Z Rx Ry Rz
                        0x36 | 0x37 => {
                            sliders += 1; // slider, dial
                            5 + sliders
                        }
                        0x39 => {
                            hats.push((usage, c.LogicalMin));
                            continue;
                        }
                        _ => continue,
                    };
                    if !axes.iter().any(|a: &(u16, u16, i32, u16)| a.0 == usage) {
                        axes.push((usage, code, c.LogicalMin, c.BitSize));
                        dev_axes.push((code, c.LogicalMin, c.LogicalMax));
                    }
                }
            }
        }
        if buttons.is_empty() && dev_axes.is_empty() {
            HidD_FreePreparsedData(pp);
            return None;
        }
        let dev = Device { name, path: path.to_string(), vid: attrs.VendorID, pid: attrs.ProductID, buttons, axes: dev_axes, hats: hats.len(), in_order: false };
        Some(Hid { dev, pp, report_len: caps.InputReportByteLength as usize, axes, hats })
    }

    pub fn scan() -> Vec<Device> {
        let mut v: Vec<Device> = paths().iter().filter_map(|p| describe(p)).map(|h| h.dev.clone()).collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// A raw value as signed when the logical range goes below zero.
    fn signed(raw: u32, min: i32, bits: u16) -> i32 {
        if min < 0 && bits > 0 && bits < 32 && raw & (1 << (bits - 1)) != 0 {
            (raw as i64 - (1i64 << bits)) as i32
        } else {
            raw as i32
        }
    }

    /// Read one device's reports until LIVE is off or it's unplugged.
    fn read_device(path: String) {
        let Some(hid) = describe(&path) else { return };
        let Some(h) = open(&path, GENERIC_READ, FILE_FLAG_OVERLAPPED) else { return };
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        let mut buf = vec![0u8; hid.report_len.max(1)];
        let mut held: Vec<u16> = Vec::new();
        let mut usages = vec![0u16; hid.dev.buttons.len().max(1)];
        'reports: while running().load(Ordering::SeqCst) {
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = event;
            let mut got = 0u32;
            let ok = unsafe { ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut got, &mut ov) };
            if ok == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
                break; // unplugged
            }
            // wait in short steps so turning LIVE off is noticed
            loop {
                match unsafe { WaitForSingleObject(event, 200) } {
                    0 => break,
                    _ if !running().load(Ordering::SeqCst) => {
                        unsafe {
                            CancelIo(h);
                            GetOverlappedResult(h, &ov, &mut got, 1);
                        }
                        break 'reports;
                    }
                    _ => {}
                }
            }
            if unsafe { GetOverlappedResult(h, &ov, &mut got, 0) } == 0 || got == 0 {
                break;
            }
            let report = &mut buf[..got as usize];
            let mut l = live().lock().unwrap();
            // buttons: the usages held in this report against the last
            let mut n = usages.len() as u32;
            let now: Vec<u16> = if unsafe { HidP_GetUsages(HidP_Input, 9, 0, usages.as_mut_ptr(), &mut n, hid.pp, report.as_mut_ptr(), report.len() as u32) } == HIDP_STATUS_SUCCESS {
                usages[..n as usize].to_vec()
            } else {
                held.clone()
            };
            for u in now.iter().filter(|u| !held.contains(u)) {
                apply(&mut l, &path, 1, *u, 1);
            }
            for u in held.iter().filter(|u| !now.contains(u)) {
                apply(&mut l, &path, 1, *u, 0);
            }
            held = now;
            for &(usage, code, min, bits) in &hid.axes {
                let mut raw = 0u32;
                if unsafe { HidP_GetUsageValue(HidP_Input, 1, 0, usage, &mut raw, hid.pp, report.as_ptr(), report.len() as u32) } == HIDP_STATUS_SUCCESS {
                    apply(&mut l, &path, 3, code, signed(raw, min, bits));
                }
            }
            for (k, &(usage, min)) in hid.hats.iter().enumerate() {
                let mut raw = 0u32;
                if unsafe { HidP_GetUsageValue(HidP_Input, 1, 0, usage, &mut raw, hid.pp, report.as_ptr(), report.len() as u32) } == HIDP_STATUS_SUCCESS {
                    let (x, y) = hat_xy(raw as i32, min);
                    let base = ABS_HAT0X + 2 * k as u16;
                    apply(&mut l, &path, 3, base, x);
                    apply(&mut l, &path, 3, base + 1, y);
                }
            }
        }
        unsafe {
            CloseHandle(event);
            CloseHandle(h);
        }
    }

    /// Read every device until LIVE is turned off; plugged / unplugged devices are picked up.
    pub fn reader() {
        let mut reading: Vec<(String, std::thread::JoinHandle<()>)> = Vec::new();
        while running().load(Ordering::SeqCst) {
            let devs = scan();
            reading.retain(|(_, t)| !t.is_finished());
            for d in &devs {
                if !reading.iter().any(|(p, _)| p == &d.path) {
                    let path = d.path.clone();
                    reading.push((d.path.clone(), std::thread::spawn(move || read_device(path))));
                }
            }
            {
                let mut l = live().lock().unwrap();
                l.state.retain(|p, _| devs.iter().any(|d| &d.path == p));
                l.devices = devs;
            }
            for _ in 0..15 {
                if !running().load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        for (_, t) in reading {
            let _ = t.join();
        }
        live().lock().unwrap().state.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stick() -> Device {
        // like a VIRPIL base: BTN_TRIGGER.. (16) then BTN_TRIGGER_HAPPY1.. (15), X Y RX RY RZ THROTTLE
        let mut buttons: Vec<u16> = (0x120..0x130).collect();
        buttons.extend(0x2c0..0x2cf);
        Device {
            name: "VIRPIL Controls CONF_A01 R-VPC WarBRD Base".into(),
            path: "/dev/input/event10".into(),
            buttons,
            axes: vec![(0, 0, 4095), (1, 0, 4095), (3, 0, 4095), (4, 0, 4095), (5, 0, 4095), (6, 0, 4095)],
            hats: 1,
            ..Default::default()
        }
    }

    #[test]
    fn usb_ids_from_the_games_device_id() {
        assert_eq!(game_ids("{40D53344-0000-0000-0000-504944564944}"), Some((0x3344, 0x40d5)));
        assert_eq!(game_ids("{6F1D2B61-D5A0-11CF-BFC7-444553540000}"), None, "a keyboard's id isn't PIDVID");
        let d = Device { name: "Some other name".into(), vid: 0x3344, pid: 0x40d5, ..Default::default() };
        assert!(is_game_device(&d, "R-VPC WarBRD Base", Some((0x3344, 0x40d5))), "the ids decide");
        assert!(!is_game_device(&d, "R-VPC WarBRD Base", Some((0x3344, 0x83eb))));
        let no_ids = Device { name: "VIRPIL Controls CONF_A01 R-VPC WarBRD Base".into(), ..Default::default() };
        assert!(is_game_device(&no_ids, "R-VPC WarBRD Base", Some((0x3344, 0x40d5))), "no ids known: by name");
    }

    #[test]
    fn hats_go_clockwise_from_up() {
        assert_eq!(hat_xy(0, 0), (0, -1));
        assert_eq!(hat_xy(2, 0), (1, 0));
        assert_eq!(hat_xy(5, 0), (-1, 1));
        assert_eq!(hat_xy(8, 0), (0, 0), "outside the range: centred");
        assert_eq!(hat_xy(1, 1), (0, -1), "after the logical minimum");
    }

    #[test]
    fn devices_match_the_games_names() {
        assert!(same_device("VIRPIL Controls CONF_A01 R-VPC WarBRD Base", "R-VPC WarBRD Base"));
        assert!(!same_device("VIRPIL Controls CONF_A01 L-VPC WarBRD-D Base", "R-VPC WarBRD Base"));
        assert!(same_device("Vitaly [mega_mozg] Naidentsev Button Box", "Vitaly [mega_mozg] Naidentsev Button Box"));
        assert!(!same_device("Vitaly [mega_mozg] Naidentsev MMJoy3", "Vitaly [mega_mozg] Naidentsev Button Box"));
    }

    #[test]
    fn buttons_count_in_code_order_and_hats_have_directions() {
        let d = stick();
        assert_eq!(press_name(&d, 0x120, 1, 1).as_deref(), Some("button1"));
        assert_eq!(press_name(&d, 0x12e, 1, 1).as_deref(), Some("button15"));
        assert_eq!(press_name(&d, 0x2c0, 1, 1).as_deref(), Some("button17"), "after the 16 joystick buttons");
        assert_eq!(press_name(&d, 0x2ce, 1, 1).as_deref(), Some("button31"));
        assert_eq!(press_name(&d, 0x12e, 0, 1), None, "a release isn't a press");
        assert_eq!(press_name(&d, 0x11, -1, 3).as_deref(), Some("hat1_up"));
        assert_eq!(press_name(&d, 0x10, 1, 3).as_deref(), Some("hat1_right"));
        assert_eq!(press_name(&d, 0x10, 0, 3), None);
    }

    #[test]
    fn axes_take_the_games_names() {
        let d = stick();
        let names: Vec<String> = d.axis_names();
        assert_eq!(names, ["x", "y", "rotx", "roty", "rotz", "slider1"]);
        // the Button Box (Z, Rz, throttle) where Wine can't open its raw HID node: X, Y, Z in order
        let bb = Device { axes: vec![(2, 0, 1023), (5, 0, 1023), (6, 0, 1023)], in_order: true, ..Default::default() };
        assert_eq!(bb.axis_names(), ["x", "y", "z"]);
        let many = Device { axes: (0..8).map(|c| (c, 0, 1)).collect(), in_order: true, ..Default::default() };
        assert_eq!(many.axis_names()[6..], ["slider1", "slider2"]);
    }

    #[test]
    fn events_update_what_is_held() {
        let d = stick();
        let mut l = Live { devices: vec![d.clone()], ..Default::default() };
        assert!(apply(&mut l, &d.path, 1, 0x12e, 1));
        assert!(l.state[&d.path].pressed[14]);
        assert_eq!(l.last.as_ref().map(|p| p.input.as_str()), Some("button15"));
        assert!(!apply(&mut l, &d.path, 1, 0x12e, 0));
        assert!(!l.state[&d.path].pressed[14]);
        apply(&mut l, &d.path, 3, 5, 4095);
        assert_eq!(l.state[&d.path].axes[4], 1.0);
        assert!(!apply(&mut l, "/dev/input/event99", 1, 0x120, 1), "an unknown device is ignored");
    }
}

#[cfg(test)]
mod on_this_pc {
    /// cargo test sticks::on_this_pc -- --ignored --nocapture: the devices plugged in here
    #[test]
    #[ignore]
    fn list() {
        for d in super::devices() {
            let axes: Vec<String> = d.axis_names();
            println!("{} | {} | {} buttons | axes {:?} | {} hats", d.name, d.path, d.buttons.len(), axes, d.hats);
        }
    }
}
