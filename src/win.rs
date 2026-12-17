//! Windows versions of the few things that differ from Linux: finding the game process, the
//! game's TCP connections, playing a sound, local time, and the virtual keyboard.
//!
//! Everything here is read-only except the keyboard, which only ever sends the keys you press
//! on the deck (SendInput with scan codes, the same thing a physical keyboard produces).

#![cfg(windows)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_SYNC};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    MOUSEEVENTF_WHEEL, MOUSEINPUT,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

// ---------------------------------------------------------------- game process

/// The running programs: (process id, exe name).
fn processes() -> Vec<(u32, String)> {
    let mut all = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            all.push((e.th32ProcessID, from_wide(&e.szExeFile)));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    all
}

/// A running program by its exe name (any case): its process id and full path.
pub fn find_process(exe: &str) -> Option<(u32, Option<PathBuf>)> {
    let pid = processes().into_iter().find(|(_, n)| n.eq_ignore_ascii_case(exe))?.0;
    Some((pid, process_path(pid)))
}

/// StarCitizen.exe (not the launcher).
pub fn find_game() -> Option<(u32, Option<PathBuf>)> {
    find_process("StarCitizen.exe")
}

pub fn is_game(pid: u32) -> bool {
    processes().iter().any(|(p, n)| *p == pid && n.eq_ignore_ascii_case("StarCitizen.exe"))
}

/// Is a process with this exe name running (any case)?
pub fn process_running(exe: &str) -> bool {
    processes().iter().any(|(_, n)| n.eq_ignore_ascii_case(exe))
}

fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Default LIVE folder when the game isn't running.
pub fn default_live() -> PathBuf {
    PathBuf::from(r"C:\Program Files\Roberts Space Industries\StarCitizen\LIVE")
}

// ---------------------------------------------------------------- TCP connections

/// One TCP socket from the system table: local, remote, state name, owning process.
pub struct TcpRow {
    pub local: (IpAddr, u16),
    pub remote: (IpAddr, u16),
    pub state: &'static str,
    pub listening: bool,
    pub pid: u32,
}

fn state_name(s: u32) -> &'static str {
    match s {
        1 => "CLOSE",
        2 => "LISTEN",
        3 => "SYN_SENT",
        4 => "SYN_RECV",
        5 => "ESTAB",
        6 => "FIN_WAIT1",
        7 => "FIN_WAIT2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        _ => "?",
    }
}

fn port(p: u32) -> u16 {
    u16::from_be(p as u16)
}

/// Raw table bytes from GetExtendedTcpTable for one address family.
fn table(af: u32) -> Vec<u8> {
    unsafe {
        let mut size = 0u32;
        GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, af, TCP_TABLE_OWNER_PID_ALL, 0);
        for _ in 0..3 {
            let mut buf = vec![0u8; size as usize + 4096];
            let mut sz = buf.len() as u32;
            if GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut sz, 0, af, TCP_TABLE_OWNER_PID_ALL, 0) == 0 {
                return buf;
            }
            size = sz;
        }
        Vec::new()
    }
}

