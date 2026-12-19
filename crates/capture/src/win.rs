//! Monitors, windows and processes, for the "Capture target" menu, the
//! "Select window..." button and application audio.

use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetCursorPos, GetWindowTextW, IsWindow, WindowFromPoint};
use windows::core::BOOL;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// `\\.\DISPLAY1`, the id saved in the config.
    pub name: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub handle: isize,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
        if unsafe { GetMonitorInfoW(m, &mut info.monitorInfo) }.as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
            out.push(Monitor {
                name: String::from_utf16_lossy(&info.szDevice[..len]),
                left: r.left,
                top: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                handle: m.0 as isize,
                primary: info.monitorInfo.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
            });
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// The monitor a window is mostly on.
pub fn monitor_of(hwnd: isize) -> isize {
    unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST) }.0 as isize
}

pub fn window_exists(hwnd: isize) -> bool {
    unsafe { IsWindow(Some(HWND(hwnd as _))) }.as_bool()
}

pub fn window_title(hwnd: isize) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(HWND(hwnd as _), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Waits for the next left click anywhere and returns the top-level window
/// under it, `None` on Escape or after 30 s. Blocks: call off the UI thread.
// shortcut: no crosshair cursor while picking (the X11 version grabs the
// pointer with one); would need a full-screen transparent picker window.
pub fn pick_window() -> Option<(isize, String)> {
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
    // Let go of the click that pressed "Select window..." first.
    while down(VK_LBUTTON.0 as i32) {
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..3000 {
        if down(VK_ESCAPE.0 as i32) {
            return None;
        }
        if down(VK_LBUTTON.0 as i32) {
            let mut p = POINT::default();
            unsafe { GetCursorPos(&mut p).ok()? };
            let w = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
            if w.0.is_null() {
                return None;
            }
            let h = w.0 as isize;
            return Some((h, window_title(h)));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// "Discord.exe" for a process id.
pub fn process_name(pid: u32) -> Option<String> {
    let path = process_path(pid)?;
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// A process's executable.
pub fn process_path(pid: u32) -> Option<std::path::PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]).into())
    }
}

/// The window the user is in: the foreground window, or, when that's ours
/// (the overlay UI), the next visible top-level window under it.
pub fn focused_window() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsWindowVisible};
    let me = std::process::id();
    let mut h = unsafe { GetForegroundWindow() };
    for _ in 0..64 {
        if h.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let shell = matches!(window_class(h.0 as isize).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd");
        if pid != me && !shell && unsafe { IsWindowVisible(h) }.as_bool() && is_app_window(h.0 as isize) {
            return Some(h.0 as isize);
        }
        h = unsafe { GetWindow(h, GW_HWNDNEXT) }.unwrap_or_default();
    }
    None
}

/// A window a person uses: not a helper that's technically visible (tool
/// windows, ones that never take focus, cloaked, untitled or tiny ones,
/// like Parsec's "ParsecMinFrameRate" window).
fn is_app_window(hwnd: isize) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};
    let h = HWND(hwnd as _);
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) != 0 {
        return false;
    }
    let mut cloaked = 0u32;
    if unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4) }.is_ok() && cloaked != 0 {
        return false;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(h, &mut r) }.is_err() || r.right - r.left < 200 || r.bottom - r.top < 150 {
        return false;
    }
    !window_title(hwnd).trim().is_empty()
}

fn window_class(hwnd: isize) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(HWND(hwnd as _), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The monitor the user is on (the focused window's, else the cursor's).
pub fn focused_monitor() -> isize {
    if let Some(w) = focused_window() {
        return monitor_of(w);
    }
    use windows::Win32::Graphics::Gdi::MonitorFromPoint;
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST).0 as isize
    }
}

