[CmdletBinding()]
param([string]$Destination = 'target/release-bundle')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $null = New-Item -ItemType Directory -Path $Destination -Force
    $exe = Join-Path $Destination 'pillfer-win-x64.exe'
    $zip = Join-Path $Destination 'pillfer-win-x64.zip'
    $source = Get-Item -LiteralPath 'target/release/pillfer.exe'
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"$').Matches[0].Groups[1].Value
    if ($source.VersionInfo.ProductVersion -ne $version) { throw "Build Pillfer $version before packaging." }
    if ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version") { throw 'Tag does not match Cargo.toml.' }
    Copy-Item -LiteralPath $source.FullName -Destination $exe -Force
    Compress-Archive -LiteralPath $exe, 'README.md', 'README.vi.md', 'RELEASE-NOTES.md', 'LICENSE' -DestinationPath $zip -Force
    $hashes = foreach ($path in @($exe, $zip)) {
        $digest = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $(Split-Path $path -Leaf)"
    }
    $hashes | Set-Content -LiteralPath (Join-Path $Destination 'SHA256SUMS.txt') -Encoding ascii
    $hashes
} finally {
    Pop-Location
}
