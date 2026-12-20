[CmdletBinding()]
param(
    [string]$ExePath,
    [switch]$ApplyGlazeConfig,
    [switch]$AutoStart,
    [ValidateSet('en', 'vi')]
    [string]$Language = 'en'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:USERPROFILE '.config\frostbar'
$exeDst = Join-Path $installDir 'frostbar.exe'
$cfgDst = Join-Path $installDir 'config.json'
$switchSrc = Join-Path $PSScriptRoot 'switch-mode.ps1'
$switchDst = Join-Path $installDir 'switch-mode.ps1'

New-Item -ItemType Directory -Path $installDir -Force | Out-Null

# Resolve or build frostbar.exe
if (-not $ExePath) {
    $releaseBin = Join-Path $repoRoot 'target\release\frostbar.exe'
    $adjacentBin = Join-Path $repoRoot 'frostbar.exe'
    $manifest = Join-Path $repoRoot 'Cargo.toml'

    if (Test-Path -LiteralPath $adjacentBin -PathType Leaf) {
        $ExePath = $adjacentBin
    } elseif (Test-Path -LiteralPath $releaseBin -PathType Leaf) {
        $ExePath = $releaseBin
    } elseif (Test-Path -LiteralPath $manifest -PathType Leaf) {
        Write-Host 'Building frostbar release binary (single-job for low RAM)...' -ForegroundColor Cyan
        & cargo build -j 1 --release --manifest-path $manifest
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed (exit $LASTEXITCODE)" }
        $ExePath = $releaseBin
    } else {
        throw 'Could not locate frostbar.exe. Pass -ExePath <path> or run from the repo root.'
    }
}

if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
    throw "Executable not found: $ExePath"
}

# Stop existing frostbar gracefully before replacing
$wasRunning = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue).Count -gt 0
if ($wasRunning) {
    Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue | ForEach-Object {
        try { [void]$_.CloseMainWindow() } catch {}
    }
    Start-Sleep -Milliseconds 400
    Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue | Stop-Process -Force
}

Copy-Item -LiteralPath $ExePath -Destination $exeDst -Force
Write-Host "[OK] Installed $exeDst" -ForegroundColor Green

if (Test-Path -LiteralPath $switchSrc -PathType Leaf) {
    Copy-Item -LiteralPath $switchSrc -Destination $switchDst -Force
    Write-Host "[OK] Installed $switchDst" -ForegroundColor Green
}

if (-not (Test-Path -LiteralPath $cfgDst -PathType Leaf)) {
    $defaultCfg = @{
        language = $Language
        font_family = 'JetBrainsMono NF'
        wallpaper_dir = ''
        hide_taskbar = $true
        glazewm_port = 6123
        bar_height = 32
        bar_offset_y = 6
        visualizer_enabled = $true
    } | ConvertTo-Json -Depth 3
    [System.IO.File]::WriteAllText($cfgDst, $defaultCfg + "`n", (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "[OK] Created $cfgDst" -ForegroundColor Green
} else {
    Write-Host "[SKIP] Keeping existing $cfgDst" -ForegroundColor DarkGray
}

if ($ApplyGlazeConfig) {
    $presetGlaze = Join-Path $repoRoot 'presets\glazewm\config.yaml'
    if (-not (Test-Path -LiteralPath $presetGlaze -PathType Leaf)) {
        throw "Preset GlazeWM config not found: $presetGlaze"
    }
    $glazeDir = Join-Path $env:USERPROFILE '.glzr\glazewm'
    $glazeDst = Join-Path $glazeDir 'config.yaml'
    New-Item -ItemType Directory -Path $glazeDir -Force | Out-Null

    if (Test-Path -LiteralPath $glazeDst -PathType Leaf) {
        $bak = "$glazeDst.bak-$(Get-Date -Format 'yyyyMMdd-HHmmss')"
        Copy-Item -LiteralPath $glazeDst -Destination $bak -Force
        Write-Host "[BACKUP] $bak" -ForegroundColor DarkGray
    }

    $profileForward = $env:USERPROFILE.Replace('\', '/')
    $yaml = [System.IO.File]::ReadAllText($presetGlaze).Replace('%USERPROFILE%', $profileForward)
    [System.IO.File]::WriteAllText($glazeDst, $yaml, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "[OK] Applied GlazeWM preset to $glazeDst" -ForegroundColor Green
}

if ($AutoStart) {
    $startupDir = [Environment]::GetFolderPath('Startup')
    $lnkPath = Join-Path $startupDir 'frostbar.lnk'
    $wsh = New-Object -ComObject WScript.Shell
    $sc = $wsh.CreateShortcut($lnkPath)
    $sc.TargetPath = 'powershell.exe'
    $sc.Arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$switchDst`" -Mode Desktop -Quiet"
    $sc.WorkingDirectory = $installDir
    $sc.Save()
    Write-Host "[OK] Added Startup shortcut: $lnkPath" -ForegroundColor Green
}

if ($wasRunning) {
    Start-Process -FilePath $exeDst
    Write-Host '[OK] Restarted frostbar.exe' -ForegroundColor Green
} else {
    Write-Host "Done. Start frostbar with: `"$switchDst`" -Mode Desktop" -ForegroundColor Cyan
}
