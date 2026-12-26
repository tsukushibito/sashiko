# Build for this checkout. Keep the launcher's executable independent of
# later Cargo builds that select a different feature set in target/release.
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)]
    [string] $RunDirectory,
    [switch] $Offline
)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "../../..")).Path
$run = (Resolve-Path -LiteralPath $RunDirectory).Path
$assets = Join-Path $run "game"
if (-not (Test-Path -LiteralPath (Join-Path $assets "world/current") -PathType Leaf)) {
    throw "Prepare game assets in $run with examples/echoes-of-the-valley/pipeline/prepare.py first."
}

Push-Location -LiteralPath $root
try {
    $flags = @("build", "--locked", "--release", "-p", "echoes-of-the-valley",
               "--features", "review", "--bin", "valley-review", "--target-dir", "target")
    if ($Offline) { $flags += "--offline" }
    cargo @flags
    if ($LASTEXITCODE -ne 0) { throw "Review build failed ($LASTEXITCODE)." }
    # Refresh just the standard shader modules. Do not cook a new world
    # or replace the active pointer in a previously prepared game.
    foreach ($api in @("vulkan", "d3d12")) {
        $destination = Join-Path $assets "shaders/$api"
        New-Item -Path $destination -ItemType Directory -Force | Out-Null
        Get-ChildItem -LiteralPath "crates/sashiko-renderer-pbr/standard-shaders/$api" |
            Copy-Item -Destination $destination -Recurse -Force
        Get-ChildItem -LiteralPath "crates/sashiko-renderer-pbr/canvas-shaders/$api" -Filter "canvas*.frag.*" |
            Copy-Item -Destination $destination -Force
    }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    Copy-Item -LiteralPath (Join-Path $target 'release/valley-review.exe') -Destination $run -Force
    Copy-Item -LiteralPath "examples/echoes-of-the-valley/pipeline/World-Review.cmd" -Destination $run -Force
    Write-Output (Join-Path $run "World-Review.cmd")
} finally {
    Pop-Location
}
