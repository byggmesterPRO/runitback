//! "Start program on system startup?": the per-user Run key, which is
//! Windows' version of the XDG autostart entry GSR writes. Started that way
//! the program runs in the background (`--startup`) until its hotkey.

use std::os::windows::process::CommandExt;
use std::process::Command;

const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const NO_WINDOW: u32 = 0x0800_0000;

pub fn enabled() -> bool {
    Command::new("reg").args(["query", KEY, "/v", runitback_core::APP_NAME]).creation_flags(NO_WINDOW).output().is_ok_and(|o| o.status.success())
}

pub fn set(on: bool) -> Result<(), String> {
    let mut cmd = Command::new("reg");
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        cmd.args(["add", KEY, "/v", runitback_core::APP_NAME, "/t", "REG_SZ", "/f", "/d"]).arg(format!("\"{}\" --startup", exe.display()));
    } else {
        cmd.args(["delete", KEY, "/v", runitback_core::APP_NAME, "/f"]);
    }
    let out = cmd.creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}
