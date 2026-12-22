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

Use -Recording builds this revision with an earlier revision's game.profdata.
The compiler finds a private function by its codegen unit as well as its name,
and units are renumbered as code changes, so an old recording silently stops
matching. A first build lists what it could not find; those functions are
relabelled where name and control flow hash still agree, then it builds again.
Functions that really changed stay without counters until the next training.
.EXAMPLE
pwsh -File tools/loren-pgo.ps1 Generate
.EXAMPLE
pwsh -File tools/loren-pgo.ps1 Use
.EXAMPLE
pwsh -File tools/loren-pgo.ps1 Use -Recording target/loren-pgo/<revision>/game.profdata
#>
[CmdletBinding()]
param([Parameter(Mandatory)][ValidateSet('Generate', 'Use')][string]$Mode, [string]$Installation, [string]$Recording)

# Adds the labels in $Wanted ("label<tab>hash") to a text profile. Returns how many were found.
function Add-CarriedLabels([string]$Text, [Collections.Generic.HashSet[string]]$Wanted, [string]$Destination) {
    $byName = @{}
    foreach ($entry in $Wanted) {
        $label, $hash = $entry -split "`t"
        $key = ($label -replace '^[^;]*;', '') + "`t" + $hash
        if (!$byName.ContainsKey($key)) { $byName[$key] = [Collections.Generic.List[string]]::new() }
        $byName[$key].Add($label)
    }
    $best = @{}
    $writer = [IO.StreamWriter]::new($Destination)
    $writer.NewLine = "`n"
    try {
        $record = [Collections.Generic.List[string]]::new()
        # Several units can hold copies of one function. Keep the busiest.
        $consider = {
            if ($record.Count -gt 5 -and $record[1] -eq '# Func Hash:') {
                $key = ($record[0] -replace '^[^;]*;', '') + "`t" + $record[2]
                if ($byName.ContainsKey($key)) {
                    $sum = [decimal]0
                    for ($i = 6; $i -lt 6 + [int]$record[4]; $i++) { $sum += [decimal]$record[$i] }
                    if (!$best.ContainsKey($key) -or $sum -gt $best[$key].Sum) {
                        $best[$key] = @{ Sum = $sum; Lines = $record.GetRange(1, $record.Count - 1) }
                    }
                }
            }
            $record.Clear()
        }
        foreach ($line in [IO.File]::ReadLines($Text)) {
            $writer.WriteLine($line)
            if ($line -eq '') { . $consider }
            elseif ($record.Count -or !($line.StartsWith('#') -or $line.StartsWith(':'))) { $record.Add($line) }
        }
        $writer.WriteLine()
        . $consider
        $found = 0
        foreach ($key in $best.Keys) {
            foreach ($label in $byName[$key]) {
                $writer.WriteLine($label)
                foreach ($line in $best[$key].Lines) { $writer.WriteLine($line) }
                $writer.WriteLine()
                $found++
            }
        }
    } finally { $writer.Dispose() }
    $found
}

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
    if ($Recording) {
        if ($Mode -ne 'Use' -or $Installation) { throw 'Recording is only for Use, without Installation' }
        $Recording = (Resolve-Path -LiteralPath $Recording).Path
    }
    if ($Mode -eq 'Use' -and !$Recording -and !(Get-ChildItem -LiteralPath $raw -Filter '*.profraw' -File -ErrorAction SilentlyContinue |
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
        if ($Recording) {
            $data = Join-Path $root 'carried.profdata'
            $env:CARGO_ENCODED_RUSTFLAGS = ($flags + "-Cprofile-use=$Recording" + '-Cllvm-args=-pgo-warn-missing-function') -join [char]31
            $log = Join-Path $root 'carry.log'
            cargo build --locked --release --target $target --target-dir "$out/carry" --bin larp *> $log
            if ($LASTEXITCODE) { throw "Loren compilation failed, see $log" }
            $wanted = [Collections.Generic.HashSet[string]]::new()
            foreach ($m in Select-String -LiteralPath $log -Pattern '(\S+): no profile data available for function (\S+) Hash = (\d+)') {
                $unit, $name, $hash = $m.Matches[0].Groups[1..3].Value
                # Private functions are found as "unit;name", the others by name.
                # The message does not say which, and an unused label is ignored.
                [void]$wanted.Add("$unit;$name`t$hash")
                [void]$wanted.Add("$name`t$hash")
            }
            $text = Join-Path $root 'recording.txt'
            & $merge merge -text -o $text $Recording
            if ($LASTEXITCODE) { throw 'Recording could not be read' }
            $carried = Add-CarriedLabels $text $wanted (Join-Path $root 'carried.txt')
            Write-Host "Labels without counters: $($wanted.Count), carried over: $carried"
            & $merge merge --failure-mode=any -o $data (Join-Path $root 'carried.txt')
        } else {
            & $merge merge --failure-mode=any -o $data $raw
        }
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
