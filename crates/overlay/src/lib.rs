//! The top-right notification: a layered, click-through, topmost,
//! never-activating window on its own thread. It shows in screen captures
//! (and so over Parsec) unless `set_capture_hidden(true)`.
//!
//! It does not appear over *exclusive* fullscreen (DXGI flip-exclusive)
//! games; nothing but the game can draw there. Borderless and Windows'
//! fullscreen optimisations, which most games use now, are fine.

pub mod ingame;
mod paint;

use std::collections::VecDeque;
use std::time::Instant;

use runitback_core::Notice;
use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, TranslateMessage, HWND_TOPMOST, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetTimer, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

use paint::{Card, Look, SHOWN};

static HOLD_MS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(4000);
static HIDE_FROM_CAPTURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The "Hide this menu from recordings and screenshots" setting; takes
/// effect from the next notification.
pub fn set_capture_hidden(hidden: bool) {
    HIDE_FROM_CAPTURE.store(hidden, std::sync::atomic::Ordering::Relaxed);
}

/// GSR's "Notification speed": how long a notice stays up ("slow",
/// "normal" or "fast"). Normal is the reference capture's 4 s.
pub fn set_speed(speed: &str) {
    let ms = match speed {
        "slow" => 6000,
        "fast" => 2000,
        _ => 4000,
    };
    HOLD_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

/// How long a notification stays up, in seconds ("Notification speed").
pub fn hold_seconds() -> f32 {
    HOLD_MS.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0
}

/// Handle to the overlay thread; cheap to clone.
#[derive(Clone)]
pub struct Overlay {
    tx: Sender<(Notice, isize)>,
    thread: u32,
}

impl Overlay {
    pub fn spawn() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let (id_tx, id_rx) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("overlay".into())
            .spawn(move || {
                let mut msg = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let _ = id_tx.send(GetCurrentThreadId());
                }
                if let Err(e) = run(rx) {
                    tracing::error!("overlay: {e}");
                }
            })
            .expect("spawn overlay thread");
        Self { tx, thread: id_rx.recv().unwrap_or(0) }
    }

    /// Shows a notice on a monitor (an HMONITOR; 0 for the primary one).
    pub fn show(&self, notice: Notice, monitor: isize) {
        let _ = self.tx.send((notice, monitor));
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0));
        }
    }
}

enum Stage {
    Idle,
    In(Instant),
    /// Shown; the instant the current content arrived (it fades in).
    Hold { since: Instant, content_since: Instant },
    Out(Instant),
}

