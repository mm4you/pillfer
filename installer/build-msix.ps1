# Build an unsigned package under target. No installation or trust changes.
[CmdletBinding()]
param([string]$Publisher = 'CN=mm4you', [string]$MakeAppx,
      [string]$Destination)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\pillfer.exe'
if (!(Test-Path -LiteralPath $exe)) { throw 'Build with cargo build --release first.' }
$version = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "([0-9]+\.[0-9]+\.[0-9]+)(?:-alpha\.[0-9]+)?"$'
if ($version.Count -ne 1) { throw 'Expected one numeric workspace version.' }
$expected = $version.Line.Split('"')[1]
$binaryVersion = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
if ($binaryVersion -ne $expected) {
    throw "MSIX version mismatch. Expected $expected, found $binaryVersion. Rebuild the release binary."
}
$digest = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
if (!$MakeAppx) {
    $sdk = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots').KitsRoot10
    $MakeAppx = Get-ChildItem (Join-Path $sdk 'bin\*\x64\makeappx.exe') |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (!$MakeAppx) { throw 'Install the Windows SDK or pass -MakeAppx.' }
$stage = Join-Path $root ('target\msix\' + [guid]::NewGuid().ToString('N'))
$assets = Join-Path $stage 'Assets'
$null = New-Item -ItemType Directory -Path $assets -Force
Copy-Item -LiteralPath $exe -Destination $stage
[xml]$manifest = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'AppxManifest.xml') -Raw
$manifest.Package.Identity.Version = $version.Matches[0].Groups[1].Value + '.0'
if ($version.Line.Contains('-alpha.')) {
    $manifest.Package.Identity.Name = 'mm4you.Pillfer.Preview'
    $manifest.Package.Identity.Version = $version.Matches[0].Groups[1].Value + '.' + $version.Line.Split('.')[-1].Trim('"')
}
$manifest.Package.Identity.Publisher = $Publisher
$manifest.Save((Join-Path $stage 'AppxManifest.xml'))
Add-Type -AssemblyName System.Drawing
$iconPath = Join-Path $root 'crates\island-app\assets\pillfer.ico'
foreach ($entry in @{StoreLogo=50; Square44=44; Square150=150}.GetEnumerator()) {
    $size = $entry.Value
    $icon = [Drawing.Icon]::new($iconPath, $size, $size)
    $bitmap = [Drawing.Bitmap]::new($size, $size)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.DrawIcon($icon, [Drawing.Rectangle]::new(0, 0, $size, $size))
        $bitmap.Save((Join-Path $assets ($entry.Key + '.png')), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
        $icon.Dispose()
    }
}
if (!$Destination) { $Destination = Join-Path $root 'target\release' }
$outputDirectory = New-Item -ItemType Directory -Path $Destination -Force
$package = Join-Path $outputDirectory.FullName 'pillfer-win-x64-unsigned.msix'
$candidate = "$stage.msix"
& $MakeAppx pack /o /d $stage /p $candidate
if ($LASTEXITCODE -ne 0) { throw 'Windows SDK package validation failed.' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($candidate)
try {
    $entry = $archive.GetEntry('pillfer.exe')
    if (!$entry) { throw 'Missing pillfer.exe in MSIX.' }
    $stream = $entry.Open()
    try {
        if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -ne $digest) {
            throw 'MSIX executable differs from the release binary.'
        }
    } finally { $stream.Dispose() }
} finally { $archive.Dispose() }
Move-Item -LiteralPath $candidate -Destination $package -Force
Get-Item -LiteralPath $package
