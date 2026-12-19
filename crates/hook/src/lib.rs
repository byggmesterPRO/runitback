//! `runitback_hook.dll`: injected by RunItBack into an exclusive-fullscreen
//! game it's allowed to touch (never one with anti-cheat; see
//! `crates/ui/src/ingame.rs`). It draws RunItBack's image (the menu, a
//! notification) over every frame the game presents, and while the menu is
//! open keeps the keyboard and mouse from the game.
//!
//! Direct3D 9 only, for now. The hooks are inline detours on the functions
//! themselves, found through a throwaway device: the game's own device uses
//! the same code.

mod protocol;

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock};

use protocol::{HEADER, Header, MAGIC, SIZE};
use retour::GenericDetour;
use windows::Win32::Devices::HumanInterfaceDevice::{DirectInput8Create, GUID_SysKeyboard, IDirectInput8A, IDirectInput8W, IDirectInputDevice8A, IDirectInputDevice8W};
use windows::Win32::Foundation::{E_FAIL, HANDLE, HWND, LPARAM, LRESULT, RECT, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Graphics::Direct3D9::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{FILE_MAP_ALL_ACCESS, MapViewOfFile, OpenFileMappingW};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, Result, w};

type PresentFn = unsafe extern "system" fn(*mut c_void, *const RECT, *const RECT, HWND, *const c_void) -> i32;
type StateFn = unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> i32;
type DataFn = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut u32, u32) -> i32;

/// A detour kept for the life of the process (the DLL is never unloaded).
struct Hook<T: retour::Function>(GenericDetour<T>);
unsafe impl<T: retour::Function> Sync for Hook<T> {}
unsafe impl<T: retour::Function> Send for Hook<T> {}

static PRESENT: OnceLock<Hook<PresentFn>> = OnceLock::new();
static STATE_W: OnceLock<Hook<StateFn>> = OnceLock::new();
static STATE_A: OnceLock<Hook<StateFn>> = OnceLock::new();
static DATA_W: OnceLock<Hook<DataFn>> = OnceLock::new();
static DATA_A: OnceLock<Hook<DataFn>> = OnceLock::new();
static SHARED: AtomicUsize = AtomicUsize::new(0);
static GAME_WNDPROC: AtomicIsize = AtomicIsize::new(0);
/// A handle to RunItBack's process, to notice it's gone.
static OWNER: AtomicIsize = AtomicIsize::new(0);

#[unsafe(no_mangle)]
extern "system" fn DllMain(_module: *mut c_void, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        // Not under the loader lock: creating a device there would deadlock.
        std::thread::spawn(|| match std::panic::catch_unwind(install) {
            Ok(Ok(())) => log("hooked"),
            Ok(Err(e)) => log(&format!("not hooked: {e}")),
            Err(_) => log("not hooked: panic"),
        });
    }
    true.into()
}

/// The shared header, while RunItBack is running.
fn header() -> Option<&'static Header> {
    let p = SHARED.load(Acquire);
    if p == 0 {
        return None;
    }
    let h = unsafe { &*(p as *const Header) };
    let owner = OWNER.load(Relaxed);
    let alive = owner != 0 && unsafe { WaitForSingleObject(HANDLE(owner as _), 0) } == WAIT_TIMEOUT;
    alive.then_some(h)
}

fn blocking() -> bool {
    header().is_some_and(|h| h.block_input.load(Relaxed) != 0)
}

fn install() -> Result<()> {
    unsafe {
        let map = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, &HSTRING::from(protocol::name(GetCurrentProcessId())))?;
        let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, SIZE);
        if view.Value.is_null() || (*(view.Value as *const Header)).magic.load(Acquire) != MAGIC {
            return Err(E_FAIL.into());
        }
        let owner = OpenProcess(PROCESS_SYNCHRONIZE, false, (*(view.Value as *const Header)).owner.load(Acquire))?;
        OWNER.store(owner.0 as isize, Relaxed);
        SHARED.store(view.Value as usize, Release);
        if GetModuleHandleW(w!("dinput8.dll")).is_ok() {
            let _ = hook_dinput();
        }
        hook_d3d9()
    }
}

