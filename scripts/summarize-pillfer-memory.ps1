# Correlate samples with trace intervals from the same process. No window control.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Csv,
    [string]$TracePath,
    [ValidateRange(1,60000)][int]$StartupMs = 5000,
    [ValidateRange(1,60000)][int]$TransitionMs = 1000
)
$ErrorActionPreference = 'Stop'
$culture = [Globalization.CultureInfo]::InvariantCulture
$first = Import-Csv -LiteralPath $Csv | Select-Object -First 1
if (!$first -or [int]$first.ProcessId -le 0) { throw 'Missing process samples.' }
$targetId = [int]$first.ProcessId
$views = [Collections.Generic.List[object]]::new()
$frames = [Collections.Generic.List[object]]::new()
if ($TracePath) {
    # Pillfer keeps its log open for append and may rotate it during a restart.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $file = [IO.File]::Open((Resolve-Path -LiteralPath $TracePath).Path, 'Open', 'Read', $share)
    $reader = [IO.StreamReader]::new($file)
    try {
        while ($null -ne ($line = $reader.ReadLine())) {
            if ($line -notmatch "^([0-9T:.+Z-]+)\s+.*frame (sample|view) process_id=$targetId\s+(.+)$") { continue }
            $time = [DateTimeOffset]::Parse($Matches[1], $culture)
            $kind = $Matches[2]
            $fields = $Matches[3]
            if ($kind -eq 'sample' -and $fields -match '^scenario=(\w+) elapsed_ms=(\d+)\b') {
                $frames.Add([pscustomobject]@{ Start = $time.AddMilliseconds(-[double]$Matches[2]); End = $time; Label = $Matches[1] })
            } elseif ($kind -eq 'view' -and $fields -match '^initial=false mode=(\w+) material=(\w+) visible=(\w+) live=(\w+) quick_open=(\w+) tab=(\w+) tools_sub=(\w+)') {
                $label = "$($Matches[1])/$($Matches[2]) visible=$($Matches[3]) live=$($Matches[4]) quick=$($Matches[5])"
                if ($Matches[1] -eq 'Expanded') {
                    $label += "/$($Matches[6])"
                    if ($Matches[6] -eq 'Tools') { $label += "/$($Matches[7])" }
                }
                $views.Add([pscustomobject]@{ Start = $time; End = $time.AddMilliseconds($TransitionMs); Label = $label })
            }
        }
    } finally {
        $reader.Dispose()
    }
    foreach ($list in @($views, $frames)) {
        for ($i = 1; $i -lt $list.Count; $i++) {
            if ($list[$i].Start -lt $list[$i-1].Start) { throw 'Unordered frame trace.' }
        }
    }
}

function Write-PillferMemoryPeriod($Period) {
    [pscustomobject]@{
        ProcessId = $targetId
        Phase = $Period.Phase
        View = $Period.View
        StartMs = $Period.Start
        EndMs = $Period.End
        Samples = $Period.CountSamples
        AverageWorkingSetMiB = [math]::Round($Period.SumWs / $Period.CountSamples / 1MB, 2)
        PeakWorkingSetMiB = [math]::Round($Period.PeakWs / 1MB, 2)
        AveragePrivateMiB = [math]::Round($Period.SumPrivate / $Period.CountSamples / 1MB, 2)
        PeakPrivateMiB = [math]::Round($Period.PeakPrivate / 1MB, 2)
        PrivateDeltaMiB = [math]::Round(($Period.LastPrivate - $Period.FirstPrivate) / 1MB, 3)
    }
}

$viewIndex = -1
$frameIndex = 0
$period = $null
$lastTime = $null
$lastMs = -1
Import-Csv -LiteralPath $Csv | ForEach-Object {
    if ([int]$_.ProcessId -ne $targetId) { throw 'Mixed process IDs in memory samples.' }
    $time = [DateTimeOffset]::Parse($_.Utc, $culture)
    $ms = [long]$_.ElapsedMs
    if ($ms -lt $lastMs -or ($lastTime -and $time -lt $lastTime)) { throw 'Unordered memory samples.' }
    $lastMs = $ms
    $lastTime = $time
    $ws = [long]$_.WorkingSetBytes
    $private = [long]$_.PrivateBytes
    if ($ws -le 0 -or $private -le 0) { throw 'Missing or invalid memory counters.' }
    while ($viewIndex + 1 -lt $views.Count -and $views[$viewIndex + 1].Start -le $time) { $viewIndex++ }
    while ($frameIndex -lt $frames.Count -and $frames[$frameIndex].End -le $time) { $frameIndex++ }
    $phase = 'Unverified'
    $view = ''
    if ($_.ProcessAgeMs -ne $null -and $_.ProcessAgeMs -ne '' -and [long]$_.ProcessAgeMs -lt $StartupMs) {
        $phase = 'Startup'
    } elseif ($viewIndex -ge 0 -and $time -lt $views[$viewIndex].End) {
        $phase = 'Transition'
        $view = $views[$viewIndex].Label
    } elseif ($frameIndex -lt $frames.Count -and $frames[$frameIndex].Start -le $time) {
        $phase = $frames[$frameIndex].Label
    }
    if (!$period -or $period.Phase -ne $phase -or $period.View -ne $view) {
        if ($period) { Write-PillferMemoryPeriod $period }
        $period = @{ Phase=$phase; View=$view; Start=$ms; CountSamples=0; FirstPrivate=$private
            SumWs=0L; SumPrivate=0L; PeakWs=0L; PeakPrivate=0L }
    }
    $period.End = $ms
    $period.LastPrivate = $private
    $period.CountSamples++
    $period.SumWs += $ws
    $period.SumPrivate += $private
    $period.PeakWs = [math]::Max($period.PeakWs, $ws)
    $period.PeakPrivate = [math]::Max($period.PeakPrivate, $private)
}
if ($period) { Write-PillferMemoryPeriod $period }
