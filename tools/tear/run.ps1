#Requires -Version 7.3
[CmdletBinding()]
param(
    [ValidateSet('all', 'paths', 'layout', 'drafts', 'team', 'images', 'links', 'place', 'tokens', 'voice', 'prototypes', 'prototype_states', 'motion', 'ink-edits', 'ink-fields', 'ink-layers', 'ink-components', 'ink-prototypes', 'ink-owner', 'ink-recovery', 'ink-mcp')]
    [string]$Model = 'all',
    [uint64]$Seed = 42,
    [ValidateRange(1, 1000000)][int]$Runs = 100,
    [ValidateRange(1, 512)][int]$Steps = 32,
    [string]$Replay,
    [ValidatePattern('^[a-zA-Z_][a-zA-Z0-9_]*$')][string]$Property,
    [switch]$PlantBug
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($PlantBug -and $Model -ne 'ink-edits') { throw 'Use -PlantBug with -Model ink-edits.' }
if ($Replay -and $Model -eq 'all') { throw 'Choose the failing -Model to replay.' }
$properties = 'paths', 'layout', 'drafts', 'team', 'images', 'links', 'place', 'tokens', 'voice', 'prototypes', 'prototype_states', 'motion'
$quick = 'ink-edits', 'ink-fields', 'ink-layers', 'ink-components', 'ink-prototypes', 'ink-owner'
# These start processes or wait for disk writes, so the full suite divides their trials.
$slow = [ordered]@{ 'ink-recovery' = 3; 'ink-mcp' = 10 }
if ($Property -and $Model -notin $properties) { throw "Use -Property with -Model $($properties -join ', ')." }
if ($Replay -and $Model -in $properties -and !$Property) { throw 'Name the failing -Property to replay.' }

function Get-TearExecutable {
    $version = '0.4.0'
    $platform = ((rustc -vV | Select-String '^host: ').Line -split ' ')[1]
    $digest = @{
        'x86_64-pc-windows-msvc' = '74929cc45e13d3f22206420e6144b2453ab6bb8487288cd45c789020a07e7b3f'
        'aarch64-apple-darwin' = 'fb77325173b8660bb5395e0dea41222d4b065c109d0e385e145f91c048af360e'
    }[$platform]
    if (!$digest) { throw "No pinned Tear binary for $platform. See docs/tear.md." }
    $name = "tear-$version-$platform"
    $cache = New-Item -ItemType Directory -Force ".ink-local/tear-$version"
    $archive = Join-Path $cache "$name.tar.gz"
    if (!(Test-Path -LiteralPath $archive) -or (Get-FileHash $archive).Hash -ne $digest) {
        Invoke-WebRequest "https://github.com/anomalyco/tear/releases/download/v$version/$name.tar.gz" -OutFile $archive
    }
    if ((Get-FileHash $archive).Hash -ne $digest) { throw "Unexpected SHA-256 for $name" }
    # GNU tar reads a drive letter as a host name, so only pass relative paths.
    Push-Location $cache
    try { tar -xzf "$name.tar.gz" } finally { Pop-Location }
    $binary = if ($IsWindows) { 'tear.exe' } else { 'tear' }
    Join-Path $cache "$name/$binary"
}

Push-Location "$PSScriptRoot/../.."
$localRun = $IsWindows -and !$env:CI
$runLock = $null
$compiler = $null
$job = $null
$oldBuild = $env:CARGO_TARGET_DIR, $env:CARGO_BUILD_BUILD_DIR, $env:INK_DATA_DIR
$oldTest = $env:PBT_SEED, $env:PBT_MAX_RUNS, $env:PBT_REPLAY
try {
    if ($localRun) {
        . "$PSScriptRoot/../dev/coordination.ps1"
        $requested = [datetime]::UtcNow.Ticks
        $reports = New-Item -ItemType Directory -Force '.ink-local/tear-reports'
        $runLock = Enter-InkLock "$reports\run.lock"
        $lastRun = "$PWD\.ink-local\tear-last.json"
        $key = "$Model|$Seed|$Runs|$Steps|$Property"
        $stamp = Get-InkInputs $PWD.Path Tear
        $last = Read-InkRecord $lastRun
        if (!$Replay -and !$PlantBug -and $last.Finished -ge $requested -and
            $last.Options -ceq $key -and $last.Source -eq $stamp) {
            Write-Output "Shared the overlapping Tear run for $Model in $PWD"
            return
        }
        $job = New-InkWork $PWD.Path Tear $Model
        $job.Log = $reports.FullName
        $compiler = Enter-InkCompiler $job
    }
    $env:CARGO_TARGET_DIR = "$PWD/.ink-local/tear-target"
    $env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
    $env:INK_DATA_DIR = "$env:CARGO_TARGET_DIR/ink-data"
    $manifest = 'tools/tear/Cargo.toml'
    foreach ($suite in $properties | Where-Object { $Model -in 'all', $_ }) {
        $env:PBT_SEED = "$Seed"
        $env:PBT_MAX_RUNS = "$Runs"
        $env:PBT_REPLAY = $Replay
        $cases = @('test', '--locked', '--manifest-path', $manifest, '--test', $suite)
        if ($Property) {
            $cases += @('--', '--exact', $Property, '--show-output')
            $selected = cargo @cases --list
            if ($selected -cnotcontains "${Property}: test") { throw "Unknown $suite property $Property" }
        }
        cargo @cases
    }
    if ($Model -notin $properties) {
        cargo build --locked --manifest-path $manifest
        if ($compiler) {
            $compiler.Dispose()
            $compiler = $null
            $job.Status = 'Testing'
            Write-InkRecord "$inkWorkDir\$PID.json" $job
        }
        $tear = Get-TearExecutable
        $reports = New-Item -ItemType Directory -Force '.ink-local/tear-reports'
        $groups = if ($Model -eq 'all') {
            @{ Name = 'all'; Models = $quick; Runs = $Runs }
            foreach ($name in $slow.Keys) { @{ Name = $name; Models = @($name); Runs = [Math]::Ceiling($Runs / $slow[$name]) } }
        } else {
            @{ Name = $Model; Models = @($Model); Runs = $Runs }
        }
        foreach ($group in $groups) {
            $options = @('--no-build', '--out', "$reports/$($group.Name).json")
            foreach ($name in $group.Models) { $options += @('--test', $name) }
            if ($PlantBug) { $options += '--plant-bug' }
            if ($Replay) {
                $options += @('--replay', $Replay, '--twice', '--masks', 'run')
            } else {
                $options += @('--seed', $Seed, '--runs', $group.Runs, '--max-steps', $Steps)
            }
            & $tear test tools/tear @options
        }
    }
    if ($localRun -and !$Replay -and !$PlantBug -and (Get-InkInputs $PWD.Path Tear) -eq $stamp) {
        Write-InkRecord $lastRun @{ Options = $key; Source = $stamp; Finished = [datetime]::UtcNow.Ticks }
    }
} finally {
    $env:CARGO_TARGET_DIR, $env:CARGO_BUILD_BUILD_DIR, $env:INK_DATA_DIR = $oldBuild
    $env:PBT_SEED, $env:PBT_MAX_RUNS, $env:PBT_REPLAY = $oldTest
    if ($compiler) { $compiler.Dispose() }
    if ($job) { Complete-InkWork }
    if ($runLock) { $runLock.Dispose() }
    Pop-Location
}
