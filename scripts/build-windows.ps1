# Package release binaries for Windows as a zip.
#
# Expects `cargo build --workspace --release --locked` to have been run first.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$Version = (Get-Content (Join-Path $Root "VERSION") -Raw).Trim()

if ($Version -notmatch '^\d+\.\d+\.\d+([-.+][0-9A-Za-z.-]+)?$') {
    throw "VERSION is not a valid semantic version: '$Version'"
}

$Dist = if ($env:DIST_DIR) { $env:DIST_DIR } else { Join-Path $Root "dist" }
$Bin = if ($env:BIN_DIR) { $env:BIN_DIR } else { Join-Path $Root "target\release" }

$arch = switch (($env:PROCESSOR_ARCHITECTURE).ToUpperInvariant()) {
    "AMD64" { "x86_64" }
    "ARM64" { "arm64" }
    "X86" { "x86" }
    default { $env:PROCESSOR_ARCHITECTURE.ToLowerInvariant() }
}

foreach ($binary in @("cloudalld.exe", "cloudall.exe")) {
    $path = Join-Path $Bin $binary
    if (-not (Test-Path $path)) {
        throw "$path not found; run 'cargo build --workspace --release --locked' first"
    }
}

$Name = "cloudall-$Version-windows-$arch"
$Stage = Join-Path $Dist $Name
New-Item -ItemType Directory -Path $Dist -Force | Out-Null
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Path $Stage -Force | Out-Null

Copy-Item (Join-Path $Bin "cloudalld.exe") $Stage
Copy-Item (Join-Path $Bin "cloudall.exe") $Stage
foreach ($doc in @("LICENSE", "README.md", "CHANGELOG.md")) {
    Copy-Item (Join-Path $Root $doc) $Stage
}

$Zip = Join-Path $Dist "$Name.zip"
if (Test-Path $Zip) { Remove-Item -Force $Zip }
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Zip

Write-Host "built $Zip"
