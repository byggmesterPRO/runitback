//! A stand-in exclusive-fullscreen Direct3D 9 game, for testing the hook:
//! fills the screen with slowly changing blue and writes how many keys and
//! clicks reached it to `d3d9_fullscreen.txt` when it exits (after the
//! seconds given, default 30), at the screen's resolution or the one given
//! (which switches the display mode, as older games do).
//! `cargo run --release -p runitback-hook --example d3d9_fullscreen --target i686-pc-windows-msvc -- 30 [1280 960]`

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D9::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

static KEYS: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_KEYDOWN || m == WM_LBUTTONDOWN {
        KEYS.fetch_add(1, Relaxed);
    }
    unsafe { DefWindowProcW(h, m, wp, lp) }
}

fn main() -> windows::core::Result<()> {
    let secs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(30);
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: w!("D3D9Fullscreen"), ..Default::default() };
        RegisterClassW(&class);
        let arg = |i: usize| std::env::args().nth(i).and_then(|a| a.parse::<i32>().ok());
        let (sw, sh) = (arg(2).unwrap_or(GetSystemMetrics(SM_CXSCREEN)), arg(3).unwrap_or(GetSystemMetrics(SM_CYSCREEN)));
        let wnd = CreateWindowExW(Default::default(), w!("D3D9Fullscreen"), w!("D3D9 fullscreen test"), WS_POPUP | WS_VISIBLE, 0, 0, sw, sh, None, None, Some(inst.into()), None)?;
        let d3d = Direct3DCreate9(D3D_SDK_VERSION).unwrap();
        let mut pp = D3DPRESENT_PARAMETERS {
            BackBufferWidth: sw as u32,
            BackBufferHeight: sh as u32,
            BackBufferFormat: D3DFMT_X8R8G8B8,
            BackBufferCount: 1,
            SwapEffect: D3DSWAPEFFECT_DISCARD,
            hDeviceWindow: wnd,
            Windowed: false.into(),
            PresentationInterval: D3DPRESENT_INTERVAL_ONE as u32,
            ..Default::default()
        };
        let mut dev = None;
        d3d.CreateDevice(D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, wnd, D3DCREATE_HARDWARE_VERTEXPROCESSING as u32, &mut pp, &mut dev)?;
        let dev = dev.unwrap();
        let start = Instant::now();
        let mut msg = MSG::default();
        while start.elapsed() < Duration::from_secs(secs) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if dev.TestCooperativeLevel().is_err() {
                let _ = dev.Reset(&mut pp);
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let t = start.elapsed().as_secs_f32();
            let b = (128.0 + 100.0 * (t * 0.5).sin()) as u32;
            let _ = dev.Clear(0, std::ptr::null(), D3DCLEAR_TARGET as u32, 0xFF10_2000 | b, 1.0, 0);
            let _ = dev.Present(std::ptr::null(), std::ptr::null(), HWND::default(), std::ptr::null());
        }
        let _ = std::fs::write("d3d9_fullscreen.txt", format!("keys {}\n", KEYS.load(Relaxed)));
    }
    Ok(())
}