fn detour<T: retour::Function>(slot: &OnceLock<Hook<T>>, target: T, ours: T) -> Result<()> {
    let d = unsafe { GenericDetour::new(target, ours) }.map_err(|e| fail(&format!("detour: {e}")))?;
    // Stored before it's switched on: the game calls through it at once.
    let _ = slot.set(Hook(d));
    unsafe { slot.get().unwrap().0.enable() }.map_err(|e| fail(&format!("enable: {e}")))?;
    Ok(())
}

/// Notes for diagnosing, in %TEMP%\runitback_hook.log.
fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("runitback_hook.log")) {
        let _ = writeln!(f, "[{}] {msg}", unsafe { GetCurrentProcessId() });
    }
}

fn fail(msg: &str) -> windows::core::Error {
    log(msg);
    E_FAIL.into()
}

/// The vtable entry `i` of a COM object.
unsafe fn vtable(obj: *mut c_void, i: usize) -> usize {
    unsafe { *(*(obj as *const *const usize)).add(i) }
}

unsafe fn hook_d3d9() -> Result<()> {
    unsafe {
        let d3d = Direct3DCreate9(D3D_SDK_VERSION).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let wnd = CreateWindowExW(Default::default(), w!("STATIC"), w!("runitback"), WS_OVERLAPPED, 0, 0, 8, 8, None, None, None, None)?;
        let mut pp = D3DPRESENT_PARAMETERS { Windowed: true.into(), SwapEffect: D3DSWAPEFFECT_DISCARD, hDeviceWindow: wnd, BackBufferFormat: D3DFMT_UNKNOWN, ..Default::default() };
        let mut dev: Option<IDirect3DDevice9> = None;
        // A null device: no GPU work, no effect on the game's device.
        let r = d3d.CreateDevice(D3DADAPTER_DEFAULT, D3DDEVTYPE_NULLREF, wnd, (D3DCREATE_SOFTWARE_VERTEXPROCESSING | D3DCREATE_DISABLE_DRIVER_MANAGEMENT) as u32, &mut pp, &mut dev);
        let _ = DestroyWindow(wnd);
        r?;
        let dev = dev.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let present: PresentFn = std::mem::transmute(vtable(dev.as_raw(), 17));
        drop(dev);
        detour(&PRESENT, present, present_hook)
    }
}

unsafe fn hook_dinput() -> Result<()> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let mut out = std::ptr::null_mut();
        DirectInput8Create(inst.into(), 0x0800, &IDirectInput8W::IID, &mut out, None)?;
        let di = IDirectInput8W::from_raw(out);
        let mut kb: Option<IDirectInputDevice8W> = None;
        di.CreateDevice(&GUID_SysKeyboard, &mut kb, None)?;
        let kb = kb.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let (state_w, data_w) = (vtable(kb.as_raw(), 9), vtable(kb.as_raw(), 10));
        detour(&STATE_W, std::mem::transmute::<usize, StateFn>(state_w), state_w_hook)?;
        detour(&DATA_W, std::mem::transmute::<usize, DataFn>(data_w), data_w_hook)?;

        let mut out = std::ptr::null_mut();
        DirectInput8Create(inst.into(), 0x0800, &IDirectInput8A::IID, &mut out, None)?;
        let di = IDirectInput8A::from_raw(out);
        let mut kb: Option<IDirectInputDevice8A> = None;
        di.CreateDevice(&GUID_SysKeyboard, &mut kb, None)?;
        let kb = kb.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        // The ANSI interface often shares the code; hook what's left.
        let (state_a, data_a) = (vtable(kb.as_raw(), 9), vtable(kb.as_raw(), 10));
        if state_a != state_w {
            detour(&STATE_A, std::mem::transmute::<usize, StateFn>(state_a), state_a_hook)?;
        }
        if data_a != data_w {
            detour(&DATA_A, std::mem::transmute::<usize, DataFn>(data_a), data_a_hook)?;
        }
        Ok(())
    }
}

