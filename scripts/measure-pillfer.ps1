# Launch Pillfer with PILLFER_TRACE_FRAMES=1, then leave the overlay in the requested state.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('HiddenIdle','CompactPlayback','ExpandedLiquidGlass','ObsidianIdle')]
    [string]$Scenario,
    [ValidateRange(5,300)][int]$Seconds = 20,
    [string]$Build = 'working-tree',
    [int]$PillferProcessId,
    [string]$TracePath = (Join-Path $env:APPDATA 'Pillfer/pillfer.log')
)
$ErrorActionPreference = 'Stop'
$instances = @(if ($PillferProcessId) { Get-Process -Id $PillferProcessId } else { Get-Process -Name pillfer,pillfer-win-x64 -ErrorAction SilentlyContinue })
if ($instances.Count -ne 1) { throw 'Expected one running Pillfer instance.' }
$process = $instances[0]
function Read-PillferFrameSamples {
    param([string]$Path, [int]$ProcessId)
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { return }
    foreach ($line in Get-Content -LiteralPath $Path -Tail 256) {
        if ($line -notmatch '^([0-9T:.+Z-]+)\s+.*frame sample process_id=(\d+) scenario=(\w+) elapsed_ms=(\d+) captured=(\d+) presentations=(\d+) dropped=(\d+) failed=(\d+)') {
            continue
        }
        if ([int]$Matches[2] -ne $ProcessId) { continue }
        $finished = [DateTimeOffset]::Parse($Matches[1], [Globalization.CultureInfo]::InvariantCulture)
        [pscustomobject]@{
            End = $finished
            Start = $finished.AddMilliseconds(-[double]$Matches[4])
            Scenario = $Matches[3]
            Captured = [int]$Matches[5]
            Presented = [int]$Matches[6]
            Deferred = [int]$Matches[7]
            Failed = [int]$Matches[8]
            InputSamples = if ($line -match ' input_samples=(\d+)') { [int]$Matches[1] }
            MaxInputQueueMs = if ($line -match ' max_queue_ms=(\d+)') { [int]$Matches[1] }
            MaxRenderUs = if ($line -match ' max_render_us=(\d+)') { [int]$Matches[1] }
        }
    }
}

function Measure-VerifiedFrameSamples {
    param($Samples, [DateTimeOffset]$Start, [DateTimeOffset]$End, [string]$Expected)
    $observed = @($Samples | Where-Object { $_.End -gt $Start -and $_.Start -lt $End } | Sort-Object End)
    # Millisecond rounding and logging account for small gaps between adjacent samples.
    $covered = $Start
    foreach ($sample in $observed) {
        if ($sample.Scenario -ne $Expected) {
            throw "Benchmark expected $Expected but observed $($sample.Scenario). Keep the overlay in one state and retry."
        }
        if ($sample.Start -gt $covered.AddMilliseconds(100)) {
            throw 'Frame trace contains a gap during measurement.'
        }
        if ($sample.End -gt $covered) { $covered = $sample.End }
    }
    if ($covered -lt $End.AddMilliseconds(-100)) {
        throw 'Frame trace does not cover the benchmark. Start Pillfer with PILLFER_TRACE_FRAMES=1.'
    }
    # Boundary samples verify coverage but are not counted in the exact totals.
    return $observed | Where-Object { $_.Start -ge $Start -and $_.End -le $End }
}

$trace = @(Read-PillferFrameSamples -Path $TracePath -ProcessId $process.Id)
if (!$trace.Count -or $trace[-1].End -lt [DateTimeOffset]::UtcNow.AddSeconds(-4)) {
    throw 'No recent frame trace for this Pillfer process. Launch with PILLFER_TRACE_FRAMES=1.'
}
if ($trace[-1].Scenario -ne $Scenario) {
    throw "Benchmark expected $Scenario but the latest trace is $($trace[-1].Scenario)."
}

