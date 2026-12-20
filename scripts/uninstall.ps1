[CmdletBinding()]
param(
    [switch]$KeepConfig
)

$ErrorActionPreference = 'SilentlyContinue'

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class FrostUninstallTaskbar {
    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    private const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
    private const uint WM_CLOSE = 0x0010;

    [StructLayout(LayoutKind.Sequential)]
    struct RECT { public int left, top, right, bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct APPBARDATA { public int cbSize; public IntPtr hWnd; public uint uCallbackMessage; public uint uEdge; public RECT rc; public int lParam; }

    [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint msg, ref APPBARDATA data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lp);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder buf, int max);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool QueryFullProcessImageName(IntPtr h, int flags, StringBuilder buf, ref int size);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr hwnd, int cmd);

    private static bool IsExplorerWindow(IntPtr hwnd) {
        uint pid = 0;
        GetWindowThreadProcessId(hwnd, out pid);
        if (pid == 0) return false;
        IntPtr h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (h == IntPtr.Zero) return false;
        try {
            var sb = new StringBuilder(520);
            int size = sb.Capacity;
            if (!QueryFullProcessImageName(h, 0, sb, ref size) || size == 0) return false;
            string p = sb.ToString();
            int i = p.LastIndexOf('\\');
            string exe = i >= 0 ? p.Substring(i + 1) : p;
            return string.Equals(exe, "explorer.exe", StringComparison.OrdinalIgnoreCase);
        } finally {
            CloseHandle(h);
        }
    }

    public static bool SendFrostBarClose() {
        IntPtr ipc = FindWindow("FrostBarIpc", null);
        if (ipc == IntPtr.Zero) return false;
        return PostMessage(ipc, WM_CLOSE, IntPtr.Zero, IntPtr.Zero);
    }

    public static void Restore() {
        var list = new List<Tuple<IntPtr, bool>>();
        EnumWindows((hwnd, lp) => {
            var cls = new StringBuilder(64);
            if (GetClassName(hwnd, cls, cls.Capacity) > 0) {
                string name = cls.ToString();
                bool isPrimary = name == "Shell_TrayWnd";
                bool isSecondary = name == "Shell_SecondaryTrayWnd";
                if ((isPrimary || isSecondary) && IsExplorerWindow(hwnd)) {
                    list.Add(Tuple.Create(hwnd, isPrimary));
                }
            }
            return true;
        }, IntPtr.Zero);

        foreach (var entry in list) {
            ShowWindow(entry.Item1, 5);
            if (entry.Item2) {
                APPBARDATA abd = new APPBARDATA();
                abd.cbSize = Marshal.SizeOf(typeof(APPBARDATA));
                abd.hWnd = entry.Item1;
                abd.lParam = 2; // ABS_ALWAYSONTOP
                SHAppBarMessage(0x0000000a, ref abd);
            }
        }
    }
}
"@

# Gracefully close frostbar via FrostBarIpc WM_CLOSE so it restores windows & native taskbar
$installDir = Join-Path $env:USERPROFILE '.config\frostbar'
$frostExe = Join-Path $installDir 'frostbar.exe'
$procs = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)
if ($procs.Count -gt 0) {
    [void][FrostUninstallTaskbar]::SendFrostBarClose()
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt 2000 -and @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue).Count -gt 0) {
        Start-Sleep -Milliseconds 80
    }
    Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue | Stop-Process -Force
}

if (Test-Path -LiteralPath $frostExe -PathType Leaf) {
    & $frostExe --restore-windows 2>$null
}

# Ensure Explorer-only Windows taskbar is visible and not auto-hidden
[FrostUninstallTaskbar]::Restore()

# Remove Startup shortcut
$startupLnk = Join-Path ([Environment]::GetFolderPath('Startup')) 'frostbar.lnk'
if (Test-Path -LiteralPath $startupLnk) {
    Remove-Item -LiteralPath $startupLnk -Force
    Write-Host "[OK] Removed $startupLnk" -ForegroundColor Green
}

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
