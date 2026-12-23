# Development only: opens the real mixer for a few seconds with a silent test app
# playing. A "build log" add-on then tests itself. Never moves the mouse.
param([string]$Shot, [int]$Seconds = 6, [switch]$KillHelper)
$b = Join-Path $PSScriptRoot 'build'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type 'using System;using System.Runtime.InteropServices;public class K{[DllImport("shell32.dll")]public static extern int SHQueryUserNotificationState(out int s);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e);public static void Tap(byte k){keybd_event(k,0,0,UIntPtr.Zero);keybd_event(k,0,2,UIntPtr.Zero);}public static void Mixer(){keybd_event(0x5B,0,1,UIntPtr.Zero);keybd_event(0x11,0,0,UIntPtr.Zero);Tap(0x56);keybd_event(0x11,0,2,UIntPtr.Zero);keybd_event(0x5B,0,3,UIntPtr.Zero);}}'
[void][K]::SetProcessDPIAware()
$s = 0; [void][K]::SHQueryUserNotificationState([ref]$s)
if ($s -eq 2 -or $s -eq 3) { 'A full-screen app is in front, skipped.'; exit 1 }
$tone = Start-Process "$b\testtone.exe" -ArgumentList 60 -PassThru -WindowStyle Hidden -RedirectStandardOutput "$b\tone.out"
if (-not (Get-Process bettermixer -ErrorAction SilentlyContinue)) { Start-Process "$b\bettermixer.exe" }
$log = "$env:LOCALAPPDATA\Packages\Microsoft.Windows.ShellExperienceHost_cw5n1h2txyewy\AC\Temp\bettermixer.log"
Start-Sleep -Milliseconds 800
[K]::Mixer()
if ($Shot) {
    # A strip of pictures, because the panel closes if you click elsewhere.
    $r = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap 1560, 430; $g = [Drawing.Graphics]::FromImage($bmp); $z = New-Object Drawing.Size 390, 430
    $at = 2200, 3200, 3900, 4600; $w = [Diagnostics.Stopwatch]::StartNew()
    foreach ($i in 0..3) { while ($w.ElapsedMilliseconds -lt $at[$i]) { Start-Sleep -Milliseconds 20 }; $g.CopyFromScreen($r.Right - 390, $r.Bottom - 480, 390 * $i, 0, $z) }
    $bmp.Save($Shot); $g.Dispose(); $bmp.Dispose()
}
Start-Sleep -Seconds $Seconds
if ($KillHelper) {
    Stop-Process -Name bettermixer -Force; Start-Sleep -Milliseconds 2500
    Start-Process "$b\bettermixer.exe"; Start-Sleep -Milliseconds 2000
}
[K]::Tap(0x1B)
Start-Sleep -Milliseconds 500
'--- add-on'; Get-Content $log -Encoding UTF8 -ErrorAction SilentlyContinue | Select-Object -First 60
'--- what the test app saw'; Get-Content "$b\tone.out"
Stop-Process -Id $tone.Id -ErrorAction SilentlyContinue
'--- saved levels'; Get-Content "$env:LOCALAPPDATA\BetterMixer\levels.json" -ErrorAction SilentlyContinue
