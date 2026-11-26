#Requires -Version 5.1
$ErrorActionPreference = "Stop"

$Repo = "Datdaocong/agent-theme-studio"
$InstallDir = Join-Path $env:LOCALAPPDATA "AgentTheme"
$ZipPath = Join-Path $env:TEMP "agent-theme-windows-x64.zip"

Write-Host "[AgentTheme Studio] Fetching latest release from https://github.com/$Repo ..." -ForegroundColor Cyan
$ReleaseUrl = "https://api.github.com/repos/$Repo/releases/latest"
$Headers = @{ "User-Agent" = "agent-theme-studio-installer" }

try {
    $Release = Invoke-RestMethod -Uri $ReleaseUrl -Headers $Headers -TimeoutSec 15
    $Asset = $Release.assets | Where-Object { $_.name -eq "agent-theme-windows-x64.zip" } | Select-Object -First 1
    if ($Asset) {
        $DownloadUrl = $Asset.browser_download_url
    } else {
        $DownloadUrl = "https://github.com/$Repo/releases/latest/download/agent-theme-windows-x64.zip"
    }
} catch {
    $DownloadUrl = "https://github.com/$Repo/releases/latest/download/agent-theme-windows-x64.zip"
}

Write-Host "[AgentTheme Studio] Downloading $DownloadUrl ..." -ForegroundColor Cyan
Invoke-WebRequest -Uri $DownloadUrl -OutFile $ZipPath -UseBasicParsing

if (-not (Test-Path $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
}

Write-Host "[AgentTheme Studio] Extracting to $InstallDir ..." -ForegroundColor Cyan
Expand-Archive -Path $ZipPath -DestinationPath $InstallDir -Force
Remove-Item -Path $ZipPath -Force -ErrorAction SilentlyContinue

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $UserPath) { $UserPath = "" }
$PathParts = $UserPath -split ";" | Where-Object { $_ -ne "" }
if ($PathParts -notcontains $InstallDir) {
    $NewPath = (($PathParts + $InstallDir) -join ";")
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    $env:Path = "$env:Path;$InstallDir"
    Write-Host "[AgentTheme Studio] Added '$InstallDir' to User PATH." -ForegroundColor Green
}

$ExePath = Join-Path $InstallDir "agent-theme.exe"
if (-not (Test-Path $ExePath)) {
    $Found = Get-ChildItem -Path $InstallDir -Filter "agent-theme.exe" -Recurse | Select-Object -First 1
    if ($Found) { $ExePath = $Found.FullName }
}

Write-Host "[AgentTheme Studio] Running '$ExePath --install' ..." -ForegroundColor Cyan
& $ExePath --install

Write-Host ""
Write-Host "✓ AgentTheme Studio installed successfully for Google Antigravity!" -ForegroundColor Green
Write-Host "  • Press Ctrl + Shift + T inside Antigravity to open the Floating Settings Drawer." -ForegroundColor Gray
Write-Host "  • Or type a prompt in chat: Apply theme image=`"C:\path\to\wallpaper.jpg`" preset=sharp-dark" -ForegroundColor Gray
