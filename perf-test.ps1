# Development only: CPU and response time of the background app, without opening the mixer.
# BetterMixer must be running. Plays only silence or a tone people can't hear.
$b = Join-Path $PSScriptRoot 'build'
$tone = Start-Process "$b\testtone.exe" -ArgumentList 40, steady -PassThru -WindowStyle Hidden -RedirectStandardOutput "$b\tone.out"
Start-Sleep -Milliseconds 600
$c = New-Object IO.Pipes.NamedPipeClientStream('.', 'bettermixer', 'InOut'); $c.Connect(2000)
$w = New-Object IO.StreamWriter($c); $w.NewLine = "`n"; $w.AutoFlush = $true; $r = New-Object IO.StreamReader($c)
$p = Get-Process bettermixer | Sort-Object StartTime | Select-Object -First 1
$app = 'testtone (Mute app)'
Add-Type 'using System;using System.Runtime.InteropServices;public class Q{[DllImport("kernel32.dll")]public static extern bool QueryProcessCycleTime(IntPtr h,out ulong c);[DllImport("kernel32.dll")]public static extern IntPtr GetCurrentProcess();public static ulong Of(IntPtr h){ulong c;QueryProcessCycleTime(h,out c);return c;}}'
# Exact, unlike Windows' CPU times, which miss short bursts of work.
$mhz = (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').'~MHz'
function Ask($l) { $w.WriteLine($l); $r.ReadLine() }
function Measure-Part($what, [scriptblock]$do) {
    $cpu = [Q]::Of($p.Handle); $all = [Diagnostics.Stopwatch]::StartNew()
    $t = @(& $do | Sort-Object); $used = ([Q]::Of($p.Handle) - $cpu) / ($mhz * 10) / $all.ElapsedMilliseconds
    $s = if ($t.Count) { ', median {0:n2} ms, 95% {1:n2} ms, worst {2:n2} ms' -f $t[[int]($t.Count / 2)], $t[[int]($t.Count * .95)], $t[-1] }
    '{0,-22} cpu {1:n2}%{2}' -f $what, $used, $s
}
function Time-Ask($l) { $s = [Diagnostics.Stopwatch]::StartNew(); $null = Ask $l; $s.Elapsed.TotalMilliseconds }
Measure-Part 'idle' { Start-Sleep -Seconds 5 }
Measure-Part 'mixer open, 8 rows' { foreach ($i in 1..12) { foreach ($k in 1..8) { Time-Ask "GET`t$app" }; Start-Sleep -Milliseconds 480 } }
Measure-Part 'dragging' { foreach ($i in 1..250) { Time-Ask "SET`t$(20 + $i / 5)`t$app"; Start-Sleep -Milliseconds 8 } }
Measure-Part 'starting a boost' { Time-Ask "SET`t150`t$app" }
Start-Sleep -Milliseconds 500
Measure-Part 'boosting one app' { Start-Sleep -Seconds 6 }
Measure-Part 'dragging a boost' { foreach ($i in 1..250) { Time-Ask "SET`t$(120 + $i / 5)`t$app"; Start-Sleep -Milliseconds 8 } }
Measure-Part 'ending a boost' { Time-Ask "SET`t100`t$app" }
$p.Refresh(); "threads $($p.Threads.Count), private memory $([Math]::Round($p.PrivateMemorySize64/1MB,1)) MB"
$c.Dispose(); Stop-Process -Id $tone.Id -ErrorAction SilentlyContinue