/// Every TCP socket on the machine (IPv4 and IPv6), with its owning process.
pub fn tcp_rows() -> Vec<TcpRow> {
    let mut out = Vec::new();
    unsafe {
        let b = table(AF_INET as u32);
        if b.len() >= 4 {
            let n = u32::from_ne_bytes(b[0..4].try_into().unwrap()) as usize;
            let rows = b.as_ptr().add(4) as *const MIB_TCPROW_OWNER_PID;
            for k in 0..n {
                if 4 + (k + 1) * std::mem::size_of::<MIB_TCPROW_OWNER_PID>() > b.len() {
                    break;
                }
                let r = std::ptr::read_unaligned(rows.add(k));
                out.push(TcpRow {
                    local: (IpAddr::V4(Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes())), port(r.dwLocalPort)),
                    remote: (IpAddr::V4(Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes())), port(r.dwRemotePort)),
                    state: state_name(r.dwState),
                    listening: r.dwState == 2,
                    pid: r.dwOwningPid,
                });
            }
        }
        let b = table(AF_INET6 as u32);
        if b.len() >= 4 {
            let n = u32::from_ne_bytes(b[0..4].try_into().unwrap()) as usize;
            let rows = b.as_ptr().add(4) as *const MIB_TCP6ROW_OWNER_PID;
            for k in 0..n {
                if 4 + (k + 1) * std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>() > b.len() {
                    break;
                }
                let r = std::ptr::read_unaligned(rows.add(k));
                let v6 = |a: [u8; 16]| {
                    let ip = Ipv6Addr::from(a);
                    ip.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(ip))
                };
                out.push(TcpRow {
                    local: (v6(r.ucLocalAddr), port(r.dwLocalPort)),
                    remote: (v6(r.ucRemoteAddr), port(r.dwRemotePort)),
                    state: state_name(r.dwState),
                    listening: r.dwState == 2,
                    pid: r.dwOwningPid,
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------- console

/// The program is built without a console (no black window on double-click or from
/// OpenDeck). When started from a terminal, attach to it so --once, --help and errors print.
pub fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

// ---------------------------------------------------------------- sound and time

/// Play a WAV file and wait for it to finish. False if Windows couldn't play it.
pub fn play_wav(path: &std::path::Path) -> bool {
    let w = wide(&path.to_string_lossy());
    unsafe { PlaySoundW(w.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_SYNC) != 0 }
}

/// Local wall-clock time (year, month, day, hour, minute) for a unix time.
pub fn local(secs: u64) -> (i32, u32, u32, u32, u32) {
    let ticks = (secs + 11_644_473_600) * 10_000_000; // 100 ns since 1601
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut loc: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc) == 0 {
            return (1970, 1, 1, 0, 0);
        }
        (loc.wYear as i32, loc.wMonth as u32, loc.wDay as u32, loc.wHour as u32, loc.wMinute as u32)
    }
}

// ---------------------------------------------------------------- keyboard

/// Linux evdev key code -> PC scan code (set 1) and whether it's an "extended" key.
/// Codes 1–88 are the same in both; the extended keys differ.
fn scan(code: u16) -> (u16, bool) {
    match code {
        96 => (0x1C, true),  // keypad enter
        97 => (0x1D, true),  // right ctrl
        98 => (0x35, true),  // keypad /
        100 => (0x38, true), // right alt
        102 => (0x47, true), // home
        103 => (0x48, true), // up
        104 => (0x49, true), // page up
        105 => (0x4B, true), // left
        106 => (0x4D, true), // right
        107 => (0x4F, true), // end
        108 => (0x50, true), // down
        109 => (0x51, true), // page down
        110 => (0x52, true), // insert
        111 => (0x53, true), // delete
        c => (c, false),
    }
}

/// The process the window in front belongs to.
pub fn front_process() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        (pid != 0).then_some(pid)
    }
}

pub struct Keyboard;

impl Keyboard {
    pub fn open() -> std::io::Result<Self> {
        Ok(Keyboard)
    }

    fn key(&mut self, code: u16, down: bool) {
        if let Some(dir) = crate::keys::wheel(code) {
            if down {
                // one notch of the wheel; it has no release
                let mi = MOUSEINPUT { dx: 0, dy: 0, mouseData: (dir * 120) as _, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 };
                let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } };
                unsafe {
                    SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
                }
            }
            return;
        }
        let (sc, ext) = scan(code);
        let mut flags = KEYEVENTF_SCANCODE;
        if ext {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: 0, wScan: sc, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        };
        unsafe {
            SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    /// Hold a combo down (modifiers first, key last) until `release`.
    pub fn press(&mut self, codes: &[u16]) {
        for &c in codes {
            self.key(c, true);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Let go of a combo pressed with `press` (key first, modifiers last).
    pub fn release(&mut self, codes: &[u16]) {
        for &c in codes.iter().rev() {
            self.key(c, false);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scan_codes() {
        assert_eq!(super::scan(22), (22, false)); // U
        assert_eq!(super::scan(100), (0x38, true)); // RAlt
        assert_eq!(super::scan(64), (64, false)); // F6
    }
}

/// The usable part (without the taskbar) of the monitor holding the point `(x, y)`, in
/// physical pixels: left, top, right, bottom.
pub fn work_area(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if mon.is_null() {
            return None;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return None;
        }
        let r = mi.rcWork;
        Some((r.left, r.top, r.right, r.bottom))
    }
}