/// A running game, as GSR tells games apart on Windows terms: the focused
/// window covers its whole monitor (exclusive or borderless fullscreen).
/// Returns the window and a name for files ("Geometry Dash").
pub fn focused_game() -> Option<(isize, String)> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let h = focused_window()?;
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(h as _), &mut r).ok()? };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(HMONITOR(monitor_of(h) as _), &mut info) }.as_bool() {
        return None;
    }
    let m = info.rcMonitor;
    let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
    // Full-screen browsers and video players aren't games.
    const NOT_GAMES: &[&str] = &["brave.exe", "chrome.exe", "msedge.exe", "firefox.exe", "opera.exe", "vivaldi.exe", "vlc.exe", "mpv.exe", "mpc-hc64.exe", "mpc-be64.exe", "potplayermini64.exe", "explorer.exe", "applicationframehost.exe", "photos.exe", "powerpnt.exe"];
    let exe = {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(HWND(h as _), Some(&mut pid)) };
        process_name(pid).unwrap_or_default().to_ascii_lowercase()
    };
    (covers && !NOT_GAMES.contains(&exe.as_str())).then(|| (h, application_name(h)))
}

/// A name for files from a window: its title, else its program's name.
pub fn application_name(hwnd: isize) -> String {
    let title = window_title(hwnd);
    let name = if title.trim().is_empty() {
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(HWND(hwnd as _), Some(&mut pid)) };
        process_name(pid).map(|e| e.trim_end_matches(".exe").to_string()).unwrap_or_default()
    } else {
        title
    };
    to_filename(&name)
}

/// Strips characters Windows forbids in file names and limits the length.
pub fn to_filename(name: &str) -> String {
    let clean: String = name.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    clean.chars().take(80).collect::<String>().trim_end_matches(['.', ' ']).to_string()
}

/// AC power (or no battery). GSR's "only if a power supply is connected".
pub fn power_connected() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).is_err() || s.ACLineStatus != 0 }
}

/// Puts a file on the clipboard (CF_HDROP), as Explorer's Copy does, so it
/// pastes into chats and folders.
pub fn copy_file_to_clipboard(path: &std::path::Path) -> bool {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_HDROP: u32 = 15;
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).collect();
    // DROPFILES: pFiles (offset of the list), pt, fNC, fWide.
    let header: [u32; 5] = [20, 0, 0, 0, 1];
    let size = 20 + wide.len() * 2;
    unsafe {
        let Ok(mem): Result<HGLOBAL, _> = GlobalAlloc(GMEM_MOVEABLE, size) else { return false };
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(header.as_ptr() as *const u8, p, 20);
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, p.add(20), wide.len() * 2);
        let _ = GlobalUnlock(mem);
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_HDROP, Some(HANDLE(mem.0))).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_primary_monitor_and_our_own_process() {
        let m = monitors();
        assert!(m.iter().filter(|m| m.primary).count() <= 1);
        assert!(m.iter().all(|m| m.name.starts_with(r"\\.\") && m.width > 0));
        assert_eq!(to_filename("Half-Life 2: <Episode/One>?"), "Half-Life 2 Episode One");
        let me = process_name(std::process::id()).unwrap();
        assert!(me.ends_with(".exe"), "{me}");
    }
}

/// Windows' build number (19045 is Windows 10 22H2; 22000 and up, 11).
pub fn windows_build() -> u32 {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let mut buf = [0u16; 32];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, windows::core::w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), windows::core::w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut len))
    };
    if ok.is_err() {
        return 0;
    }
    String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]).trim().parse().unwrap_or(0)
}

/// Whether monitors are captured with Desktop Duplication: on Windows 10
/// (Windows Graphics Capture there frames the screen in yellow and lags the
/// mouse). `RUNITBACK_CAPTURE=duplication` or `wgc` overrides it.
pub fn prefer_duplication() -> bool {
    match std::env::var("RUNITBACK_CAPTURE").as_deref() {
        Ok("duplication") => true,
        Ok("wgc") => false,
        _ => windows_build() < 22000,
    }
}

/// The GPU (adapter index, as ffmpeg numbers them) and its output that
/// drive a monitor: where Desktop Duplication must run.
pub fn dxgi_output(monitor: isize) -> Option<(u32, u32)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    for a in 0.. {
        let adapter = unsafe { factory.EnumAdapters1(a) }.ok()?;
        for o in 0.. {
            let Ok(output) = (unsafe { adapter.EnumOutputs(o) }) else { break };
            if unsafe { output.GetDesc() }.is_ok_and(|d| d.Monitor.0 as isize == monitor) {
                return Some((a, o));
            }
        }
    }
    None
}
