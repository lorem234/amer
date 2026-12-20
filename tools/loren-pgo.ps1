#requires -Version 7.0
<#
.SYNOPSIS
Build a local Loren training runtime or optimize it using a gameplay trace.
.DESCRIPTION
Run from a Windows MSVC developer shell with the pinned Rust toolchain and
llvm-tools-preview. Generate writes a separate bin/larp-loren.exe under target.
Use that runtime only in a separate test installation with the normal launcher.
Play a representative route and quit normally. Use merges the local counters
and builds the optimized runtime. Neither mode edits an installation, runs
the game, prepares shaders or uploads profiles. Keep the checkout in place.
.EXAMPLE
pwsh -File tools/loren-pgo.ps1 Generate
.EXAMPLE
pwsh -File tools/loren-pgo.ps1 Use
#>
[CmdletBinding()]
param([Parameter(Mandatory)][ValidateSet('Generate', 'Use')][string]$Mode, [string]$Installation)

$ErrorActionPreference = 'Stop'
$saved = @{}
foreach ($key in 'CARGO_PROFILE_RELEASE_LTO','CARGO_PROFILE_RELEASE_CODEGEN_UNITS',
                  'CARGO_ENCODED_RUSTFLAGS','CARGO_INCREMENTAL','LARP_BUILD','LARP_COMMIT') {
    $saved[$key] = [Environment]::GetEnvironmentVariable($key)
}
Push-Location (Split-Path $PSScriptRoot)
try {
    $revision = git rev-parse HEAD
    if ($LASTEXITCODE -or $revision -notmatch '^[0-9a-f]{40}$') { throw 'Missing Git revision' }
    git diff --quiet HEAD --
    if ($LASTEXITCODE) { throw 'Build training and optimized runtimes from the same clean revision' }
    $target = 'x86_64-pc-windows-msvc'
    $root = Join-Path $PWD "target/loren-pgo/$revision"
    $raw = Join-Path $root 'raw'
    if ($Installation) {
        if ($Mode -ne 'Use') { throw 'Installation is only a source of gameplay counters' }
        $raw = Join-Path (Resolve-Path -LiteralPath $Installation).Path "pgo/$revision/raw"
    }
    $data = Join-Path $root 'game.profdata'
    $out = Join-Path $root $Mode
    if ($Mode -eq 'Use' -and !(Get-ChildItem -LiteralPath $raw -Filter '*.profraw' -File -ErrorAction SilentlyContinue |
        Where-Object Length -gt 0)) {
        throw 'No gameplay profile for this revision. Complete an instrumented session first.'
    }
    if ($env:LLVM_PROFILE_FILE) { throw 'Unset LLVM_PROFILE_FILE so profiles stay in the revision directory' }
    $sysroot = rustc --print sysroot
    if ($LASTEXITCODE) { throw 'Pinned Rust compiler unavailable' }
    $merge = Join-Path $sysroot "lib/rustlib/$target/bin/llvm-profdata.exe"
    if (!(Test-Path -LiteralPath $merge)) { throw 'Install llvm-tools-preview for the repository toolchain' }
    $env:LARP_BUILD = '5.2.8.1-loren'
    $env:LARP_COMMIT = $revision
    $env:CARGO_INCREMENTAL = '0'
    # Match the normal Play release profile (Cargo.toml).
    Remove-Item -LiteralPath Env:CARGO_PROFILE_RELEASE_LTO,Env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS -ErrorAction SilentlyContinue
    $flags = @('-Ctarget-cpu=x86-64-v3')
    if ($Mode -eq 'Generate') {
        New-Item -Type Directory -Force -Path $raw | Out-Null
        $flags += @('--cfg', 'larp_pgo_collect', "-Cprofile-generate=$raw")
    } else {
        New-Item -ItemType Directory -Force -Path $root | Out-Null
        & $merge merge --failure-mode=any -o $data $raw
        if ($LASTEXITCODE) { throw 'Profile merge failed' }
        $flags += "-Cprofile-use=$data"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --locked --release --target $target --target-dir "$out/build" --bin larp
    if ($LASTEXITCODE) { throw 'Loren compilation failed' }
    New-Item -Type Directory -Force -Path "$out/bin" | Out-Null
    Copy-Item -LiteralPath "$out/build/$target/release/larp.exe" -Destination "$out/bin/larp-loren.exe"
    Get-FileHash -LiteralPath "$out/bin/larp-loren.exe" | Format-List
} finally {
    Pop-Location
    foreach ($key in $saved.Keys) {
        if ($null -eq $saved[$key]) {
            Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue
        } else {
            [Environment]::SetEnvironmentVariable($key, $saved[$key])
        }
    }
}
