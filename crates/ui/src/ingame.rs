//! The in-game overlay, for exclusive-fullscreen games, which nothing
//! outside the game can draw over: RunItBack injects `runitback_hook.dll`
//! (`crates/hook`) and hands it an image to draw on every frame, the menu or
//! a notification, through shared memory.
//!
//! Never into a game with anti-cheat: injecting is exactly what those ban
//! for. A game is refused when its executable is on `BLOCKED_EXES`, it has
//! an anti-cheat module loaded, or an anti-cheat folder sits next to it.
//! Direct3D 9 only, for now (the hook says so by not drawing).

use std::path::PathBuf;
use std::sync::atomic::Ordering::*;
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use runitback_core::Notice;
use parking_lot::Mutex;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT};
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, MapViewOfFile, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx};
use windows::Win32::System::ProcessStatus::{EnumProcessModulesEx, GetModuleFileNameExW, LIST_MODULES_32BIT, LIST_MODULES_ALL};
use windows::Win32::System::Threading::{
    CreateRemoteThread, GetExitCodeThread, IsWow64Process, OpenProcess, PROCESS_CREATE_THREAD, PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE, WaitForSingleObject,
};
use windows::core::{HSTRING, s, w};

#[path = "../../hook/src/protocol.rs"]
mod protocol;
use protocol::{HEADER, Header, MAGIC, MAX_H, MAX_W, SIZE};

/// Games with anti-cheat (or whose anti-cheat runs elsewhere, like VAC):
/// RunItBack never injects into these. Lower case.
const BLOCKED_EXES: &[&str] = &[
    // Valve (VAC)
    "cs2.exe", "csgo.exe", "dota2.exe", "tf_win64.exe", "tf.exe", "hl2.exe", "left4dead2.exe", "deadlock.exe", "project8.exe",
    // Riot (Vanguard)
    "valorant.exe", "valorant-win64-shipping.exe", "league of legends.exe", "leagueclient.exe", "riotclientservices.exe",
    // Easy Anti-Cheat, BattlEye and others
    "fortniteclient-win64-shipping.exe", "r5apex.exe", "r5apex_dx12.exe", "tslgame.exe", "rainbowsix.exe", "rainbowsix_be.exe", "rainbowsix_vulkan.exe", "escapefromtarkov.exe",
    "deadbydaylight-win64-shipping.exe", "rustclient.exe", "dayz_x64.exe", "arma3_x64.exe", "arma3.exe", "eldenring.exe", "nightreign.exe", "thefinals.exe", "discovery.exe",
    "fallguys_client_game.exe", "destiny2.exe", "warframe.x64.exe", "huntgame.exe", "pubg.exe", "xdefiant.exe", "marvel-win64-shipping.exe", "marvelrivals.exe",
    "naraka.exe", "narakabladepoint.exe", "lostark.exe", "newworld.exe", "blackdesert64.exe", "wow.exe", "overwatch.exe", "cod.exe", "modernwarfare.exe",
    "blackops6.exe", "blackopscoldwar.exe", "vanguard.exe", "bf2042.exe", "bfv.exe", "bf1.exe", "bf4.exe", "battlefield6.exe", "haloinfinite.exe",
    "mcc-win64-shipping.exe", "forzahorizon5.exe", "forzamotorsport.exe", "fc24.exe", "fc25.exe", "fc26.exe", "nba2k25.exe", "nba2k26.exe", "gta5.exe",
    "gta5_enhanced.exe", "playgtav.exe", "rdr2.exe", "robloxplayerbeta.exe", "genshinimpact.exe", "starrail.exe", "zenlesszonezero.exe", "wutheringwaves.exe",
    "splitgate.exe", "paladins.exe", "smite.exe", "smite2.exe", "squadgame.exe", "insurgencyclient-win64-shipping.exe", "rocketleague.exe", "brawlhalla.exe",
    "multiversus.exe", "for honor.exe", "forhonor.exe", "thedivision2.exe", "ghostrecon.exe", "crossfire.exe", "pointblank.exe", "ragnarok.exe", "aion.exe",
    "tera.exe", "bns.exe", "client-win64-shipping.exe",
];

