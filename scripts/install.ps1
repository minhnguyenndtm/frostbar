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

function Stop-FrostBarGracefully {
    param([int]$WaitMs = 2000)
    $procs = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)
    if ($procs.Count -eq 0) { return $false }

    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class FrostInstallStop {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
    public static bool SendClose() {
        IntPtr h = FindWindow("FrostBarIpc", null);
        if (h == IntPtr.Zero) return false;
        return PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }
}
"@ -ErrorAction SilentlyContinue

    [void][FrostInstallStop]::SendClose()
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $WaitMs) {
        if (@(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue).Count -eq 0) {
            return $true
        }
        Start-Sleep -Milliseconds 80
    }
    Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue | Stop-Process -Force
    return $true
}

function Start-DetachedProcess {
    param([string]$FilePath)
    $cmd = "`"$FilePath`""
    try {
        $res = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cmd }
        if ($res.ReturnValue -eq 0) { return }
    } catch {}
    Start-Process -FilePath $FilePath
}

function Test-HasNerdFont {
    $regPaths = @(
        'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts',
        'HKCU:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts'
    )
    foreach ($rp in $regPaths) {
        if (-not (Test-Path -LiteralPath $rp)) { continue }
        $props = (Get-ItemProperty -LiteralPath $rp -ErrorAction SilentlyContinue).PSObject.Properties
        foreach ($p in $props) {
            if ($p.Name -match '(Nerd Font|\bNF\b|\bNFM\b|JetBrainsMono.*NF|CaskaydiaCove|FiraCode.*NF|MesloLGS.*NF|Hack.*NF)') {
                return $true
            }
        }
    }
    return $false
}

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

if (-not (Test-HasNerdFont)) {
    Write-Host '[WARN] No Nerd Font detected. Install JetBrainsMono Nerd Font (or another Nerd Font) so bar icons render properly.' -ForegroundColor Yellow
}

# Stop existing frostbar gracefully before replacing
$wasRunning = Stop-FrostBarGracefully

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
        wm_mode = 'builtin'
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
    Start-DetachedProcess -FilePath $exeDst
    Write-Host '[OK] Restarted frostbar.exe' -ForegroundColor Green
} else {
    Write-Host "Done. Start frostbar with: `"$switchDst`" -Mode Desktop" -ForegroundColor Cyan
}
