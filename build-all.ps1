param(
  [string]$TrunkExe = "trunk",
  [string]$WebView2Bootstrapper = "",
  [switch]$SkipWebView2Download
)
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$ReleaseDir = "$Root\target\release"

Write-Host "[1/6] Building OpenLauncher UI (Leptos WASM)..." -ForegroundColor Cyan
Push-Location "$Root\crates\ui"
& $TrunkExe build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host "[2/6] Building OpenLauncher Setup UI (Leptos WASM)..." -ForegroundColor Cyan
Push-Location "$Root\crates\installer-ui"
& $TrunkExe build --release
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host "[3/6] Building OpenLauncher.exe (Tauri v2 + ol-core)..." -ForegroundColor Cyan
Push-Location $Root
cargo build --release -p ol-app
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }

$LauncherExe = "$ReleaseDir\OpenLauncher.exe"
if (-not (Test-Path $LauncherExe)) {
  Pop-Location
  throw "OpenLauncher.exe not found at $LauncherExe"
}

Write-Host "[4/6] Building OpenLauncher-Setup-UI.exe (Tauri v2 setup wizard)..." -ForegroundColor Cyan
$env:OL_SKIP_EMBED_PAYLOAD = "1"
try {
  cargo build --release -p ol-installer
  if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
} finally {
  Remove-Item Env:OL_SKIP_EMBED_PAYLOAD -ErrorAction SilentlyContinue
}

$SetupUiExe = "$ReleaseDir\OpenLauncher-Setup-UI.exe"
if (-not (Test-Path $SetupUiExe)) {
  Pop-Location
  throw "OpenLauncher-Setup-UI.exe not found at $SetupUiExe"
}

Write-Host "[5/6] Preparing Microsoft Edge WebView2 Evergreen Bootstrapper..." -ForegroundColor Cyan
$Wv2Path = if ($WebView2Bootstrapper) { $WebView2Bootstrapper } else { "$ReleaseDir\MicrosoftEdgeWebview2Setup.exe" }
if (-not $SkipWebView2Download) {
  $NeedDownload = $true
  if (Test-Path $Wv2Path) {
    $ExistingSize = (Get-Item $Wv2Path).Length
    $ExistingSig = Get-AuthenticodeSignature $Wv2Path
    if ($ExistingSize -ge 500000 -and $ExistingSig.Status -eq 'Valid' -and $ExistingSig.SignerCertificate.Subject -like '*Microsoft*') {
      $NeedDownload = $false
      Write-Host "Using cached verified WebView2 bootstrapper: $Wv2Path" -ForegroundColor DarkGray
    }
  }
  if ($NeedDownload) {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -OutFile $Wv2Path -UseBasicParsing
    $Size = (Get-Item $Wv2Path).Length
    if ($Size -lt 500000) {
      Pop-Location
      throw "Downloaded WebView2 bootstrapper is unexpectedly small ($Size bytes)"
    }
    $Sig = Get-AuthenticodeSignature $Wv2Path
    if ($Sig.Status -ne 'Valid' -or $Sig.SignerCertificate.Subject -notlike '*Microsoft*') {
      Pop-Location
      throw "WebView2 bootstrapper signature validation failed: $($Sig.Status) / $($Sig.SignerCertificate.Subject)"
    }
  }
}

Write-Host "[6/6] Building OpenLauncher-Setup.exe (native Win32 bootstrapper + embedded payload)..." -ForegroundColor Cyan
$env:OL_SETUP_UI_EXE = $SetupUiExe
$env:OL_PAYLOAD_EXE = $LauncherExe
$LoaderPath = "$ReleaseDir\WebView2Loader.dll"
if (Test-Path $LoaderPath) {
  $env:OL_WEBVIEW2_LOADER = $LoaderPath
} else {
  Remove-Item Env:OL_WEBVIEW2_LOADER -ErrorAction SilentlyContinue
}
if ((Test-Path $Wv2Path) -and ($WebView2Bootstrapper -or -not $SkipWebView2Download)) {
  $env:OL_WEBVIEW2_BOOTSTRAPPER = $Wv2Path
} else {
  Remove-Item Env:OL_WEBVIEW2_BOOTSTRAPPER -ErrorAction SilentlyContinue
}
try {
  cargo build --release -p ol-bootstrap
  if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
} finally {
  Remove-Item Env:OL_SETUP_UI_EXE -ErrorAction SilentlyContinue
  Remove-Item Env:OL_PAYLOAD_EXE -ErrorAction SilentlyContinue
  Remove-Item Env:OL_WEBVIEW2_LOADER -ErrorAction SilentlyContinue
  Remove-Item Env:OL_WEBVIEW2_BOOTSTRAPPER -ErrorAction SilentlyContinue
}
Pop-Location

$DistDir = "$Root\dist"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
Copy-Item "$ReleaseDir\OpenLauncher.exe" "$DistDir\OpenLauncher.exe" -Force
Copy-Item "$ReleaseDir\OpenLauncher-Setup.exe" "$DistDir\OpenLauncher-Setup.exe" -Force
if (Test-Path $LoaderPath) {
  Copy-Item $LoaderPath "$DistDir\WebView2Loader.dll" -Force
}

Get-ChildItem $DistDir | Select-Object Name, Length, LastWriteTime