$ram = [Collections.Generic.List[double]]::new()
$privateBytes = [Collections.Generic.List[double]]::new()
$gpuJob = $null
$startJob = if (Get-Command Start-ThreadJob -ErrorAction SilentlyContinue) { 'Start-ThreadJob' } else { 'Start-Job' }
try {
    # Keep GPU collection independent so unavailable counters cannot suppress CPU or RAM samples.
    $gpuJob = & $startJob -ArgumentList $process.Id, ($Seconds + 2) -ScriptBlock {
        param([int]$TargetProcessId, [int]$SampleCount)
        $pattern = "*pid_${TargetProcessId}_*"
        Get-Counter -Counter '\GPU Engine(*)\Utilization Percentage' -SampleInterval 1 -MaxSamples $SampleCount -ErrorAction SilentlyContinue |
            ForEach-Object {
                $engines = @($_.CounterSamples | Where-Object { $_.InstanceName -like $pattern -and $_.Status -in 0,1 })
                [pscustomobject]@{
                    Timestamp = [DateTimeOffset]$_.Timestamp
                    BusiestEngine = if ($engines.Count) { ($engines | Measure-Object -Property CookedValue -Maximum).Maximum } else { $null }
                }
            }
    }

    $process.Refresh()
    if ($process.HasExited) { throw 'Pillfer exited before measurement.' }
    $cpuStart = $process.TotalProcessorTime.TotalSeconds
    $started = [DateTimeOffset]::UtcNow
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $process.Refresh()
        if ($process.HasExited) { throw 'Pillfer exited during measurement.' }
        $ram.Add($process.WorkingSet64 / 1MB)
        $privateBytes.Add($process.PrivateMemorySize64 / 1MB)
        $remaining = $Seconds * 1000 - $timer.ElapsedMilliseconds
        if ($remaining -gt 0) { Start-Sleep -Milliseconds ([math]::Min(250, $remaining)) }
    } while ($remaining -gt 0)
    $cpuEnd = $process.TotalProcessorTime.TotalSeconds
    $ended = [DateTimeOffset]::UtcNow
    $timer.Stop()

    $null = Wait-Job -Job $gpuJob -Timeout 3
    $gpuWindows = @(Receive-Job -Job $gpuJob -ErrorAction SilentlyContinue | Where-Object {
        # A GPU counter value describes the interval ending at its timestamp.
        $_.Timestamp -ge $started.AddSeconds(1) -and $_.Timestamp -le $ended
    })
    $gpu = @($gpuWindows | Where-Object { $null -ne $_.BusiestEngine } | ForEach-Object BusiestEngine)
} finally {
    if ($gpuJob) { Remove-Job -Job $gpuJob -Force }
}
Start-Sleep -Milliseconds 2250
$verified = @(Measure-VerifiedFrameSamples -Samples @(Read-PillferFrameSamples -Path $TracePath -ProcessId $process.Id) -Start $started -End $ended -Expected $Scenario)
$cpu = 100 * ($cpuEnd - $cpuStart) / $timer.Elapsed.TotalSeconds / [Environment]::ProcessorCount
$traceSeconds = ($verified | ForEach-Object { ($_.End - $_.Start).TotalSeconds } | Measure-Object -Sum).Sum
$captured = ($verified | Measure-Object Captured -Sum).Sum
$presented = ($verified | Measure-Object Presented -Sum).Sum
[PSCustomObject]@{
    Scenario = $Scenario
    Build = $Build
    LogicalProcessors = [Environment]::ProcessorCount
    Seconds = [math]::Round($timer.Elapsed.TotalSeconds, 2)
    CpuPercent = [math]::Round($cpu, 3)
    MemorySamples = $ram.Count
    WorkingSetMiB = [math]::Round(($ram | Measure-Object -Average).Average, 2)
    PeakWorkingSetMiB = [math]::Round(($ram | Measure-Object -Maximum).Maximum, 2)
    PrivateBytesMiB = [math]::Round(($privateBytes | Measure-Object -Average).Average, 2)
    PeakPrivateBytesMiB = [math]::Round(($privateBytes | Measure-Object -Maximum).Maximum, 2)
    CompleteFrameSamples = $verified.Count
    FrameTraceSeconds = [math]::Round($traceSeconds, 3)
    PresentedFrames = $presented
    PresentedFramesPerSecond = if ($traceSeconds -gt 0) { [math]::Round($presented / $traceSeconds, 2) } else { $null }
    CapturedFrames = $captured
    CapturedFramesPerSecond = if ($traceSeconds -gt 0) { [math]::Round($captured / $traceSeconds, 2) } else { $null }
    DeferredFrames = ($verified | Measure-Object Deferred -Sum).Sum
    FailedFrames = ($verified | Measure-Object Failed -Sum).Sum
    InputSamples = if ($null -ne $verified[0].InputSamples) { ($verified | Measure-Object InputSamples -Sum).Sum }
    MaxInputQueueMs = if ($verified | Where-Object InputSamples -GT 0) { ($verified | Measure-Object MaxInputQueueMs -Maximum).Maximum }
    MaxRenderUs = if ($null -ne $verified[0].MaxRenderUs) { ($verified | Measure-Object MaxRenderUs -Maximum).Maximum }
    GpuCounterWindows = $gpuWindows.Count
    GpuSamples = $gpu.Count
    BusiestGpuEnginePercent = if ($gpu.Count) { [math]::Round(($gpu | Measure-Object -Average).Average, 3) } else { $null }
}
