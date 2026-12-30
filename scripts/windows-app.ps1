# Builds the installer for Windows. Needs Inno Setup 6: https://jrsoftware.org/isdl.php
$ErrorActionPreference = "Stop"
Set-Location "$PSScriptRoot\.."

# Includes Microsoft's runtime, which not every computer has.
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release --locked
if ($LASTEXITCODE) { throw "The build failed" }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"')[0].Matches.Groups[1].Value
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Qp "/DVersion=$version" assets\windows\setup.iss
if ($LASTEXITCODE) { throw "The installer could not be made" }
Write-Output "Built target\release\Orbit-Music-$version-windows-x64-setup.exe"