// While the menu is open the game sees no keys or mouse movement.

unsafe fn state(hook: &OnceLock<Hook<StateFn>>, dev: *mut c_void, size: u32, data: *mut c_void) -> i32 {
    let r = unsafe { hook.get().unwrap().0.call(dev, size, data) };
    if blocking() && r >= 0 && !data.is_null() {
        unsafe { std::ptr::write_bytes(data as *mut u8, 0, size as usize) };
    }
    r
}

unsafe fn data(hook: &OnceLock<Hook<DataFn>>, dev: *mut c_void, size: u32, buf: *mut c_void, count: *mut u32, flags: u32) -> i32 {
    let r = unsafe { hook.get().unwrap().0.call(dev, size, buf, count, flags) };
    if blocking() && r >= 0 && !count.is_null() {
        unsafe { *count = 0 };
    }
    r
}

unsafe extern "system" fn state_w_hook(d: *mut c_void, s: u32, p: *mut c_void) -> i32 {
    unsafe { state(&STATE_W, d, s, p) }
}
unsafe extern "system" fn state_a_hook(d: *mut c_void, s: u32, p: *mut c_void) -> i32 {
    unsafe { state(&STATE_A, d, s, p) }
}
unsafe extern "system" fn data_w_hook(d: *mut c_void, s: u32, b: *mut c_void, c: *mut u32, f: u32) -> i32 {
    unsafe { data(&DATA_W, d, s, b, c, f) }
}
unsafe extern "system" fn data_a_hook(d: *mut c_void, s: u32, b: *mut c_void, c: *mut u32, f: u32) -> i32 {
    unsafe { data(&DATA_A, d, s, b, c, f) }
}

/// The game window's messages: keyboard and mouse are dropped while the menu is open.
unsafe extern "system" fn game_wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let input = (WM_KEYFIRST..=WM_KEYLAST).contains(&m) || (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) || m == WM_INPUT;
    unsafe {
        if input && blocking() {
            // WM_INPUT must still reach DefWindowProc, which frees its data.
            return if m == WM_INPUT { DefWindowProcW(h, m, w, l) } else { LRESULT(0) };
        }
        let prev: WNDPROC = std::mem::transmute(GAME_WNDPROC.load(Relaxed));
        CallWindowProcW(prev, h, m, w, l)
    }
}

#[cfg(target_pointer_width = "64")]
unsafe fn set_wndproc(h: HWND, f: isize) -> isize {
    unsafe { SetWindowLongPtrW(h, GWLP_WNDPROC, f) }
}
#[cfg(target_pointer_width = "32")]
unsafe fn set_wndproc(h: HWND, f: isize) -> isize {
    unsafe { SetWindowLongW(h, GWLP_WNDPROC, f as i32) as isize }
}

#[repr(C)]
struct Vertex {
    x: f32,
    y: f32,
    z: f32,
    rhw: f32,
    u: f32,
    v: f32,
}

/// The image on the GPU and where it goes.
struct Gfx {
    device: usize,
    tex: Option<IDirect3DTexture9>,
    seq: u32,
    rect: (u32, u32, u32, u32),
}

// Only touched on the game's render thread.
unsafe impl Send for Gfx {}

static GFX: Mutex<Gfx> = Mutex::new(Gfx { device: 0, tex: None, seq: 0, rect: (0, 0, 0, 0) });

unsafe extern "system" fn present_hook(dev: *mut c_void, src: *const RECT, dst: *const RECT, wnd: HWND, dirty: *const c_void) -> i32 {
    match std::panic::catch_unwind(|| unsafe { draw(dev) }) {
        Ok(Err(e)) => {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| log(&format!("draw: {e}")));
        }
        Err(_) => log("draw panicked"),
        _ => {}
    }
    unsafe { PRESENT.get().unwrap().0.call(dev, src, dst, wnd, dirty) }
}

