param(
    [ValidateSet('Toggle', 'Desktop', 'Linux', 'Windows')]
    [string]$Mode = 'Toggle',
    [switch]$Detached,
    [switch]$Quiet
)

$ErrorActionPreference = 'SilentlyContinue'

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class FrostTaskbarHelper {
    private const uint ABM_SETSTATE = 0x0000000a;
    private const int ABS_AUTOHIDE = 0x0000001;
    private const int ABS_ALWAYSONTOP = 0x0000002;
    private const int SW_HIDE = 0;
    private const int SW_SHOW = 5;
    private const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
    private const uint WM_CLOSE = 0x0010;

    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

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
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string lpClassName, string lpWindowName);
    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr hWnd, uint Msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("kernel32.dll")]
    private static extern IntPtr OpenProcess(uint dwDesiredAccess, bool bInheritHandle, uint dwProcessId);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern bool QueryFullProcessImageName(IntPtr hProcess, int dwFlags, StringBuilder lpExeName, ref int lpdwSize);
    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr hObject);
    [DllImport("user32.dll")]
    private static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    private static bool IsExplorerWindow(IntPtr hwnd) {
        uint pid = 0;
        GetWindowThreadProcessId(hwnd, out pid);
        if (pid == 0) return false;
        IntPtr hProc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (hProc == IntPtr.Zero) return false;
        try {
            var sb = new StringBuilder(520);
            int size = sb.Capacity;
            if (!QueryFullProcessImageName(hProc, 0, sb, ref size) || size == 0) return false;
            string path = sb.ToString();
            int idx = path.LastIndexOf('\\');
            string exe = idx >= 0 ? path.Substring(idx + 1) : path;
            return string.Equals(exe, "explorer.exe", StringComparison.OrdinalIgnoreCase);
        } finally {
            CloseHandle(hProc);
        }
    }

    private static List<Tuple<IntPtr, bool>> CollectExplorerTaskbars() {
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
        return list;
    }

    public static bool SendFrostBarClose() {
        IntPtr ipc = FindWindow("FrostBarIpc", null);
        if (ipc == IntPtr.Zero) return false;
        return PostMessage(ipc, WM_CLOSE, IntPtr.Zero, IntPtr.Zero);
    }

    public static void SetAutoHide(bool autoHide) {
        foreach (var entry in CollectExplorerTaskbars()) {
            if (!entry.Item2) continue;
            APPBARDATA abd = new APPBARDATA();
            abd.cbSize = Marshal.SizeOf(typeof(APPBARDATA));
            abd.hWnd = entry.Item1;
            abd.lParam = autoHide ? ABS_AUTOHIDE : ABS_ALWAYSONTOP;
            SHAppBarMessage(ABM_SETSTATE, ref abd);
        }
    }

    public static void SetVisible(bool visible) {
        int cmd = visible ? SW_SHOW : SW_HIDE;
        foreach (var entry in CollectExplorerTaskbars()) {
            ShowWindow(entry.Item1, cmd);
        }
    }
}
"@

function Start-App {
    param([string]$FilePath, [string]$Arguments = '')
    if ($Detached) {
        $cmd = if ($Arguments) { "`"$FilePath`" $Arguments" } else { "`"$FilePath`"" }
        try {
            $res = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cmd }
            if ($res.ReturnValue -eq 0) { return }
        } catch {}
    }
    if ($Arguments) {
        Start-Process -FilePath $FilePath -ArgumentList $Arguments -WindowStyle Hidden
    } else {
        Start-Process -FilePath $FilePath
    }
}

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

$glazeCmd = Get-Command glazewm -ErrorAction SilentlyContinue
$glazeCli = Resolve-FirstPath @('C:\Program Files\glzr.io\GlazeWM\cli\glazewm.exe', $(if ($glazeCmd) { $glazeCmd.Source } else { '' }))
$glazeExe = Resolve-FirstPath @('C:\Program Files\glzr.io\GlazeWM\glazewm.exe', $glazeCli)
$frostExe = Join-Path $env:USERPROFILE '.config\frostbar\frostbar.exe'
$frostCfgPath = Join-Path $env:USERPROFILE '.config\frostbar\config.json'
$tackyExe = "$env:LOCALAPPDATA\Programs\tacky-borders\tacky-borders.exe"

$wmMode = 'builtin'
if (Test-Path -LiteralPath $frostCfgPath -PathType Leaf) {
    try {
        $cfgObj = Get-Content -LiteralPath $frostCfgPath -Raw | ConvertFrom-Json
        if ($cfgObj.wm_mode -and ($cfgObj.wm_mode.ToString().ToLowerInvariant() -eq 'glazewm')) {
            $wmMode = 'glazewm'
        }
    } catch {}
}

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

    if ($wmMode -eq 'glazewm') {
        $startedGlaze = $false
        if ((Test-Path -LiteralPath $glazeExe) -and -not (Get-Process -Name 'glazewm' -ErrorAction SilentlyContinue)) {
            if ($glazeExe -eq $glazeCli) {
                Start-App -FilePath $glazeExe -Arguments 'start'
            } else {
                Start-App -FilePath $glazeExe
            }
            $startedGlaze = $true
        }
        if ($startedGlaze) {
            # Give GlazeWM startup_commands time to spawn frostbar / tacky-borders first to prevent duplicates.
            Start-Sleep -Milliseconds 1500
            [FrostTaskbarHelper]::SetVisible($false)
        }

        if ((Test-Path -LiteralPath $frostExe) -and -not (Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)) {
            Start-App -FilePath $frostExe
        }
        if ((Test-Path -LiteralPath $tackyExe) -and -not (Get-Process -Name 'tacky-borders' -ErrorAction SilentlyContinue)) {
            Start-App -FilePath $tackyExe
        }
        Show-Notification -Title 'frostbar' -Body 'GlazeWM + frostbar active.'
    } else {
        if ((Test-Path -LiteralPath $frostExe) -and -not (Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)) {
            Start-App -FilePath $frostExe
        }
        Show-Notification -Title 'frostbar' -Body 'frostbar All-in-One active.'
    }
} else {
    $procs = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)
    $forced = $false
    if ($procs.Count -gt 0) {
        [void][FrostTaskbarHelper]::SendFrostBarClose()
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        while ($sw.ElapsedMilliseconds -lt 2500 -and @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue).Count -gt 0) {
            Start-Sleep -Milliseconds 80
        }
        $leftover = @(Get-Process -Name 'frostbar' -ErrorAction SilentlyContinue)
        if ($leftover.Count -gt 0) {
            $leftover | Stop-Process -Force
            $forced = $true
        }
    }

    if ($forced -and (Test-Path -LiteralPath $frostExe)) {
        & $frostExe --restore-windows 2>$null
    }

    if (Test-Path -LiteralPath $glazeCli) {
        & $glazeCli command wm-exit 2>$null
        Start-Sleep -Milliseconds 500
    }
    Get-Process -Name 'glazewm' -ErrorAction SilentlyContinue | Stop-Process -Force
    Get-Process -Name 'tacky-borders' -ErrorAction SilentlyContinue | Stop-Process -Force

    [FrostTaskbarHelper]::SetVisible($true)
    [FrostTaskbarHelper]::SetAutoHide($false)

    Show-Notification -Title 'frostbar' -Body 'Stopped frostbar. Native taskbar restored.'
}
