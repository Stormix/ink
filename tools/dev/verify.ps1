#Requires -Version 7.4
[CmdletBinding()]
param(
    [ValidateSet('UI','Full')][string]$Scope = 'UI',
    [scriptblock]$Steps
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$root = (Get-Item -LiteralPath "$PSScriptRoot\..\..").FullName
$build = & "$root\dev.ps1" -Build -Scope $Scope
$id = [guid]::NewGuid().ToString('N')
$run = "$root\.ink-local\verify-ink\$id"
$proof = [IO.Directory]::CreateDirectory("$run\proof").FullName
$work = "$run\scratch"
$doc = "$work\Board.ink"
$tags = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)

function New-InkArtifact([ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$Tag) {
    if (!$tags.Add($Tag)) { throw "Duplicate capture name $Tag" }
    "$proof\$Tag"
}

function Show-InkStep([string]$Tag, [string]$Events = '[]',
    [ValidatePattern('^\d+x\d+$')][string]$Size = '1280x820', [switch]$Board,
    [ValidatePattern('^\d+(\.\d+)?$')][string]$At = '1.5', [switch]$Realtime) {
    $out = New-InkArtifact $Tag
    Set-Content -LiteralPath "$out.events.json" -Value $Events -Encoding utf8NoBOM
    $capture = @('--size',$Size,'--scale','1','--settle','--at',$At,
        '--script',"$out.events.json",'--snap',"$out.png",'--tree',"$out.tree.json")
    if ($Realtime) { $capture += '--realtime' }
    $source = if ($Board) { $doc } else { '--demo' }
    & "$work\ink.exe" $source --pipe $id -- @capture > "$out.stdout" 2> "$out.stderr"
    $code = $LASTEXITCODE
    Set-Content -LiteralPath "$out.exit" -Value $code
    if ($code) { throw "Ink exited $code. See $out.stderr" }
    $ui = Get-Content -Raw -LiteralPath "$out.tree.json" | ConvertFrom-Json -AsHashtable
    if (!$ui.settle.ready -or $ui.settle.timedOut -or !(Get-Item -LiteralPath "$out.png").Length) {
        throw "Ink did not finish rendering. See $out.tree.json"
    }
    if ($ui.warnings) { Write-Warning "$Tag — $($ui.warnings -join ', ')" }
    if ($Tag -eq 'ready') {
        $labels = $ui.elements.text
        if ($ui.title -ne 'Ink' -or 'Player' -notin $labels -or 'Agents' -notin $labels -or
            'agents-empty' -notin $ui.elements.key -or 'chat-button' -notin $ui.elements.key) {
            throw "Unexpected demo or agent state. See $out.tree.json"
        }
    }
}

function Invoke-InkLines([string]$Tag, [string[]]$Lines) {
    $out = New-InkArtifact $Tag
    $argv = @($doc)
    foreach ($line in $Lines) { $argv += '-c', $line }
    ConvertTo-Json -InputObject $argv | Set-Content -LiteralPath "$out.args.json"
    & "$work\ink-cli.exe" @argv > "$out.stdout" 2> "$out.stderr"
    $code = $LASTEXITCODE
    Set-Content -LiteralPath "$out.exit" -Value $code
    Get-Content -LiteralPath "$out.stdout","$out.stderr"
    if ($code) { throw "ink-cli exited $code. See $out.stderr" }
}

$before = $env:INK_DATA_DIR, $env:RUNE_DIRS_ROOT, $env:INK_SPEECH_MODELS
try {
    [void][IO.Directory]::CreateDirectory($work)
    $env:INK_DATA_DIR = "$work\library"
    $env:RUNE_DIRS_ROOT = "$work\rune"
    $env:INK_SPEECH_MODELS = "$work\speech"
    $bins = 'ink.exe','ink-cli.exe','ink-script-worker.exe','ink-mcp.exe'
    if ($Scope -eq 'Full') { $bins += 'ink-voice-worker.exe' }
    Copy-Item -LiteralPath "$build\build.json" -Destination $proof
    $hashes = foreach ($bin in $bins) {
        [IO.File]::Copy("$build\$bin", "$work\$bin")
        $copy = Get-FileHash -LiteralPath "$work\$bin"
        if ($copy.Hash -ne (Get-FileHash -LiteralPath "$build\$bin").Hash) {
            throw "Build changed while copying $bin"
        }
        $copy
    }
    $hashes | Export-Csv -LiteralPath "$proof\build.csv"
    Show-InkStep ready
    if ($Steps) { & $Steps }
} catch {
    Write-Host "Proof in $proof"
    throw
} finally {
    $env:INK_DATA_DIR, $env:RUNE_DIRS_ROOT, $env:INK_SPEECH_MODELS = $before
    $scratch = Get-Item -LiteralPath $work -ErrorAction SilentlyContinue
    if ($scratch) {
        if ($id -notmatch '^[a-f0-9]{32}$' -or $scratch.LinkType -or
            $scratch.FullName -ne "$root\.ink-local\verify-ink\$id\scratch") {
            throw 'Unexpected scratch path'
        }
        Remove-Item -LiteralPath $scratch.FullName -Recurse -Force
    }
}
$proof
