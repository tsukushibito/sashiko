[CmdletBinding()]
param([switch]$Verify)

$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$manifest = Join-Path $repository 'xtask/d3d12-bindings/Cargo.toml'
$destination = Join-Path $repository 'crates/sashiko-renderer-core/src/backends/d3d12/bindings.rs'
$temporary = Join-Path ([IO.Path]::GetTempPath()) ('renderer-d3d12-bindings-' + [Guid]::NewGuid().ToString('N') + '.rs')
try {
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repository 'target' }
    cargo run --locked --manifest-path $manifest --target-dir $target -- $temporary
    if ($LASTEXITCODE -ne 0) { throw 'D3D12 binding generation failed.' }
    # Formatting is part of the pinned Rust 1.99.0 generation conditions.
    rustfmt --edition 2024 $temporary
    if ($LASTEXITCODE -ne 0) { throw 'D3D12 binding formatting failed.' }
    $hash = (Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash
    if ($Verify) {
        if (-not (Test-Path -LiteralPath $destination -PathType Leaf) -or
            $hash -cne (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash) {
            throw 'Checked-in D3D12 bindings differ from fixed-input regeneration.'
        }
    } else {
        Copy-Item -LiteralPath $temporary -Destination $destination -Force
    }
    Write-Output "D3D12 bindings SHA256 $hash"
} finally {
    if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Force }
}
