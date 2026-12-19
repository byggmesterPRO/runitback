//! Global hotkeys: `RegisterHotKey` on a thread of their own with its own
//! message loop, so a busy or hung UI never delays "save replay".

use std::sync::Arc;

use runitback_core::Command;
use runitback_core::hotkey::Hotkey;
use parking_lot::Mutex;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY};

pub struct Hotkeys {
    thread: u32,
    wanted: Arc<Mutex<Vec<(Hotkey, Command)>>>,
    failed: Arc<Mutex<Vec<Hotkey>>>,
}

impl Hotkeys {
    pub fn spawn(on: impl Fn(Command) + Send + 'static) -> Self {
        let wanted: Arc<Mutex<Vec<(Hotkey, Command)>>> = Arc::default();
        let failed: Arc<Mutex<Vec<Hotkey>>> = Arc::default();
        let (tx, rx) = crossbeam_channel::bounded(1);
        let (w, f) = (wanted.clone(), failed.clone());
        std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                // Creates this thread's message queue before anyone posts to it.
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let _ = tx.send(GetCurrentThreadId());
                let mut live: Vec<Command> = Vec::new();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_HOTKEY {
                        if let Some(&c) = live.get(msg.wParam.0) {
                            tracing::info!(?c, "hotkey");
                            on(c);
                        }
                    } else if msg.message == WM_APP {
                        for id in 0..live.len() {
                            let _ = UnregisterHotKey(None, id as i32);
                        }
                        live.clear();
                        let mut failed = f.lock();
                        failed.clear();
                        for (h, c) in w.lock().iter() {
                            let mods = HOT_KEY_MODIFIERS(h.mods) | MOD_NOREPEAT;
                            if RegisterHotKey(None, live.len() as i32, mods, h.vk).is_err() {
                                tracing::warn!("hotkey {h} is taken by another program");
                                failed.push(*h);
                            }
                            live.push(*c);
                        }
                    }
                }
            })
            .expect("spawn hotkey thread");
        Self { thread: rx.recv().unwrap_or(0), wanted, failed }
    }

    /// Replaces every binding.
    pub fn set(&self, bindings: Vec<(Hotkey, Command)>) {
        *self.wanted.lock() = bindings;
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0));
        }
    }

    /// Hotkeys another program already owns (from the last `set`).
    pub fn failed(&self) -> Vec<Hotkey> {
        self.failed.lock().clone()
    }
}
