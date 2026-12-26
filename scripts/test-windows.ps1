# Run with Windows PowerShell 5.1. Creates one paused, muted local player.
# No transport commands are sent to any other application.
[CmdletBinding()]
param([string]$MediaPath, [ValidateRange(0,256)][int]$ArtworkChanges = 0, [switch]$ArtworkOnly)

$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSEdition -ne 'Desktop') {
    throw 'Run powershell.exe -NoProfile -File scripts/test-windows.ps1'
}
if ($ArtworkOnly -and !$ArtworkChanges) { throw '-ArtworkOnly requires -ArtworkChanges.' }
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$managerType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime]
$propsType = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties, Windows.Media.Control, ContentType=WindowsRuntime]
$fileType = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$refType = [Windows.Storage.Streams.RandomAccessStreamReference, Windows.Storage.Streams, ContentType=WindowsRuntime]
$sourceType = [Windows.Media.Core.MediaSource, Windows.Media.Core, ContentType=WindowsRuntime]
$playerType = [Windows.Media.Playback.MediaPlayer, Windows.Media.Playback, ContentType=WindowsRuntime]
$null = [Windows.Media.MediaPlaybackType, Windows.Media, ContentType=WindowsRuntime]
$null = [Windows.Media.MediaPlaybackStatus, Windows.Media, ContentType=WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Length -eq 1 -and
    $_.GetGenericArguments().Length -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
} | Select-Object -First 1

function Read-WinRTResult($operation, $type) {
    $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
    if (!$task.Wait(3000)) { throw 'Windows media operation timed out' }
    return $task.Result
}

function Assert-IdleMedia($manager) {
    foreach ($session in $manager.GetSessions()) {
        if ($session.GetPlaybackInfo().PlaybackStatus -eq 'Playing') {
            throw 'Another application is playing media. Retry when playback is idle.'
        }
    }
}

function Find-TestMedia($manager, [string]$title) {
    foreach ($session in $manager.GetSessions()) {
        try { $properties = Read-WinRTResult ($session.TryGetMediaPropertiesAsync()) $propsType }
        catch { continue }
        if ($properties.Title -eq $title) { return $properties }
    }
}

function Write-SilentWave([IO.Stream]$stream) {
    # One second of mono 16-bit PCM at 8 kHz.
    $writer = [IO.BinaryWriter]::new($stream)
    try {
        $writer.Write([Text.Encoding]::ASCII.GetBytes('RIFF'))
        $writer.Write([int]16036)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
        $writer.Write([int]16)
        $writer.Write([int16]1)
        $writer.Write([int16]1)
        $writer.Write([int]8000)
        $writer.Write([int]16000)
        $writer.Write([int16]2)
        $writer.Write([int16]16)
        $writer.Write([Text.Encoding]::ASCII.GetBytes('data'))
        $writer.Write([int]16000)
        $writer.Write([byte[]]::new(16000))
    } finally { $writer.Dispose() }
}

function Measure-ArtworkChanges([string]$testExe, $updater, [string]$title, [int]$changes) {
    $names = @('compact-pill.png', 'expanded-glass.png', 'macbook-notch.png', 'pillfer-logo.png')
    $covers = foreach ($name in $names) {
        $path = (Resolve-Path -LiteralPath "docs/assets/$name").Path
        $file = Read-WinRTResult ($fileType::GetFileFromPathAsync($path)) $fileType
        $refType::CreateFromFile($file)
    }
    $run = Join-Path (Resolve-Path target).Path ("artwork-" + [guid]::NewGuid())
    $log = "$run.log"
    $csv = "$run.csv"
    $saved = $env:PILLFER_TEST_ARTWORK_CHANGES
    $savedTitle = $env:PILLFER_TEST_ARTWORK_TITLE
    try {
        $env:PILLFER_TEST_ARTWORK_CHANGES = "$changes"
        $env:PILLFER_TEST_ARTWORK_TITLE = $title
        $process = Start-Process -FilePath $testExe -WindowStyle Hidden -PassThru -RedirectStandardOutput $log -RedirectStandardError "$run.err" -ArgumentList @(
            '--exact', 'media::live_thumbnail', '--ignored', '--nocapture', '--test-threads=1'
        )
    } finally {
        $env:PILLFER_TEST_ARTWORK_CHANGES = $saved
        $env:PILLFER_TEST_ARTWORK_TITLE = $savedTitle
    }
    $null = $process.Handle
    $next = 0
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $deadline = 12000
    $peakWorking = $peakPrivate = 0
    $writer = [IO.StreamWriter]::new($csv)
    try {
        $writer.WriteLine('ElapsedMs,AwaitingCover,WorkingSetBytes,PrivateBytes,PeakWorkingSetBytes')
        do {
            $process.Refresh()
            if ($process.HasExited) { break }
            $ws = $process.WorkingSet64
            $private = $process.PrivateMemorySize64
            $peakWorking = [Math]::Max([long]$peakWorking, $process.PeakWorkingSet64)
            $peakPrivate = [Math]::Max([long]$peakPrivate, $private)
            $writer.WriteLine("$($watch.ElapsedMilliseconds),$next,$ws,$private,$peakWorking")
            $line = Get-Content -LiteralPath $log -Tail 1
            if ($next -lt $changes -and $line -match "PILLFER_COVER_OK=$next$") {
                if (!$ArtworkOnly) { Assert-IdleMedia $manager }
                $updater.Thumbnail = $covers[$next % $covers.Count]
                $next++
                $updater.MusicProperties.Title = "$title-$next"
                $updater.Update()
                $deadline = $watch.ElapsedMilliseconds + 12000
            }
            if ($watch.ElapsedMilliseconds -gt $deadline) { throw "Timeout. Check $log" }
            Start-Sleep -Milliseconds 25
        } while ($true)
        $process.WaitForExit()
        if ($process.ExitCode -ne 0 -or !(Select-String -LiteralPath $log -Pattern "PILLFER_COVER_OK=$changes$" -Quiet)) {
            throw "Artwork check failed. See $log and $run.err"
        }
        Write-Output "Verified $changes Windows artwork changes. Peak working set $peakWorking bytes, sampled peak private $peakPrivate bytes. CSV $csv"
    } finally {
        $writer.Dispose()
        $process.Dispose()
    }
}

