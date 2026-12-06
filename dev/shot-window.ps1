# Capture the running tabbyfin window to a PNG (called by dev/shot.sh window), as the screen
# shows it, frame included. With -Client it's the window's content alone, asked of the window
# itself, so it's captured even when another window covers it (dev/site-shots.py); -AppPid picks
# the process when more than one is running.
param([Parameter(Mandatory)][string]$Out, [int]$AppPid = 0, [switch]$Client)
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
# physical pixels, so the rect matches what CopyFromScreen copies on a scaled display
[Win]::SetProcessDPIAware() | Out-Null

$procs = if ($AppPid) { Get-Process -Id $AppPid -ErrorAction SilentlyContinue } else { Get-Process tabbyfin -ErrorAction SilentlyContinue }
$proc = $procs | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $proc) { throw 'no tabbyfin window is open' }
$r = New-Object Win+RECT
if ($Client) {
    [Win]::GetClientRect($proc.MainWindowHandle, [ref]$r) | Out-Null
} else {
    [Win]::GetWindowRect($proc.MainWindowHandle, [ref]$r) | Out-Null
}
$w = $r.Right - $r.Left
$h = $r.Bottom - $r.Top

$bmp = New-Object System.Drawing.Bitmap $w, $h
$g = [System.Drawing.Graphics]::FromImage($bmp)
if ($Client) {
    $dc = $g.GetHdc()
    # 1 is the client area alone, 2 the composed content, which is what a DirectX window needs.
    $ok = [Win]::PrintWindow($proc.MainWindowHandle, $dc, 3)
    $g.ReleaseHdc($dc)
    if (-not $ok) { throw 'PrintWindow failed' }
} else {
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
}
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$bmp.Dispose()
