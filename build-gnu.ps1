# Builds JustPlay with Rust's GNU toolchain (no Visual Studio needed): tests first, then the
# release exe in target\x86_64-pc-windows-gnu\release. The exe has no icon (rc.exe is a
# Windows SDK tool); with Visual Studio's C++ tools installed, use plain `cargo build --release`.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$toolchain = 'stable-x86_64-pc-windows-gnu'
$selfContained = "$env:USERPROFILE\.rustup\toolchains\$toolchain\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained"
$env:Path = "$selfContained;$env:USERPROFILE\.cargo\bin;$env:Path"

# The bundled dlltool needs an assembler the toolchain lacks: use the shim in tools\dlltool-shim
# (the original is kept as dlltool-gnu.exe).
Write-Host "=== Installing the dlltool shim ===" -ForegroundColor Cyan
rustc "+$toolchain" -O tools\dlltool-shim\main.rs -o tools\dlltool-shim\dlltool.exe
if ($LASTEXITCODE -ne 0) { Write-Host "dlltool shim failed to build" -ForegroundColor Red; exit 1 }
if (-not (Test-Path "$selfContained\dlltool-gnu.exe")) {
  Copy-Item "$selfContained\dlltool.exe" "$selfContained\dlltool-gnu.exe"
}
Copy-Item tools\dlltool-shim\dlltool.exe "$selfContained\dlltool.exe" -Force

# winapi links "runtimeobject" (WinRT strings and activation, exported by combase.dll), which
# full MinGW installs ship but Rust's bundled set lacks: make it from runtimeobject.def.
$mingwLibs = "$env:USERPROFILE\.rustup\toolchains\$toolchain\lib\rustlib\x86_64-pc-windows-gnu\lib\self-contained"
if (-not (Test-Path "$mingwLibs\libruntimeobject.a")) {
  & tools\dlltool-shim\dlltool.exe -d tools\dlltool-shim\runtimeobject.def -D combase.dll -l "$mingwLibs\libruntimeobject.a"
  if ($LASTEXITCODE -ne 0) { Write-Host "could not make libruntimeobject.a" -ForegroundColor Red; exit 1 }
}

Write-Host "=== Running tests ===" -ForegroundColor Cyan
cargo "+$toolchain" test --offline --target x86_64-pc-windows-gnu
if ($LASTEXITCODE -ne 0) { Write-Host "TESTS FAILED (exit $LASTEXITCODE)" -ForegroundColor Red; exit 1 }

Write-Host "=== Building release exe (takes a few minutes) ===" -ForegroundColor Cyan
cargo "+$toolchain" build --release --offline --target x86_64-pc-windows-gnu
if ($LASTEXITCODE -ne 0) { Write-Host "BUILD FAILED (exit $LASTEXITCODE)" -ForegroundColor Red; exit 1 }

Get-Item target\x86_64-pc-windows-gnu\release\game-launcher.exe | Select-Object FullName, Length, LastWriteTime
Write-Host "=== DONE ===" -ForegroundColor Green
