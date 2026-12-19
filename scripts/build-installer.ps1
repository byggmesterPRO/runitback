# Builds RunItBack-Setup-<version>.exe into target\installer: the app, both
# in-game hooks (64- and 32-bit) and ffmpeg, packed with Inno Setup 6.
#   scripts\build-installer.ps1 [-FFmpeg <path to ffmpeg.exe>]
# ffmpeg must be 8.0 or newer (it has gfxcapture); the default is the one on PATH.
param([string]$FFmpeg = (Get-Command ffmpeg -ErrorAction Stop).Source)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

cargo build --release --locked
if ($LASTEXITCODE) { throw 'cargo build failed' }
& "$PSScriptRoot\build-hook32.ps1"
if ($LASTEXITCODE) { throw '32-bit hook build failed' }

$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 not found (winget install JRSoftware.InnoSetup)' }
& $iscc "/DAppVersion=$version" "/DFFmpeg=$FFmpeg" installer\runitback.iss
if ($LASTEXITCODE) { throw 'ISCC failed' }
$out = "target\installer\RunItBack-Setup-$version.exe"
"$out  $((Get-FileHash $out -Algorithm SHA256).Hash.ToLower())"
