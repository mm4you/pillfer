# Run while the overlay stays in the requested state. No changes to user settings.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Scenario,
    [ValidateRange(5,300)][int]$Seconds = 20,
    [string]$Build = 'working-tree'
)
$ErrorActionPreference = 'Stop'
$instances = @(Get-Process -Name pillfer)
if ($instances.Count -ne 1) { throw 'Expected one running Pillfer instance.' }
$process = $instances[0]
$pattern = "*pid_$($process.Id)_*"
$cpuStart = $process.TotalProcessorTime.TotalSeconds
$timer = [Diagnostics.Stopwatch]::StartNew()
$ram = [Collections.Generic.List[double]]::new()
$gpu = [Collections.Generic.List[double]]::new()
Get-Counter -Counter '\GPU Engine(*)\Utilization Percentage' -SampleInterval 1 -MaxSamples $Seconds -ErrorAction SilentlyContinue |
    ForEach-Object {
        $process.Refresh()
        if ($process.HasExited) { throw 'Pillfer exited during measurement.' }
        $ram.Add($process.WorkingSet64 / 1MB)
        $engines = @($_.CounterSamples | Where-Object { $_.InstanceName -like $pattern -and $_.Status -in 0,1 })
        if ($engines.Count) {
            $gpu.Add(($engines | Measure-Object -Property CookedValue -Maximum).Maximum)
        }
    }
$timer.Stop()
$process.Refresh()
if (!$ram.Count) { throw 'No performance samples. Check the GPU Engine counter name on this Windows installation.' }
$cpu = 100 * ($process.TotalProcessorTime.TotalSeconds - $cpuStart) / $timer.Elapsed.TotalSeconds / [Environment]::ProcessorCount
[PSCustomObject]@{
    Scenario = $Scenario
    Build = $Build
    LogicalProcessors = [Environment]::ProcessorCount
    Seconds = [math]::Round($timer.Elapsed.TotalSeconds, 2)
    CpuPercent = [math]::Round($cpu, 3)
    WorkingSetMiB = [math]::Round(($ram | Measure-Object -Average).Average, 2)
    GpuSamples = $gpu.Count
    BusiestGpuEnginePercent = if ($gpu.Count) { [math]::Round(($gpu | Measure-Object -Average).Average, 3) } else { $null }
}
