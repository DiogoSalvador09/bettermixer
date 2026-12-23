# Development only: measures the background app without opening the mixer.
$b = Join-Path $PSScriptRoot 'build'
$tone = Start-Process "$b\testtone.exe" -ArgumentList 20 -PassThru -WindowStyle Hidden -RedirectStandardOutput "$b\tone.out"
Start-Sleep -Milliseconds 600
$c = New-Object IO.Pipes.NamedPipeClientStream('.', 'bettermixer', 'InOut'); $c.Connect(2000)
$w = New-Object IO.StreamWriter($c); $w.NewLine = "`n"; $w.AutoFlush = $true; $r = New-Object IO.StreamReader($c)
$p = Get-Process bettermixer; $file = "$env:LOCALAPPDATA\BetterMixer\levels.json"
function Measure-Asks($what, $lines, $pause) {
    $p.Refresh(); $cpu = $p.TotalProcessorTime.TotalMilliseconds; $all = [Diagnostics.Stopwatch]::StartNew(); $writes = 0; $last = (Get-Item $file).LastWriteTimeUtc
    $t = foreach ($l in $lines) { $s = [Diagnostics.Stopwatch]::StartNew(); $w.WriteLine($l); $a = $r.ReadLine(); $s.Elapsed.TotalMilliseconds; if ($a -eq 'NONE') { "no match: $l" | Out-Host }
        $now = (Get-Item $file).LastWriteTimeUtc; if ($now -ne $last) { $writes++; $last = $now }; if ($pause) { Start-Sleep -Milliseconds $pause } }
    $t = @($t | Sort-Object); $p.Refresh()
    '{0}: {1} asks, median {2:n2} ms, 95% {3:n2} ms, worst {4:n2} ms, cpu {5:n1}%, saves {6}' -f $what, $t.Count, $t[[int]($t.Count / 2)], $t[[int]($t.Count * .95)], $t[-1], (100 * ($p.TotalProcessorTime.TotalMilliseconds - $cpu) / $all.ElapsedMilliseconds), $writes
}
Measure-Asks 'dragging for 4 s' (1..250 | ForEach-Object { "SET`t$($_ / 5)`ttesttone (Mute app)" }) 8
Measure-Asks 'mixer just open' (1..60 | ForEach-Object { "GET`ttesttone (Mute app)" }) 60
$w.WriteLine("SET`t0.25`ttesttone (Mute app)"); $null = $r.ReadLine(); Start-Sleep -Milliseconds 700
"last level heard by the app: $(Get-Content "$b\tone.out" -Tail 1); saved: $((Get-Content $file | Select-String testtone).Line.Trim())"
$c.Dispose(); Stop-Process -Id $tone.Id -ErrorAction SilentlyContinue
