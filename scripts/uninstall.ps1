[CmdletBinding()]
param(
    [switch]$KeepConfig
)

$ErrorActionPreference = 'SilentlyContinue'

# Gracefully close frostbar so it restores the native Windows taskbar
$procs = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)
foreach ($p in $procs) {
    try { [void]$p.CloseMainWindow() } catch {}
}
if ($procs.Count -gt 0) {
    Start-Sleep -Milliseconds 500
    Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue | Stop-Process -Force
}

# Ensure native Windows taskbar is visible and not auto-hidden
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class FrostUninstallTaskbar {
    [StructLayout(LayoutKind.Sequential)]
    struct RECT { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct APPBARDATA { public int cbSize; public IntPtr hWnd; public uint uCallbackMessage; public uint uEdge; public RECT rc; public int lParam; }
    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint msg, ref APPBARDATA data);
    [DllImport("user32.dll")] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr hwnd, int cmd);
    public static void Restore() {
        IntPtr primary = FindWindow("Shell_TrayWnd", null);
        if (primary != IntPtr.Zero) {
            ShowWindow(primary, 5);
            APPBARDATA abd = new APPBARDATA();
            abd.cbSize = Marshal.SizeOf(typeof(APPBARDATA));
            abd.hWnd = primary;
            abd.lParam = 2; // ABS_ALWAYSONTOP
            SHAppBarMessage(0x0000000a, ref abd);
        }
        IntPtr sec = IntPtr.Zero;
        while ((sec = FindWindowEx(IntPtr.Zero, sec, "Shell_SecondaryTrayWnd", null)) != IntPtr.Zero) {
            ShowWindow(sec, 5);
        }
    }
}
"@
[FrostUninstallTaskbar]::Restore()

# Remove Startup shortcut
$startupLnk = Join-Path ([Environment]::GetFolderPath('Startup')) 'frostbar.lnk'
if (Test-Path -LiteralPath $startupLnk) {
    Remove-Item -LiteralPath $startupLnk -Force
    Write-Host "[OK] Removed $startupLnk" -ForegroundColor Green
}

$installDir = Join-Path $env:USERPROFILE '.config\frostbar'
if (Test-Path -LiteralPath $installDir) {
    if ($KeepConfig) {
        Get-ChildItem -LiteralPath $installDir -Exclude 'config.json' | Remove-Item -Recurse -Force
        Write-Host "[OK] Removed frostbar binaries (kept config.json)" -ForegroundColor Green
    } else {
        Remove-Item -LiteralPath $installDir -Recurse -Force
        Write-Host "[OK] Removed $installDir" -ForegroundColor Green
    }
}

Write-Host 'Native Windows taskbar restored. Note: your ~/.glzr/glazewm/config.yaml was left untouched.' -ForegroundColor Cyan