/// Modules of anti-cheats (and of multiplayer mods with their own, like
/// SA-MP and MTA for GTA San Andreas), matched anywhere in a loaded
/// module's file name. Lower case.
const BLOCKED_MODULES: &[&str] = &[
    "easyanticheat", "eac_", "beclient", "battleye", "vgk", "vanguard", "faceit", "eseaclient", "xigncode", "x3.xem", "gameguard", "npggnt", "nprotect", "mhyprot",
    "anticheatexpert", "ace-base", "acebase", "ricochet", "javelin", "eaanticheat", "hyperion", "equ8", "wellbia", "samp.dll", "netc.dll", "mtasa", "cheatengine",
];

/// Anti-cheat folders that sit next to a game.
const BLOCKED_DIRS: &[&str] = &["EasyAntiCheat", "EasyAntiCheat_EOS", "BattlEye", "AntiCheatExpert", "EAAntiCheat", "Vanguard"];

/// Why RunItBack won't inject into a process, or None if it may.
pub fn blocked(pid: u32) -> Option<String> {
    let Some(exe) = runitback_capture::win::process_path(pid) else { return Some("can't read the game's process".into()) };
    let name = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if BLOCKED_EXES.contains(&name.as_str()) {
        return Some(format!("{name} is on the anti-cheat list"));
    }
    for dir in exe.ancestors().skip(1).take(3) {
        if let Some(d) = BLOCKED_DIRS.iter().find(|d| dir.join(d).exists()) {
            return Some(format!("{d} is installed with {name}"));
        }
    }
    let modules = match process_modules(pid) {
        Ok(m) => m,
        Err(e) => return Some(format!("can't list {name}'s modules: {e:#}")),
    };
    for m in modules {
        let file = m.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if let Some(b) = BLOCKED_MODULES.iter().find(|b| file.contains(*b)) {
            return Some(format!("{name} has {file} loaded ({b})"));
        }
    }
    None
}

fn open(pid: u32) -> windows::core::Result<HANDLE> {
    unsafe { OpenProcess(PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_WRITE | PROCESS_VM_READ | PROCESS_SYNCHRONIZE, false, pid) }
}

fn modules_of(h: HANDLE, filter: windows::Win32::System::ProcessStatus::ENUM_PROCESS_MODULES_EX_FLAGS) -> anyhow::Result<Vec<(PathBuf, usize)>> {
    unsafe {
        let mut mods = vec![windows::Win32::Foundation::HMODULE::default(); 1024];
        let mut needed = 0u32;
        EnumProcessModulesEx(h, mods.as_mut_ptr(), (mods.len() * size_of::<windows::Win32::Foundation::HMODULE>()) as u32, &mut needed, filter)?;
        mods.truncate(needed as usize / size_of::<windows::Win32::Foundation::HMODULE>());
        Ok(mods
            .into_iter()
            .filter_map(|m| {
                let mut buf = [0u16; 1024];
                let n = GetModuleFileNameExW(Some(h), Some(m), &mut buf);
                (n > 0).then(|| (PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])), m.0 as usize))
            })
            .collect())
    }
}

fn process_modules(pid: u32) -> anyhow::Result<Vec<PathBuf>> {
    let h = open(pid)?;
    let r = modules_of(h, LIST_MODULES_ALL);
    unsafe {
        let _ = CloseHandle(h);
    }
    Ok(r?.into_iter().map(|(p, _)| p).collect())
}

/// The hook for a 32- or 64-bit game: next to runitback.exe, or where
/// `scripts/build-hook32.ps1` builds the 32-bit one.
fn hook_dll(is32: bool) -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let candidates = if is32 { vec![dir.join("runitback_hook32.dll"), dir.join("../i686-pc-windows-msvc/release/runitback_hook.dll")] } else { vec![dir.join("runitback_hook.dll")] };
    candidates.into_iter().find(|p| p.exists()).and_then(|p| p.canonicalize().ok()).map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\")))
}

