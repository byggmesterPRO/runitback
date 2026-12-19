// The exe's icon (Explorer, the taskbar, the installer's shortcuts).
fn main() {
    println!("cargo:rerun-if-changed=assets/runitback.rc");
    println!("cargo:rerun-if-changed=assets/runitback.ico");
    embed_resource::compile("assets/runitback.rc", embed_resource::NONE).manifest_optional().unwrap();
}
