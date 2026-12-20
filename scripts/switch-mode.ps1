param(
    [ValidateSet('Toggle', 'Desktop', 'Linux', 'Windows')]
    [string]$Mode = 'Toggle',
    [switch]$Quiet
)

$ErrorActionPreference = 'SilentlyContinue'

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

public static class FrostTaskbarHelper {
    private const uint ABM_SETSTATE = 0x0000000a;
    private const int ABS_AUTOHIDE = 0x0000001;
    private const int ABS_ALWAYSONTOP = 0x0000002;
    private const int SW_HIDE = 0;
    private const int SW_SHOW = 5;

    [StructLayout(LayoutKind.Sequential)]
    private struct RECT { public int left, top, right, bottom; }

    [StructLayout(LayoutKind.Sequential)]
    private struct APPBARDATA {
        public int cbSize;
        public IntPtr hWnd;
        public uint uCallbackMessage;
        public uint uEdge;
        public RECT rc;
        public int lParam;
    }

    [DllImport("shell32.dll")]
    private static extern IntPtr SHAppBarMessage(uint dwMessage, ref APPBARDATA pData);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr FindWindowEx(IntPtr hwndParent, IntPtr hwndChildAfter, string lpszClass, string lpszWindow);
    [DllImport("user32.dll")]
    private static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    public static void SetAutoHide(bool autoHide) {
        IntPtr hwnd = FindWindow("Shell_TrayWnd", null);
        if (hwnd == IntPtr.Zero) return;
        APPBARDATA abd = new APPBARDATA();
        abd.cbSize = Marshal.SizeOf(typeof(APPBARDATA));
        abd.hWnd = hwnd;
        abd.lParam = autoHide ? ABS_AUTOHIDE : ABS_ALWAYSONTOP;
        SHAppBarMessage(ABM_SETSTATE, ref abd);
    }

    public static void SetVisible(bool visible) {
        int cmd = visible ? SW_SHOW : SW_HIDE;
        IntPtr primary = FindWindow("Shell_TrayWnd", null);
        if (primary != IntPtr.Zero) ShowWindow(primary, cmd);
        IntPtr sec = IntPtr.Zero;
        while ((sec = FindWindowEx(IntPtr.Zero, sec, "Shell_SecondaryTrayWnd", null)) != IntPtr.Zero) {
            ShowWindow(sec, cmd);
        }
    }
}
"@

function Show-Notification {
    param([string]$Title, [string]$Body)
    if ($Quiet) { return }
    try {
        Add-Type -AssemblyName System.Windows.Forms
        $notify = New-Object System.Windows.Forms.NotifyIcon
        $notify.Icon = [System.Drawing.SystemIcons]::Information
        $notify.BalloonTipIcon = [System.Windows.Forms.ToolTipIcon]::Info
        $notify.BalloonTipTitle = $Title
        $notify.BalloonTipText = $Body
        $notify.Visible = $true
        $notify.ShowBalloonTip(2500)
        Start-Sleep -Milliseconds 2700
        $notify.Dispose()
    } catch {}
}

function Resolve-FirstPath($candidates) {
    foreach ($p in $candidates) { if ($p -and (Test-Path -LiteralPath $p)) { return $p } }
    return $candidates[0]
}

$glazeCli = Resolve-FirstPath @('C:\Program Files\glzr.io\GlazeWM\cli\glazewm.exe', (Get-Command glazewm -ErrorAction SilentlyContinue).Source)
$glazeExe = Resolve-FirstPath @('C:\Program Files\glzr.io\GlazeWM\glazewm.exe', $glazeCli)
$frostExe = Join-Path $env:USERPROFILE '.config\frostbar\frostbar.exe'
$tackyExe = "$env:LOCALAPPDATA\Programs\tacky-borders\tacky-borders.exe"

$isActive = [bool]((Get-Process -Name 'glazewm' -ErrorAction SilentlyContinue) -or (Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue))
$target = if ($Mode -eq 'Toggle') {
    if ($isActive) { 'Windows' } else { 'Desktop' }
} elseif ($Mode -eq 'Linux') {
    'Desktop'
} else {
    $Mode
}

if ($target -eq 'Desktop') {
    for ($i = 0; $i -lt 50 -and -not (Get-Process -Name 'explorer' -ErrorAction SilentlyContinue); $i++) {
        Start-Sleep -Milliseconds 100
    }
    [FrostTaskbarHelper]::SetAutoHide($true)
    [FrostTaskbarHelper]::SetVisible($false)

    $startedGlaze = $false
    if ((Test-Path -LiteralPath $glazeExe) -and -not (Get-Process -Name 'glazewm' -ErrorAction SilentlyContinue)) {
        if ($glazeExe -eq $glazeCli) {
            Start-Process -FilePath $glazeExe -ArgumentList 'start' -WindowStyle Hidden
        } else {
            Start-Process -FilePath $glazeExe -WindowStyle Hidden
        }
        $startedGlaze = $true
    }
    if ($startedGlaze) {
        Start-Sleep -Milliseconds 1200
        [FrostTaskbarHelper]::SetVisible($false)
    }

    if ((Test-Path -LiteralPath $frostExe) -and -not (Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)) {
        Start-Process -FilePath $frostExe
    }
    if ((Test-Path -LiteralPath $tackyExe) -and -not (Get-Process -Name 'tacky-borders' -ErrorAction SilentlyContinue)) {
        Start-Process -FilePath $tackyExe
    }

    Show-Notification -Title 'frostbar' -Body 'GlazeWM + frostbar active.'
} else {
    $procs = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)
    foreach ($p in $procs) {
        try { [void]$p.CloseMainWindow() } catch {}
    }
    if ($procs.Count -gt 0) {
        Start-Sleep -Milliseconds 400
        Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue | Stop-Process -Force
    }

    if (Test-Path -LiteralPath $glazeCli) {
        & $glazeCli command wm-exit 2>$null
        Start-Sleep -Milliseconds 500
    }
    Get-Process -Name 'glazewm' -ErrorAction SilentlyContinue | Stop-Process -Force
    Get-Process -Name 'tacky-borders' -ErrorAction SilentlyContinue | Stop-Process -Force

    [FrostTaskbarHelper]::SetVisible($true)
    [FrostTaskbarHelper]::SetAutoHide($false)

    Show-Notification -Title 'frostbar' -Body 'Stopped GlazeWM and frostbar. Native taskbar restored.'
}