/// The address of an export in a PE file on disk, relative to its base,
/// and whether it's forwarded elsewhere (then the address holds the
/// "DLL.Function" text instead).
fn export_rva(file: &[u8], name: &str) -> Option<(u32, bool)> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(file.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(file.get(o..o + 4)?.try_into().ok()?));
    let pe = u32_at(0x3C)? as usize;
    if file.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let coff = pe + 4;
    let sections = u16_at(coff + 2)? as usize;
    let opt = coff + 20;
    let dirs = opt + if u16_at(opt)? == 0x20B { 112 } else { 96 };
    let (exp, exp_size) = (u32_at(dirs)?, u32_at(dirs + 4)?);
    let table = opt + u16_at(coff + 16)? as usize;
    let offset = |rva: u32| -> Option<usize> {
        (0..sections).find_map(|i| {
            let s = table + i * 40;
            let (vsize, va, raw_size, raw) = (u32_at(s + 8)?, u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
            (rva >= va && rva < va + vsize.max(raw_size)).then_some((raw + rva - va) as usize)
        })
    };
    let e = offset(exp)?;
    let (count, funcs, names, ords) = (u32_at(e + 24)? as usize, offset(u32_at(e + 28)?)?, offset(u32_at(e + 32)?)?, offset(u32_at(e + 36)?)?);
    for i in 0..count {
        let n = offset(u32_at(names + 4 * i)?)?;
        let end = n + file.get(n..)?.iter().position(|&b| b == 0)?;
        if &file[n..end] == name.as_bytes() {
            let rva = u32_at(funcs + 4 * u16_at(ords + 2 * i)? as usize)?;
            return Some((rva, rva >= exp && rva < exp + exp_size));
        }
    }
    None
}

/// LoadLibraryW in a 32-bit game: RunItBack is 64-bit, so its own
/// kernel32 is the wrong one. Found from where the game's 32-bit kernel32
/// is loaded and the export table of that file.
fn load_library_32(h: HANDLE) -> anyhow::Result<usize> {
    let mods = modules_of(h, LIST_MODULES_32BIT)?;
    let mut dll = "kernel32.dll".to_string();
    let mut func = "LoadLibraryW".to_string();
    for _ in 0..3 {
        let (path, base) = mods.iter().find(|(p, _)| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&dll))).cloned().with_context(|| format!("{dll} isn't loaded in the game"))?;
        let path = wow64_path(&path);
        let file = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let (rva, forwarded) = export_rva(&file, &func).with_context(|| format!("{func} not in {}", path.display()))?;
        if !forwarded {
            return Ok(base + rva as usize);
        }
        // "KERNELBASE.LoadLibraryW"
        let at = rva_to_offset(&file, rva).context("bad forwarder")?;
        let text: Vec<u8> = file[at..].iter().take_while(|&&b| b != 0).copied().collect();
        let text = String::from_utf8_lossy(&text);
        let (d, f) = text.split_once('.').context("bad forwarder")?;
        dll = format!("{d}.dll");
        func = f.to_string();
    }
    bail!("LoadLibraryW forwards too far")
}

/// A 32-bit process's system DLLs are listed under System32 but are the
/// files in SysWOW64.
fn wow64_path(p: &std::path::Path) -> PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let sys32 = format!(r"{root}\System32\").to_lowercase();
    let s = p.to_string_lossy();
    if s.to_lowercase().starts_with(&sys32) { PathBuf::from(format!(r"{root}\SysWOW64\{}", &s[sys32.len()..])) } else { p.to_path_buf() }
}

fn rva_to_offset(file: &[u8], rva: u32) -> Option<usize> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(file.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(file.get(o..o + 4)?.try_into().ok()?));
    let coff = u32_at(0x3C)? as usize + 4;
    let table = coff + 20 + u16_at(coff + 16)? as usize;
    (0..u16_at(coff + 2)? as usize).find_map(|i| {
        let s = table + i * 40;
        let (vsize, va, raw_size, raw) = (u32_at(s + 8)?, u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
        (rva >= va && rva < va + vsize.max(raw_size)).then_some((raw + rva - va) as usize)
    })
}

