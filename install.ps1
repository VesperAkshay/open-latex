# open-latex one-command installer for Windows (PowerShell)
# Usage: irm https://raw.githubusercontent.com/VesperAkshay/open-latex/main/install.ps1 | iex

$ErrorActionPreference = "Stop"

$Repo = "VesperAkshay/open-latex"
$InstallDir = Join-Path $env:USERPROFILE ".open-latex\bin"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

$ZipUrl = "https://github.com/$Repo/releases/latest/download/open-latex-x86_64-pc-windows-msvc.zip"
$TmpZip = Join-Path $env:TEMP "open-latex-windows.zip"

Write-Host "==> Installing open-latex into $InstallDir..." -ForegroundColor Cyan

$Downloaded = $false
try {
    Invoke-WebRequest -Uri $ZipUrl -OutFile $TmpZip -UseBasicParsing
    Expand-Archive -Path $TmpZip -DestinationPath $InstallDir -Force
    Remove-Item $TmpZip -Force -ErrorAction SilentlyContinue
    $Downloaded = $true
} catch {
    Write-Host "No prebuilt release found yet; falling back to cargo install..." -ForegroundColor Yellow
}

if (-not $Downloaded) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "Could not download prebuilt binary and Rust (cargo) is not installed. Install Rust from https://rustup.rs"
    }
    cargo install --git "https://github.com/$Repo.git" --force
    $Bin = "open-latex"
} else {
    $Bin = Join-Path $InstallDir "open-latex.exe"
    # Ensure install dir is on User PATH
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($UserPath -notlike "*$InstallDir*") {
        [Environment]::SetEnvironmentVariable("Path", "$UserPath;$InstallDir", "User")
        $env:Path = "$env:Path;$InstallDir"
        Write-Host "Added $InstallDir to your User PATH." -ForegroundColor Green
    }
}

Write-Host "==> Installing Tectonic compiler..." -ForegroundColor Cyan
& $Bin setup

Write-Host "==> Pre-caching common LaTeX .sty packages (happens once)..." -ForegroundColor Cyan
& $Bin warmup

Write-Host "==> Running health check..." -ForegroundColor Cyan
& $Bin doctor

Write-Host "`nDone! Try:" -ForegroundColor Green
Write-Host "  open-latex init my-resume --template resume"
Write-Host "  cd my-resume; open-latex serve"
