param(
  [string]$TrunkExe = "trunk"
)
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path

Write-Host "[1/4] Building OpenLauncher UI (Leptos WASM)..." -ForegroundColor Cyan
Push-Location "$Root\crates\ui"
& $TrunkExe build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host "[2/4] Building OpenLauncher Setup UI (Leptos WASM)..." -ForegroundColor Cyan
Push-Location "$Root\crates\installer-ui"
& $TrunkExe build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host "[3/4] Building OpenLauncher.exe (Tauri v2 + ol-core)..." -ForegroundColor Cyan
Push-Location $Root
cargo build --release -p ol-app
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }

$LauncherExe = "$Root\target\release\OpenLauncher.exe"
if (-not (Test-Path $LauncherExe)) {
  Pop-Location
  throw "OpenLauncher.exe not found at $LauncherExe"
}

Write-Host "[4/4] Building OpenLauncher-Setup.exe (embedded payload)..." -ForegroundColor Cyan
$env:OL_PAYLOAD_EXE = $LauncherExe
cargo build --release -p ol-installer
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

New-Item -ItemType Directory -Force -Path "$Root\dist" | Out-Null
Copy-Item "$Root\target\release\OpenLauncher.exe" "$Root\dist\OpenLauncher.exe" -Force
Copy-Item "$Root\target\release\OpenLauncher-Setup.exe" "$Root\dist\OpenLauncher-Setup.exe" -Force
if (Test-Path "$Root\target\release\WebView2Loader.dll") {
  Copy-Item "$Root\target\release\WebView2Loader.dll" "$Root\dist\WebView2Loader.dll" -Force
}

Get-ChildItem "$Root\dist" | Select-Object Name, Length, LastWriteTime