/// Loads the hook into the game.
fn inject(pid: u32) -> anyhow::Result<()> {
    unsafe {
        let h = open(pid).context("opening the game")?;
        let r = (|| -> anyhow::Result<()> {
            let mut wow = windows::core::BOOL(0);
            IsWow64Process(h, &mut wow)?;
            let is32 = wow.as_bool();
            let dll = hook_dll(is32).with_context(|| format!("runitback_hook.dll ({}-bit) is missing", if is32 { 32 } else { 64 }))?;
            let wide: Vec<u16> = dll.to_string_lossy().encode_utf16().chain([0]).collect();
            let bytes = wide.len() * 2;
            let mem = VirtualAllocEx(h, None, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if mem.is_null() {
                bail!("can't write to the game's memory");
            }
            let r = (|| -> anyhow::Result<()> {
                WriteProcessMemory(h, mem, wide.as_ptr() as _, bytes, None)?;
                let load = if is32 {
                    load_library_32(h)?
                } else {
                    // Same address in every 64-bit process of this session.
                    GetProcAddress(GetModuleHandleW(w!("kernel32.dll"))?, s!("LoadLibraryW")).context("LoadLibraryW")? as usize
                };
                let thread = CreateRemoteThread(h, None, 0, Some(std::mem::transmute::<usize, unsafe extern "system" fn(*mut std::ffi::c_void) -> u32>(load)), Some(mem), 0, None)?;
                WaitForSingleObject(thread, 5000);
                let mut code = 0u32;
                let _ = GetExitCodeThread(thread, &mut code);
                let _ = CloseHandle(thread);
                if code == 0 {
                    bail!("the game didn't load the hook");
                }
                Ok(())
            })();
            let _ = VirtualFreeEx(h, mem, 0, MEM_RELEASE);
            r
        })();
        let _ = CloseHandle(h);
        r
    }
}

/// A game with the hook in it, and the memory we share with it.
struct Game {
    pid: u32,
    process: HANDLE,
    view: usize,
    /// The hook loaded but never drew: not a game we can draw in.
    failed: bool,
}

unsafe impl Send for Game {}

impl Game {
    fn header(&self) -> &Header {
        unsafe { &*(self.view as *const Header) }
    }
    fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_TIMEOUT }
    }
}

/// What's drawn in the game: the menu (full frame) and a notification.
#[derive(Default)]
struct Scene {
    menu: Option<(u32, u32, Vec<u8>)>,
    notice: Option<(u64, usize, usize, Vec<u8>)>,
}

static GAME: Mutex<Option<Game>> = Mutex::new(None);
static SCENE: Mutex<Scene> = Mutex::new(Scene { menu: None, notice: None });
static NOTICE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The game in front, when it's in exclusive fullscreen and allowed.
pub fn target() -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    if !crate::exclusive_fullscreen() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    if let Some(why) = blocked(pid) {
        tracing::info!("no in-game overlay: {why}");
        return None;
    }
    Some(pid)
}

/// Makes sure the hook is in `pid` and drawing.
fn ensure(pid: u32) -> anyhow::Result<()> {
    let mut g = GAME.lock();
    if let Some(game) = g.as_ref()
        && game.pid == pid
        && game.alive()
    {
        if game.failed {
            bail!("the hook can't draw in this game (Direct3D 9 only, for now)");
        }
        return Ok(());
    }
    *g = None;
    unsafe {
        let map = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, (SIZE as u64 >> 32) as u32, SIZE as u32, &HSTRING::from(protocol::name(pid)))?;
        let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, SIZE);
        if view.Value.is_null() {
            bail!("can't map the shared memory");
        }
        // The mapping and view stay open for the life of RunItBack.
        let header = &*(view.Value as *const Header);
        header.owner.store(std::process::id(), Relaxed);
        header.magic.store(MAGIC, Release);
        let process = open(pid)?;
        let mut game = Game { pid, process, view: view.Value as usize, failed: false };
        // The hook may already be in from an earlier RunItBack.
        let before = header.frames.load(Relaxed);
        if before == 0 {
            // The hook draws with Direct3D 9; other games are left alone.
            let d3d9 = process_modules(pid)?.iter().any(|m| m.file_name().is_some_and(|n| n.eq_ignore_ascii_case("d3d9.dll")));
            if !d3d9 {
                game.failed = true;
                *g = Some(game);
                bail!("not a Direct3D 9 game (the only kind drawn in, for now)");
            }
            inject(pid)?;
        }
        let start = Instant::now();
        while header.frames.load(Relaxed) == before && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        game.failed = header.frames.load(Relaxed) == before;
        let failed = game.failed;
        *g = Some(game);
        if failed {
            bail!("the hook can't draw in this game (Direct3D 9 only, for now)");
        }
        tracing::info!("in-game overlay ready in pid {pid}");
    }
    Ok(())
}

/// The game's frame size (1920×1080 until the hook has seen a frame).
pub fn frame_size() -> (u32, u32) {
    let g = GAME.lock();
    let (w, h) = g.as_ref().map(|g| (g.header().frame_w.load(Relaxed), g.header().frame_h.load(Relaxed))).unwrap_or((0, 0));
    if w == 0 || h == 0 { (1920, 1080) } else { (w.min(MAX_W as u32), h.min(MAX_H as u32)) }
}