Push-Location -LiteralPath (Join-Path $PSScriptRoot '..')
$temporary = $player = $source = $smtc = $null
try {
    cargo test --workspace --offline --locked --quiet --no-run
    if ($LASTEXITCODE -ne 0) { throw 'Test build failed' }
    if ($ArtworkChanges) {
        $build = cargo test --workspace --offline --locked --quiet --no-run --message-format=json
        if ($LASTEXITCODE -ne 0) { throw 'Failed to find test harness' }
        $test = $build | ForEach-Object { ConvertFrom-Json $_ } | Where-Object {
            $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'island_providers' -and $_.profile.test -and $_.executable
        } | Select-Object -First 1
        if (!$test) { throw 'No provider test executable' }
    }
    $manager = Read-WinRTResult ($managerType::RequestAsync()) $managerType
    if (!$ArtworkOnly) { Assert-IdleMedia $manager }
    if (!$MediaPath) {
        $path = Join-Path ([IO.Path]::GetTempPath()) ("pillfer-" + [Guid]::NewGuid() + ".wav")
        $stream = [IO.File]::Open($path, 'CreateNew', 'Write', 'None')
        $temporary = $path
        Write-SilentWave $stream
        $MediaPath = $path
    }
    $art = Read-WinRTResult ($fileType::GetFileFromPathAsync((Resolve-Path -LiteralPath 'docs/assets/pillfer-logo.png').Path)) $fileType
    $media = Read-WinRTResult ($fileType::GetFileFromPathAsync((Resolve-Path -LiteralPath $MediaPath).Path)) $fileType
    $player = $playerType::new()
    $player.CommandManager.IsEnabled = $false
    $player.AutoPlay = $false
    $player.IsMuted = $true
    $source = $sourceType::CreateFromStorageFile($media)
    $player.Source = $source
    $smtc = $player.SystemMediaTransportControls
    $smtc.IsEnabled = $true
    $smtc.IsPlayEnabled = $true
    $smtc.IsPauseEnabled = $true
    $updater = $smtc.DisplayUpdater
    $updater.Type = [Windows.Media.MediaPlaybackType]::Music
    $title = 'Pillfer artwork test ' + $PID
    $updater.MusicProperties.Title = $title
    $updater.MusicProperties.Artist = 'Pillfer'
    $updater.Thumbnail = $refType::CreateFromFile($art)
    $updater.Update()
    $smtc.PlaybackStatus = [Windows.Media.MediaPlaybackStatus]::Paused
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 150
        if ($ArtworkOnly) {
            $info = Find-TestMedia $manager $title
        } else {
            Assert-IdleMedia $manager
            $current = $manager.GetCurrentSession()
            $info = if ($null -ne $current) { Read-WinRTResult ($current.TryGetMediaPropertiesAsync()) $propsType }
        }
        if ($null -ne $info -and $info.Title -eq $title -and $null -ne $info.Thumbnail -and
            $player.PlaybackSession.PlaybackState -eq 'Paused') { break }
        if ($timer.Elapsed.TotalSeconds -ge 8) { throw 'Windows did not expose the paused test session with artwork' }
    } while ($true)
    Write-Output 'Confirmed a paused Windows media session with local artwork'
    if (!$ArtworkOnly) {
        cargo test --workspace --offline --locked --no-fail-fast --quiet -- --include-ignored --test-threads=1 --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'Windows tests failed' }
    }
    if ($ArtworkChanges) { Measure-ArtworkChanges $test.executable $updater $title $ArtworkChanges }
} finally {
    try {
        if ($null -ne $smtc) { $smtc.IsEnabled = $false }
        if ($null -ne $player) { $player.Dispose() }
        if ($null -ne $source) { $source.Dispose() }
        if ($temporary) { Remove-Item -LiteralPath $temporary }
    } finally { Pop-Location }
}