unsafe fn draw(raw: *mut c_void) -> Result<()> {
    let Some(hdr) = header() else { return Ok(()) };
    let Some(dev) = (unsafe { IDirect3DDevice9::from_raw_borrowed(&raw) }) else { return Ok(()) };
    unsafe {
        let bb = dev.GetBackBuffer(0, 0, D3DBACKBUFFER_TYPE_MONO)?;
        let mut desc = D3DSURFACE_DESC::default();
        bb.GetDesc(&mut desc)?;
        hdr.frame_w.store(desc.Width, Relaxed);
        hdr.frame_h.store(desc.Height, Relaxed);
        hdr.frames.fetch_add(1, Relaxed);

        if GAME_WNDPROC.load(Relaxed) == 0 {
            let mut p = D3DDEVICE_CREATION_PARAMETERS::default();
            if dev.GetCreationParameters(&mut p).is_ok() && !p.hFocusWindow.is_invalid() {
                GAME_WNDPROC.store(set_wndproc(p.hFocusWindow, game_wndproc as *const () as isize), Relaxed);
            }
        }

        let mut g = GFX.lock().unwrap_or_else(|e| e.into_inner());
        if g.device != raw as usize {
            // A new device: the old texture belonged to the old one.
            std::mem::forget(g.tex.take());
            g.device = raw as usize;
            g.seq = u32::MAX;
        }
        let seq = hdr.seq.load(Acquire);
        if seq & 1 == 0 && seq != g.seq {
            let rect = (hdr.x.load(Relaxed), hdr.y.load(Relaxed), hdr.w.load(Relaxed), hdr.h.load(Relaxed));
            if rect.2 == 0 || rect.3 == 0 {
                g.tex = None;
            } else {
                if g.tex.is_none() || (g.rect.2, g.rect.3) != (rect.2, rect.3) {
                    let mut t = None;
                    // Managed: survives the game resetting its device.
                    dev.CreateTexture(rect.2, rect.3, 1, 0, D3DFMT_A8R8G8B8, D3DPOOL_MANAGED, &mut t, std::ptr::null_mut())?;
                    g.tex = t;
                }
                let tex = g.tex.as_ref().unwrap();
                let mut lr = D3DLOCKED_RECT::default();
                tex.LockRect(0, &mut lr, std::ptr::null(), 0)?;
                let src = (SHARED.load(Relaxed) + HEADER) as *const u8;
                let row = rect.2 as usize * 4;
                for y in 0..rect.3 as usize {
                    std::ptr::copy_nonoverlapping(src.add(y * row), (lr.pBits as *mut u8).add(y * lr.Pitch as usize), row);
                }
                tex.UnlockRect(0)?;
            }
            std::sync::atomic::fence(Acquire);
            // Torn if RunItBack wrote meanwhile: copy again next frame.
            if hdr.seq.load(Acquire) == seq {
                g.seq = seq;
            }
            g.rect = rect;
        }
        let Some(tex) = g.tex.as_ref() else { return Ok(()) };
        let (x, y, w, h) = g.rect;
        let (x, y, w, h) = (x as f32 - 0.5, y as f32 - 0.5, w as f32, h as f32);
        let quad = [
            Vertex { x, y, z: 0.0, rhw: 1.0, u: 0.0, v: 0.0 },
            Vertex { x: x + w, y, z: 0.0, rhw: 1.0, u: 1.0, v: 0.0 },
            Vertex { x, y: y + h, z: 0.0, rhw: 1.0, u: 0.0, v: 1.0 },
            Vertex { x: x + w, y: y + h, z: 0.0, rhw: 1.0, u: 1.0, v: 1.0 },
        ];

        // Everything we change is put back after.
        let saved = dev.CreateStateBlock(D3DSBT_ALL)?;
        let rt = dev.GetRenderTarget(0).ok();
        dev.SetRenderTarget(0, &bb)?;
        dev.SetViewport(&D3DVIEWPORT9 { X: 0, Y: 0, Width: desc.Width, Height: desc.Height, MinZ: 0.0, MaxZ: 1.0 })?;
        dev.SetVertexShader(None)?;
        dev.SetPixelShader(None)?;
        dev.SetFVF(D3DFVF_XYZRHW | D3DFVF_TEX1)?;
        dev.SetTexture(0, tex)?;
        for (s, v) in [
            (D3DRS_ZENABLE, 0),
            (D3DRS_ZWRITEENABLE, 0),
            (D3DRS_LIGHTING, 0),
            (D3DRS_FOGENABLE, 0),
            (D3DRS_CULLMODE, D3DCULL_NONE.0 as u32),
            (D3DRS_FILLMODE, D3DFILL_SOLID.0 as u32),
            (D3DRS_ALPHATESTENABLE, 0),
            (D3DRS_STENCILENABLE, 0),
            (D3DRS_SCISSORTESTENABLE, 0),
            (D3DRS_CLIPPING, 1),
            (D3DRS_SRGBWRITEENABLE, 0),
            (D3DRS_COLORWRITEENABLE, 0xF),
            (D3DRS_ALPHABLENDENABLE, 1),
            (D3DRS_SEPARATEALPHABLENDENABLE, 0),
            (D3DRS_BLENDOP, D3DBLENDOP_ADD.0 as u32),
            // Premultiplied alpha.
            (D3DRS_SRCBLEND, D3DBLEND_ONE.0 as u32),
            (D3DRS_DESTBLEND, D3DBLEND_INVSRCALPHA.0 as u32),
        ] {
            dev.SetRenderState(s, v)?;
        }
        dev.SetTextureStageState(0, D3DTSS_COLOROP, D3DTOP_SELECTARG1.0 as u32)?;
        dev.SetTextureStageState(0, D3DTSS_COLORARG1, D3DTA_TEXTURE)?;
        dev.SetTextureStageState(0, D3DTSS_ALPHAOP, D3DTOP_SELECTARG1.0 as u32)?;
        dev.SetTextureStageState(0, D3DTSS_ALPHAARG1, D3DTA_TEXTURE)?;
        dev.SetTextureStageState(0, D3DTSS_TEXTURETRANSFORMFLAGS, 0)?;
        dev.SetTextureStageState(1, D3DTSS_COLOROP, D3DTOP_DISABLE.0 as u32)?;
        dev.SetTextureStageState(1, D3DTSS_ALPHAOP, D3DTOP_DISABLE.0 as u32)?;
        dev.SetSamplerState(0, D3DSAMP_MINFILTER, D3DTEXF_POINT.0 as u32)?;
        dev.SetSamplerState(0, D3DSAMP_MAGFILTER, D3DTEXF_POINT.0 as u32)?;
        dev.SetSamplerState(0, D3DSAMP_MIPFILTER, D3DTEXF_NONE.0 as u32)?;
        dev.SetSamplerState(0, D3DSAMP_ADDRESSU, D3DTADDRESS_CLAMP.0 as u32)?;
        dev.SetSamplerState(0, D3DSAMP_ADDRESSV, D3DTADDRESS_CLAMP.0 as u32)?;
        dev.SetSamplerState(0, D3DSAMP_SRGBTEXTURE, 0)?;
        if dev.BeginScene().is_ok() {
            let _ = dev.DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, quad.as_ptr() as *const c_void, size_of::<Vertex>() as u32);
            let _ = dev.EndScene();
        }
        saved.Apply()?;
        if let Some(rt) = rt {
            dev.SetRenderTarget(0, &rt)?;
        }
        Ok(())
    }
}
