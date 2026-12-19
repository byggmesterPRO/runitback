# Builds the 32-bit in-game hook (target\i686-pc-windows-msvc\release\runitback_hook.dll),
# for 32-bit games such as GTA San Andreas. The 64-bit one comes with a
# normal `cargo build --release`.
#
# Needs the i686 Rust standard library. Without rustup, it's downloaded
# once into .toolchain\i686 and used as the sysroot for this target only.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (rustc --version).Split(' ')[1]
$sysroot = Join-Path $root '.toolchain\i686'
$lib = Join-Path $sysroot 'lib\rustlib\i686-pc-windows-msvc'
if (-not (Get-Command rustup -ErrorAction SilentlyContinue) -and -not (Test-Path $lib)) {
    $tmp = Join-Path $root '.toolchain\dl'
    New-Item -ItemType Directory -Force $tmp | Out-Null
    $name = "rust-std-$version-i686-pc-windows-msvc"
    Invoke-WebRequest "https://static.rust-lang.org/dist/$name.tar.xz" -OutFile "$tmp\std.tar.xz"
    # Checked against the SHA-256 the Rust project publishes beside it.
    $want = ([Text.Encoding]::ASCII.GetString((Invoke-WebRequest "https://static.rust-lang.org/dist/$name.tar.xz.sha256" -UseBasicParsing).Content).Split(' ')[0]).Trim()
    if ((Get-FileHash "$tmp\std.tar.xz" -Algorithm SHA256).Hash -ne $want) { throw "SHA-256 mismatch for $name.tar.xz" }
    tar -xf "$tmp\std.tar.xz" -C $tmp
    New-Item -ItemType Directory -Force (Split-Path $lib) | Out-Null
    Copy-Item -Recurse "$tmp\$name\rust-std-i686-pc-windows-msvc\lib\rustlib\i686-pc-windows-msvc" (Split-Path $lib)
    Remove-Item -Recurse -Force $tmp
}
if (Test-Path $lib) { $env:RUSTFLAGS = "--sysroot=$sysroot" }
cargo build --release --locked -p runitback-hook --target i686-pc-windows-msvc