/// Sends the scene to the game.
fn publish() {
    let g = GAME.lock();
    let Some(game) = g.as_ref() else { return };
    let scene = SCENE.lock();
    let hdr = game.header();
    let (fw, fh) = {
        let (w, h) = (hdr.frame_w.load(Relaxed), hdr.frame_h.load(Relaxed));
        if w == 0 || h == 0 { (1920, 1080) } else { (w.min(MAX_W as u32), h.min(MAX_H as u32)) }
    };
    let scale = fh as f32 / 1080.0;
    let notice_at = |nw: usize| ((fw as usize).saturating_sub(nw), (105.0 * scale).round() as usize);
    let (rect, block, pixels): ((u32, u32, u32, u32), bool, Option<Vec<u8>>) = match (&scene.menu, &scene.notice) {
        (Some((mw, mh, menu)), notice) if (*mw, *mh) == (fw, fh) => {
            let mut img = menu.clone();
            if let Some((_, nw, nh, px)) = notice {
                let (x0, y0) = notice_at(*nw);
                blend_into(&mut img, fw as usize, fh as usize, px, *nw, *nh, x0, y0);
            }
            ((0, 0, fw, fh), true, Some(img))
        }
        (Some(_), _) => ((0, 0, 0, 0), true, None), // wrong size: re-rendered by the caller
        (None, Some((_, nw, nh, px))) => {
            let (x0, y0) = notice_at(*nw);
            let (w, h) = ((*nw).min(fw as usize - x0.min(fw as usize)), (*nh).min((fh as usize).saturating_sub(y0)));
            let mut img = vec![0u8; w * h * 4];
            for y in 0..h {
                img[y * w * 4..(y + 1) * w * 4].copy_from_slice(&px[y * nw * 4..y * nw * 4 + w * 4]);
            }
            ((x0 as u32, y0 as u32, w as u32, h as u32), false, Some(img))
        }
        (None, None) => ((0, 0, 0, 0), false, None),
    };
    // Sequence lock: odd while writing.
    let seq = hdr.seq.load(Relaxed);
    hdr.seq.store(seq.wrapping_add(1) | 1, Release);
    std::sync::atomic::fence(Release);
    if let Some(px) = pixels {
        unsafe { std::ptr::copy_nonoverlapping(px.as_ptr(), (game.view + HEADER) as *mut u8, px.len().min(SIZE - HEADER)) };
    }
    hdr.x.store(rect.0, Relaxed);
    hdr.y.store(rect.1, Relaxed);
    hdr.w.store(rect.2, Relaxed);
    hdr.h.store(rect.3, Relaxed);
    hdr.block_input.store(block as u32, Relaxed);
    hdr.seq.store((seq.wrapping_add(1) | 1).wrapping_add(1), Release);
}

#[allow(clippy::too_many_arguments)]
fn blend_into(dst: &mut [u8], dw: usize, dh: usize, src: &[u8], sw: usize, sh: usize, x0: usize, y0: usize) {
    for y in 0..sh.min(dh.saturating_sub(y0)) {
        for x in 0..sw.min(dw.saturating_sub(x0)) {
            let s = &src[(y * sw + x) * 4..][..4];
            let d = &mut dst[((y0 + y) * dw + x0 + x) * 4..][..4];
            let a = s[3] as u32;
            for k in 0..4 {
                d[k] = (s[k] as u32 + d[k] as u32 * (255 - a) / 255) as u8;
            }
        }
    }
}

/// Opens the menu in the game `pid`; false if it can't be drawn there.
pub fn open_menu(pid: u32) -> bool {
    match ensure(pid) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("in-game menu: {e:#}");
            false
        }
    }
}

/// Shows (or, with None, closes) the menu, rendered at `frame_size()`.
pub fn set_menu(menu: Option<(u32, u32, Vec<u8>)>) {
    SCENE.lock().menu = menu;
    publish();
}

