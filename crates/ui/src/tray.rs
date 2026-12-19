//! The notification-area icon, as gpu-screen-recorder-ui's tray
//! (`src/Tray/Tray.cpp`): "Show the UI" / "Hide the UI" and "Quit", with its
//! idle, recording and paused icons.

use runitback_core::Status;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    ShowHide,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    show_hide: MenuItem,
    shown: Option<(bool, u8)>,
}

fn load(png: &[u8]) -> Option<Icon> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

const IDLE: &[u8] = include_bytes!("../assets/gsr/tray_idle.png");
const RECORDING: &[u8] = include_bytes!("../assets/gsr/tray_recording.png");
const PAUSED: &[u8] = include_bytes!("../assets/gsr/tray_paused.png");

impl Tray {
    pub fn new() -> anyhow::Result<Self> {
        let show_hide = MenuItem::with_id("show-hide", "Show the UI", true, None);
        let menu = Menu::new();
        menu.append_items(&[&show_hide, &MenuItem::with_id("quit", "Quit", true, None)])?;
        let mut b = TrayIconBuilder::new().with_menu(Box::new(menu)).with_menu_on_left_click(false).with_tooltip(runitback_core::APP_NAME);
        if let Some(i) = load(IDLE) {
            b = b.with_icon(i);
        }
        Ok(Self { icon: b.build()?, show_hide, shown: None })
    }

    pub fn sync(&mut self, status: &Status, ui_visible: bool) {
        let rec = status.recording.as_ref();
        let state = if rec.is_some_and(|r| r.paused_since.is_some()) {
            2
        } else if rec.is_some() || status.replay.is_some() || status.streaming.is_some() {
            1
        } else {
            0
        };
        if self.shown == Some((ui_visible, state)) {
            return;
        }
        self.show_hide.set_text(if ui_visible { "Hide the UI" } else { "Show the UI" });
        let _ = self.icon.set_icon(load([IDLE, RECORDING, PAUSED][state as usize]));
        self.shown = Some((ui_visible, state));
    }

    /// Clicks since the last call; a left click on the icon shows/hides the UI.
    pub fn actions(&self) -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                out.push(TrayAction::ShowHide);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match ev.id.0.as_str() {
                "show-hide" => out.push(TrayAction::ShowHide),
                "quit" => out.push(TrayAction::Quit),
                _ => {}
            }
        }
        out
    }
}
