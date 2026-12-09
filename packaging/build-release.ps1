# Builds the two downloads in dist\: JustPlay-portable.zip and JustPlay-Setup.exe.
# Run from the repository root:  .\packaging\build-release.ps1
# Without Visual Studio's C++ tools: -Gnu builds with build-gnu.ps1, and -ResourcesFrom takes the
# icon and version details from a released JustPlay.exe (the GNU build can't compile them).
param([switch]$Gnu, [string]$ResourcesFrom)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

# Runs an outside program. Windows PowerShell treats anything it writes to stderr (cargo's
# progress, for one) as an error under 'Stop', so its exit code is what counts.
function Invoke-Tool([string]$what, [scriptblock]$command) {
  $ErrorActionPreference = 'Continue'
  & $command 2>&1 | ForEach-Object { "$_" } | Write-Host
  if ($LASTEXITCODE -ne 0) { throw "$what failed (exit code $LASTEXITCODE)" }
}

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
Write-Host "JustPlay $version"

# The driver installers, built into JustPlay.exe (build.rs embeds them, so the launcher can
# install them itself): ViGEmBus (virtual Xbox controller) and HidHide (hides the real
# controller while it is emulated). Both must carry Nefarius' valid signature.
foreach ($driver in @(
    @{ Name = 'ViGEmBus'; Tag = 'v1.22.0'; Repo = 'nefarius/ViGEmBus'; File = 'ViGEmBus_1.22.0_x64_x86_arm64.exe' },
    @{ Name = 'HidHide'; Tag = 'v1.5.230.0'; Repo = 'nefarius/HidHide'; File = 'HidHide_1.5.230_x64.exe' })) {
  $installer = Join-Path $root "packaging\redist\$($driver.File)"
  if (-not (Test-Path $installer)) {
    New-Item -ItemType Directory -Force (Split-Path $installer) | Out-Null
    Invoke-Tool "$($driver.Name) download" {
      gh release download $driver.Tag -R $driver.Repo -p $driver.File -D (Split-Path $installer)
    }
  }
  $signature = Get-AuthenticodeSignature $installer
  if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'Nefarius') {
    throw "$($driver.Name) installer signature is not valid: $($signature.Status)"
  }
}

if ($Gnu) {
  Invoke-Tool 'GNU build' { powershell -ExecutionPolicy Bypass -File (Join-Path $root 'build-gnu.ps1') }
  $built = 'target\x86_64-pc-windows-gnu\release'
} else {
  Invoke-Tool 'cargo build' { cargo build --release }
  $built = 'target\release'
}

# The files both downloads contain.
$stage = Join-Path $root 'dist\JustPlay'
Remove-Item (Join-Path $root 'dist') -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stage | Out-Null
Copy-Item "$built\game-launcher.exe" (Join-Path $stage 'JustPlay.exe')
Copy-Item vendor\SDL3\lib\x64\SDL3.dll $stage
if ($ResourcesFrom) {
  & (Join-Path $root 'tools\copy-exe-resources.ps1') -From $ResourcesFrom -To (Join-Path $stage 'JustPlay.exe') -Version $version
}
Copy-Item LICENSE (Join-Path $stage 'LICENSE.txt')
Copy-Item packaging\README.txt $stage
# ViGEmBus and HidHide are built into JustPlay.exe: their licenses go with it.
Copy-Item packaging\ViGEmBus-LICENSE.txt $stage
Copy-Item packaging\HidHide-LICENSE.txt $stage

# Notices for what is built into JustPlay.exe and shipped beside it.
$notices = New-Object System.Collections.Generic.List[string]
$notices.Add("Third-party software in JustPlay - Game Launcher $version")
$notices.Add("=" * 60)
$notices.Add("")
$notices.Add("Slint (user interface), used under the Slint Royalty-free License 2.0:")
$notices.Add("https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md")
$notices.Add("Made with Slint: https://slint.dev")
$notices.Add("")
$notices.Add("SDL3 (controllers), SDL3.dll, zlib license:")
$notices.Add("")
$notices.AddRange([string[]](Get-Content vendor\SDL3\LICENSE.txt))
$notices.Add("")
$notices.Add("Rust libraries compiled into JustPlay.exe, with their licenses (texts at crates.io):")
$notices.Add("")
$ErrorActionPreference = 'Continue'
$metadata = cargo metadata --format-version 1 --locked 2>$null | ConvertFrom-Json
$ErrorActionPreference = 'Stop'
if (-not $metadata) { throw "cargo metadata failed" }
$metadata.packages |
  Where-Object { $_.name -ne 'game-launcher' } |
  Sort-Object name |
  ForEach-Object { $notices.Add(("  {0} {1}  ({2})" -f $_.name, $_.version, $_.license)) }
Set-Content (Join-Path $stage 'THIRD-PARTY-NOTICES.txt') $notices -Encoding utf8

# Portable download.
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath (Join-Path $root 'dist\JustPlay-portable.zip')

# Installer.
$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
  Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 is not installed (winget install JRSoftware.InnoSetup)" }
Invoke-Tool 'Inno Setup' { & $iscc /Q "/DAppVersion=$version" packaging\installer.iss }

Get-ChildItem dist -File | ForEach-Object { "{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