/// Shows a notification in the game in front if it's one we draw in, and
/// returns true; false: show it the usual way.
pub fn notice(n: &Notice) -> bool {
    let Some(pid) = target() else { return false };
    // Injecting can take a moment: not on the caller's thread.
    let n = n.clone();
    std::thread::spawn(move || {
        if let Err(e) = ensure(pid) {
            tracing::warn!("in-game notification: {e:#}");
            crate::notify_outside(n);
            return;
        }
        let (_, fh) = frame_size();
        let (w, h, px) = runitback_overlay::snapshot(&n, fh as f32 / 1080.0);
        let id = NOTICE_ID.fetch_add(1, Relaxed) + 1;
        SCENE.lock().notice = Some((id, w, h, px));
        publish();
        std::thread::sleep(Duration::from_secs_f32(runitback_overlay::hold_seconds() + 0.5));
        let mut scene = SCENE.lock();
        if scene.notice.as_ref().is_some_and(|n| n.0 == id) {
            scene.notice = None;
            drop(scene);
            publish();
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_exports_like_getprocaddress() {
        // Our own 64-bit kernel32, checked against the loader's answer.
        let dir = std::env::var("SystemRoot").unwrap() + r"\System32\kernel32.dll";
        let file = std::fs::read(&dir).unwrap();
        let (rva, forwarded) = export_rva(&file, "LoadLibraryW").unwrap();
        assert!(!forwarded);
        unsafe {
            let base = GetModuleHandleW(w!("kernel32.dll")).unwrap().0 as usize;
            let real = GetProcAddress(GetModuleHandleW(w!("kernel32.dll")).unwrap(), s!("LoadLibraryW")).unwrap() as usize;
            assert_eq!(base + rva as usize, real);
        }
        assert!(export_rva(&file, "NoSuchFunction").is_none());
        // The 32-bit one parses too.
        let wow = std::env::var("SystemRoot").unwrap() + r"\SysWOW64\kernel32.dll";
        assert!(export_rva(&std::fs::read(wow).unwrap(), "LoadLibraryW").is_some());
    }

    #[test]
    fn anti_cheat_games_are_refused() {
        assert!(BLOCKED_EXES.contains(&"cs2.exe") && BLOCKED_EXES.contains(&"valorant-win64-shipping.exe"));
        assert!(BLOCKED_EXES.iter().all(|e| *e == e.to_lowercase()));
        assert!(BLOCKED_MODULES.iter().all(|e| *e == e.to_lowercase()));
        // RunItBack itself isn't on any list.
        assert!(blocked(std::process::id()).is_none());
    }

    #[test]
    fn notice_blends_into_menu_corner() {
        let (dw, dh) = (4, 2);
        let mut dst = vec![0u8; dw * dh * 4];
        blend_into(&mut dst, dw, dh, &[10, 20, 30, 255, 1, 1, 1, 255], 2, 1, 3, 1);
        assert_eq!(&dst[(dw + 3) * 4..][..4], &[10, 20, 30, 255], "first pixel lands at (3,1)");
        assert_eq!(dst.iter().filter(|&&b| b != 0).count(), 4, "the second is off the edge");
    }
}

#[cfg(test)]
mod wow64_probe {
    use super::*;

    /// LoadLibraryW as found in a running 32-bit process, against the
    /// address a 32-bit PowerShell reports for it.
    #[test]
    #[ignore]
    fn load_library_in_32_bit_process() {
        let ps = std::env::var("SystemRoot").unwrap() + r"\SysWOW64\WindowsPowerShell\v1.0\powershell.exe";
        let script = r#"Add-Type -Namespace P -Name K -MemberDefinition '[DllImport("kernel32.dll")] public static extern System.IntPtr GetModuleHandle(string n); [DllImport("kernel32.dll")] public static extern System.IntPtr GetProcAddress(System.IntPtr h, string n);'; [P.K]::GetProcAddress([P.K]::GetModuleHandle('kernel32.dll'), 'LoadLibraryW').ToInt64(); Start-Sleep 5"#;
        let mut child = std::process::Command::new(ps).args(["-NoProfile", "-Command", script]).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        let real: usize = line.trim().parse().unwrap();
        let h = open(child.id()).unwrap();
        for (p, base) in modules_of(h, LIST_MODULES_32BIT).unwrap().iter().filter(|(p, _)| p.to_string_lossy().to_lowercase().contains("kernel")) {
            eprintln!("{} {base:#x}", p.display());
        }
        let ours = load_library_32(h).unwrap();
        let _ = child.kill();
        assert_eq!(ours, real, "ours {ours:#x} real {real:#x}");
    }
}
