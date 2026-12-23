# Deterministic trace and CSV fixtures plus a short read-only sample of this shell.
$ErrorActionPreference = 'Stop'
$report = Join-Path $PSScriptRoot 'summarize-pillfer-memory.ps1'
$measure = Join-Path $PSScriptRoot 'measure-pillfer-memory.ps1'
$base = Join-Path ([IO.Path]::GetTempPath()) ("pillfer-memory-" + [guid]::NewGuid())
$csv = "$base.csv"
$trace = "$base.log"
$live = "$base-live.csv"
try {
    $csvOptions = @{}
    if ($PSVersionTable.PSVersion.Major -lt 6) { $csvOptions.NoTypeInformation = $true }
    $start = [DateTimeOffset]::Parse('2026-12-22T00:00:00Z')
    $fixture = @(0..11 | ForEach-Object {
        [pscustomobject]@{
            Utc = $start.AddMilliseconds(250 * $_).ToString('o')
            ProcessId = 123
            ElapsedMs = $_ * 250
            WorkingSetBytes = (12 + $_) * 1MB
            PrivateBytes = (10 + $_) * 1MB
            LifetimePeakWorkingSetBytes = 120MB
            ProcessAgeMs = 4500 + $_ * 250
        }
    })
    $fixture | Export-Csv -LiteralPath $csv @csvOptions
    @(
        '2026-12-22T00:00:00.000Z INFO frame view process_id=123 initial=true mode=Idle material=Obsidian visible=true live=false quick_open=false tab=Tools tools_sub=Camera'
        '2026-12-22T00:00:00.500Z INFO frame view process_id=1234 initial=false mode=Idle material=Obsidian visible=true live=false quick_open=false tab=Tools tools_sub=Camera'
        '2026-12-22T00:00:01.000Z INFO frame sample process_id=123 scenario=ObsidianIdle elapsed_ms=1000 captured=0 presentations=1 dropped=0 failed=0'
        '2026-12-22T00:00:01.000Z INFO frame view process_id=123 initial=false mode=Expanded material=LiquidGlass visible=true live=true quick_open=false tab=Tools tools_sub=Camera'
        '2026-12-22T00:00:02.500Z INFO frame sample process_id=123 scenario=Mixed elapsed_ms=1500 captured=0 presentations=1 dropped=0 failed=0'
    ) | Set-Content -LiteralPath $trace -Encoding Ascii
    $writer = [IO.File]::Open($trace, 'Append', 'Write', 'Read')
    try {
        $rows = @(& $report -Csv $csv -TracePath $trace)
    } finally {
        $writer.Dispose()
    }
    if (($rows.Phase -join ',') -ne 'Startup,ObsidianIdle,Transition,Mixed,Unverified') { throw "Unexpected phases $($rows.Phase)" }
    if (($rows.Samples -join ',') -ne '2,2,4,2,2') { throw 'Wrong boundaries' }
    if ($rows[2].View -notlike '*Tools/Camera' -or $rows[2].PeakWorkingSetMiB -ne 19 -or
        $rows[2].AveragePrivateMiB -ne 15.5 -or $rows[2].PrivateDeltaMiB -ne 3) { throw 'Wrong transition statistics' }
    $fixture | Select-Object * -ExcludeProperty ProcessAgeMs | Export-Csv -LiteralPath $csv @csvOptions
    $legacy = @(& $report -Csv $csv)
    if ($legacy.Count -ne 1 -or $legacy[0].Phase -ne 'Unverified') { throw 'Unverified legacy CSV was labeled' }
    $fixture[5].ProcessId = 124
    $fixture | Export-Csv -LiteralPath $csv @csvOptions
    try {
        $null = & $report -Csv $csv
        throw 'Mixed processes accepted'
    } catch {
        if ($_.Exception.Message -notlike 'Mixed process IDs*') { throw }
    }
    $summary = & $measure -PillferProcessId $PID -Seconds 1 -IntervalMs 50 -Csv $live
    $sampled = @(Import-Csv -LiteralPath $live)
    if ($sampled.Count -lt 2 -or $sampled.Count -ne $summary.Samples -or
        [long]$sampled[-1].ProcessAgeMs -le [long]$sampled[0].ProcessAgeMs) { throw 'Missing process age' }
    $periods = @(& $report -Csv $live)
    if (($periods | Measure-Object Samples -Sum).Sum -ne $summary.Samples) { throw 'Lost samples' }
    Write-Output "PowerShell $($PSVersionTable.PSVersion) memory report OK ($($summary.Samples) samples)"
} finally {
    foreach ($file in @($csv, $trace, $live)) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    }
}
