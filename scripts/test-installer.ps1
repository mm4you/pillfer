# Build throwaway installers with a separate app ID, shortcut directories and startup key.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InnoCompiler,
    [Parameter(Mandatory)][string]$Previous,
    [Parameter(Mandatory)][string]$Current
)
$ErrorActionPreference = 'Stop'
$compiler = (Resolve-Path -LiteralPath $InnoCompiler).Path
$source = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../installer/pillfer.iss')).Path
$id = 'PillferSetupTest-' + [guid]::NewGuid().ToString('N')
$root = Join-Path ([IO.Path]::GetTempPath()) $id
$app = Join-Path $root 'Install with spaces'
$installed = Join-Path $app 'pillfer.exe'
$testKey = "HKCU:\Software\$id"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($id)_is1"
$startup = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$shortcutDirs = @('Test Programs', 'Test Desktop')
$shell = New-Object -ComObject WScript.Shell

function Get-StartupEntry([string]$Path) {
    if (Test-Path -LiteralPath $Path) { (Get-Item -LiteralPath $Path).GetValue('Pillfer') }
}
function New-FixtureInstaller([string]$Folder, [string]$Name) {
    $package = (Resolve-Path -LiteralPath $Folder).Path
    $binary = Get-Item -LiteralPath (Join-Path $package 'pillfer-win-x64.exe')
    $version = $binary.VersionInfo.ProductVersion.Trim()
    if ($version -notmatch '^\d+\.\d+\.\d+([+-][\w.-]+)?$') { throw 'Invalid package version' }
    $hash = (Get-FileHash -LiteralPath $binary.FullName).Hash
    if (!(Select-String -LiteralPath (Join-Path $package 'SHA256SUMS.txt') -Pattern "^$hash\s+pillfer-win-x64\.exe$" -Quiet)) {
        throw "Package hash mismatch for $version"
    }
    & $compiler '/Qp' "/DTestInstance=$id" "/DAppVersion=$version" "/DPackageDirectory=$package" "/O$root" "/F$Name" $source | Out-Null
    if ($LASTEXITCODE) { throw "Inno compilation failed for $version" }
    [pscustomobject]@{ Setup = Join-Path $root "$Name.exe"; Hash = $hash; Version = $version }
}
function Invoke-FixtureSetup([string]$File, [string]$Options = '') {
    $arguments = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- ' + $Options
    $log = Join-Path $root 'setup.log'
    $arguments += ' /LOG="' + $log + '"'
    $proc = Start-Process -FilePath $File -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($proc.ExitCode) {
        Get-Content -LiteralPath $log -Tail 12
        throw "Setup exit code $($proc.ExitCode)"
    }
    Remove-Item -LiteralPath $log
}
function Assert-Installation($Package, [bool]$Enabled) {
    if ((Get-FileHash -LiteralPath $installed).Hash -ne $Package.Hash) { throw 'Installed binary mismatch' }
    if ((Get-ItemProperty -LiteralPath $uninstallKey).DisplayVersion -ne $Package.Version) { throw 'Uninstall version mismatch' }
    $command = Get-StartupEntry $testKey
    if ($Enabled -and $command -ne ('"' + $installed + '"')) { throw 'Missing quoted startup command' }
    if (!$Enabled -and $command) { throw 'Unexpected startup command' }
    foreach ($dir in $shortcutDirs) {
        $link = Join-Path $app "$dir\Pillfer.lnk"
        if ($dir -eq 'Test Desktop' -and !$Enabled) {
            if (Test-Path -LiteralPath $link) { throw 'Unexpected desktop shortcut' }
        } elseif (!(Test-Path -LiteralPath $link) -or $shell.CreateShortcut($link).TargetPath -ne $installed) {
            throw "Wrong shortcut in $dir"
        }
    }
    Write-Output "Verified $($Package.Version) startup and desktop=$Enabled"
}
function Uninstall-Fixture {
    $uninstaller = Join-Path $app 'unins000.exe'
    if (Test-Path -LiteralPath $uninstaller) { Invoke-FixtureSetup $uninstaller }
    foreach ($entry in @($installed, $uninstaller, $uninstallKey, "$app\Test Desktop\Pillfer.lnk", "$app\Test Programs\Pillfer.lnk")) {
        if (Test-Path -LiteralPath $entry) { throw "Uninstall left $entry" }
    }
}

$original = Get-StartupEntry $startup
foreach ($entry in @($root, $testKey, $uninstallKey)) {
    if (Test-Path -LiteralPath $entry) { throw "Unexpected existing test location $entry" }
}
$null = New-Item -ItemType Directory -Path $root
try {
    $old = New-FixtureInstaller $Previous 'previous'
    $new = New-FixtureInstaller $Current 'current'
    $location = '/DIR="' + $app + '"'
    Invoke-FixtureSetup $old.Setup "$location /TASKS=desktopicon,startup"
    Assert-Installation $old $true
    Invoke-FixtureSetup $new.Setup ''
    Assert-Installation $new $true
    Uninstall-Fixture
    if (Get-StartupEntry $testKey) { throw 'Uninstall left own startup entry' }

    Invoke-FixtureSetup $new.Setup $location
    Assert-Installation $new $false
    Invoke-FixtureSetup $new.Setup '/TASKS=desktopicon,startup'
    Assert-Installation $new $true
    # Turning startup off in Pillfer must survive the next upgrade.
    Remove-ItemProperty -LiteralPath $testKey -Name Pillfer
    Invoke-FixtureSetup $new.Setup ''
    if (Get-StartupEntry $testKey) { throw 'Setup re-enabled startup disabled in Pillfer' }
    Invoke-FixtureSetup $new.Setup '/MERGETASKS=startup'
    Assert-Installation $new $true
    Invoke-FixtureSetup $new.Setup '/MERGETASKS=!startup'
    if (Get-StartupEntry $testKey) { throw 'Setup ignored explicit startup opt-out' }
    # An opt-in made inside the application should survive a silent upgrade too.
    Set-ItemProperty -LiteralPath $testKey -Name Pillfer -Value ('"' + $installed + '"')
    Invoke-FixtureSetup $new.Setup ''
    Assert-Installation $new $true
    $other = '"C:\Other Folder\Pillfer.exe"'
    Set-ItemProperty -LiteralPath $testKey -Name Pillfer -Value $other
    Invoke-FixtureSetup $new.Setup ''
    if ((Get-StartupEntry $testKey) -ne $other) { throw 'Setup replaced another startup entry' }
    Uninstall-Fixture
    if ((Get-StartupEntry $testKey) -ne $other) { throw 'Removed another installation startup entry' }
    Write-Output 'Install, reinstall and uninstall verified in isolated locations.'
    if ($old.Version -ne $new.Version) { Write-Output "Verified upgrade $($old.Version) -> $($new.Version)" }
} finally {
    if (Test-Path -LiteralPath $uninstallKey) { Uninstall-Fixture }
    if (Test-Path -LiteralPath $testKey) {
        Remove-ItemProperty -LiteralPath $testKey -Name Pillfer -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $testKey
    }
    foreach ($file in @('previous.exe','current.exe')) {
        $path = Join-Path $root $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    }
    if (!(Get-ChildItem -LiteralPath $root -Force)) { Remove-Item -LiteralPath $root }
    if ((Get-StartupEntry $startup) -ne $original) { throw 'Windows startup registration changed' }
}
