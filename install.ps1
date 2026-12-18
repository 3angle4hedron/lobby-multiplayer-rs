# Install lobby-multiplayer-rs on Windows from source.
# Requires Rust (https://rustup.rs); no Windows prebuilt binary is published yet.
# Copies lobby.exe into $PREFIX\bin (default %LOCALAPPDATA%\Programs\lobby) and the agent skill
# into $SKILLS_DIR (default %USERPROFILE%\.agents\skills\productivity\lobby-multiplayer-rs).
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$prefix = if ($env:PREFIX) { $env:PREFIX } else { Join-Path $env:LOCALAPPDATA "Programs\lobby" }
$skillsDir = if ($env:SKILLS_DIR) { $env:SKILLS_DIR } else { Join-Path $env:USERPROFILE ".agents\skills\productivity\lobby-multiplayer-rs" }

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "cargo not found: install Rust from https://rustup.rs and run again (no prebuilt Windows binary yet)"
}

cargo build --release --locked --manifest-path (Join-Path $here "Cargo.toml") --bin lobby
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

New-Item -ItemType Directory -Force -Path (Join-Path $prefix "bin") | Out-Null
Copy-Item -Force (Join-Path $here "target\release\lobby.exe") (Join-Path $prefix "bin\lobby.exe")
New-Item -ItemType Directory -Force -Path $skillsDir | Out-Null
Copy-Item -Force (Join-Path $here "skills\productivity\lobby-multiplayer-rs\SKILL.md") (Join-Path $skillsDir "SKILL.md")

Write-Host "installed: $(Join-Path $prefix 'bin\lobby.exe')"
Write-Host "installed: $skillsDir"
