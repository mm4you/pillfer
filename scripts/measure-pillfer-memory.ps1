# Observe an existing process, or wait for a manual launch on a test PC.
[CmdletBinding(DefaultParameterSetName='Attach')]
param(
    [Parameter(Mandatory, ParameterSetName='Attach')]
    [ValidateRange(1,2147483647)][int]$PillferProcessId,
    [Parameter(Mandatory, ParameterSetName='Startup')]
    [switch]$WaitForLaunch,
    [ValidateRange(1,86400)][int]$Seconds = 120,
    [ValidateRange(25,5000)][int]$IntervalMs = 250,
    [Parameter(Mandatory)][string]$Csv
)
$ErrorActionPreference = 'Stop'
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Csv)
if (Test-Path -LiteralPath $path) { throw 'Choose a new CSV path to preserve prior samples.' }
if ($WaitForLaunch) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $found = @(Get-Process -Name pillfer,pillfer-win-x64 -ErrorAction SilentlyContinue)
        if ($found.Count -gt 1) { throw 'Multiple Pillfer processes detected.' }
        if ($found.Count -eq 1) {
            $process = $found[0]
            if ($process.StartTime -lt (Get-Date).Subtract($watch.Elapsed).AddMilliseconds(-100)) {
                throw 'Pillfer was already running. Attach by process ID or wait for a fresh launch.'
            }
            break
        }
        if ($watch.Elapsed.TotalSeconds -ge 120) { throw 'No Pillfer launch in two minutes.' }
        Start-Sleep -Milliseconds 25
    } while ($true)
} else {
    $process = Get-Process -Id $PillferProcessId
}

# Hold the process handle across refreshes to avoid following a recycled PID.
$null = $process.Handle
$stream = [IO.File]::Open($path, 'CreateNew', 'Write', 'Read')
$writer = [IO.StreamWriter]::new($stream)
$peakWorking = $peakPrivate = $count = 0
$clock = [Diagnostics.Stopwatch]::StartNew()
try {
    $writer.WriteLine('Utc,ProcessId,ElapsedMs,WorkingSetBytes,PrivateBytes,LifetimePeakWorkingSetBytes,ProcessAgeMs')
    do {
        $process.Refresh()
        if ($process.HasExited) { throw 'Process exited. Partial samples are preserved in the CSV.' }
        $utc = [DateTime]::UtcNow
        $ws = $process.WorkingSet64
        $private = $process.PrivateMemorySize64
        $processAgeMs = [long]($utc - $process.StartTime.ToUniversalTime()).TotalMilliseconds
        if (!$count) {
            $initialPrivate = $private
            $age = $processAgeMs
        }
        $peakWorking = [Math]::Max([long]$peakWorking, $ws)
        $peakPrivate = [Math]::Max([long]$peakPrivate, $private)
        $writer.WriteLine((@($utc.ToString('o'), $process.Id, $clock.ElapsedMilliseconds,
            $ws, $private, $process.PeakWorkingSet64, $processAgeMs) -join ','))
        $count++
        if ($count % 20 -eq 0) { $writer.Flush() }
        $remaining = $Seconds * 1000 - $clock.ElapsedMilliseconds
        if ($remaining -gt 0) { Start-Sleep -Milliseconds ([Math]::Min([long]$IntervalMs, $remaining)) }
    } while ($remaining -gt 0)
    [pscustomobject]@{
        ProcessId = $process.Id
        Samples = $count
        FirstSampleAgeMs = [Math]::Round($age)
        PeakWorkingSetMiB = [Math]::Round($peakWorking / 1MB, 2)
        LifetimePeakWorkingSetMiB = [Math]::Round($process.PeakWorkingSet64 / 1MB, 2)
        PeakPrivateMiB = [Math]::Round($peakPrivate / 1MB, 2)
        PrivateDeltaMiB = [Math]::Round(($private - $initialPrivate) / 1MB, 3)
        Csv = $path
    }
} finally {
    $writer.Dispose()
    $process.Dispose()
}