struct Shown {
    notice: Notice,
    card: Card,
    pos: POINT,
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn run(rx: Receiver<(Notice, isize)>) -> windows::core::Result<()> {
    unsafe {
        // Physical pixels for monitor rects, and our own scale per monitor.
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("RunItBackOverlay"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("RunItBackOverlay"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let mut stage = Stage::Idle;
        let mut shown: Option<Shown> = None;
        let mut queue: VecDeque<(Notice, isize)> = VecDeque::new();
        let mut timer = false;
        let mut msg = MSG::default();
        // GetMessageW returns -1 on error: stop then, rather than spin on it.
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_APP && msg.hwnd.0.is_null() {
                queue.extend(rx.try_iter());
                let affinity = if HIDE_FROM_CAPTURE.load(std::sync::atomic::Ordering::Relaxed) { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
                if let Err(e) = SetWindowDisplayAffinity(hwnd, affinity) {
                    tracing::warn!("notification capture visibility not set (needs Windows 10 2004+): {e}");
                }
            } else if msg.message != WM_TIMER {
                // Everything else goes to the window procedure. Skipping these
                // left messages such as WM_PAINT unhandled, so Windows sent
                // them again at once: one CPU core spent doing nothing.
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            let now = Instant::now();
            // Take the next notice: replace what's shown in place, or enter.
            if let Some((n, mon)) = queue.front().cloned() {
                match &stage {
                    Stage::Idle => {
                        queue.pop_front();
                        shown = Some(prepare(n, mon));
                        stage = Stage::In(now);
                    }
                    Stage::In(_) | Stage::Hold { .. } | Stage::Out(_) => {
                        let leaving = matches!(stage, Stage::Out(_));
                        let next = prepare(n, mon);
                        let same = shown.as_ref().is_some_and(|s| s.card.w == next.card.w && s.card.h == next.card.h && s.pos.x == next.pos.x && s.pos.y == next.pos.y);
                        if same {
                            // Replace in place, even mid-exit: leaving and
                            // re-entering showed a bare green bar sweeping
                            // out and back with no text for ~0.6 s.
                            queue.pop_front();
                            shown = Some(next);
                            // Text already showing is swapped at once; it
                            // only fades in where there was none.
                            let text_up = matches!(&stage, Stage::Hold { content_since, .. } if content_since.elapsed().as_secs_f32() >= paint::FADE);
                            let content_since = if text_up { now - std::time::Duration::from_secs(1) } else { now };
                            stage = Stage::Hold { since: now, content_since };
                        } else if !leaving {
                            // A different size or monitor has to leave and come back.
                            stage = Stage::Out(now);
                        }
                    }
                }
            }
            let look: Option<Look> = match &stage {
                Stage::Idle => None,
                Stage::In(t0) => match shown.as_ref().and_then(|s| paint::look_in(t0.elapsed().as_secs_f32(), s.card.w_dip)) {
                    Some(l) => Some(l),
                    None => {
                        stage = Stage::Hold { since: now, content_since: now - std::time::Duration::from_secs(1) };
                        Some(SHOWN)
                    }
                },
                Stage::Hold { since, content_since } => {
                    let sticky = shown.as_ref().is_some_and(|s| s.notice.sticky());
                    let limit = if sticky { 60.0 } else { hold_seconds() };
                    if since.elapsed().as_secs_f32() >= limit {
                        stage = Stage::Out(now);
                        shown.as_ref().and_then(|s| paint::look_out(0.0, s.card.w_dip))
                    } else {
                        Some(Look { content: (content_since.elapsed().as_secs_f32() / paint::FADE).min(1.0), ..SHOWN })
                    }
                }
                Stage::Out(t0) => match shown.as_ref().and_then(|s| paint::look_out(t0.elapsed().as_secs_f32(), s.card.w_dip)) {
                    Some(l) => Some(l),
                    None => {
                        stage = Stage::Idle;
                        None
                    }
                },
            };
            match (look, shown.as_ref()) {
                (Some(l), Some(s)) => {
                    if !timer {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        // Games can claim topmost too; re-assert on every show.
                        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        SetTimer(Some(hwnd), 1, 16, None);
                        timer = true;
                    }
                    present(hwnd, s, l);
                }
                _ => {
                    if timer {
                        let _ = KillTimer(Some(hwnd), 1);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        timer = false;
                    }
                    // Something queued while leaving: start it now.
                    if !queue.is_empty() {
                        let _ = PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Lays a notice out for its monitor: scale from the monitor's DPI, the
/// panel's right edge on the monitor's right edge.
fn prepare(notice: Notice, monitor: isize) -> Shown {
    unsafe {
        let mon = if monitor == 0 { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) } else { HMONITOR(monitor as _) };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut info);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let scale = dx as f32 / 96.0;
        let card = Card::new(&notice, scale);
        let r = info.rcMonitor;
        let pos = POINT { x: r.right - card.w as i32, y: r.top + (paint::TOP * scale).round() as i32 };
        Shown { notice, card, pos }
    }
}

fn present(hwnd: HWND, s: &Shown, look: Look) {
    let pixels = s.card.compose(look);
    let (w, h) = (s.card.w as i32, s.card.h as i32);
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
            let old = SelectObject(dc, bmp.into());
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(hwnd, Some(screen), Some(&s.pos), Some(&SIZE { cx: w, cy: h }), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
}

/// Renders a notice's fully-shown frame at a scale, premultiplied BGRA, for
/// snapshots and tests.
pub fn snapshot(notice: &Notice, scale: f32) -> (usize, usize, Vec<u8>) {
    let card = Card::new(notice, scale);
    let px = card.compose(SHOWN);
    (card.w, card.h, px)
}

/// The frame `t` seconds into the entrance (or exit, with `exit`), for
/// checking the animation against the reference frame by frame.
pub fn snapshot_at(notice: &Notice, scale: f32, t: f32, exit: bool) -> Option<(usize, usize, Vec<u8>)> {
    let card = Card::new(notice, scale);
    let look = if exit { paint::look_out(t, card.w_dip)? } else { paint::look_in(t, card.w_dip).unwrap_or(SHOWN) };
    Some((card.w, card.h, card.compose(look)))
}
