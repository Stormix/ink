#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position=0)]
    [ValidateSet('check','sync','edit','link','prepare','compare','catalog')][string]$Action,
    [Parameter(Position=1)][string]$Target,
    [ValidateSet('UI','Full')][string]$Scope = 'UI',
    [ValidatePattern('^[a-zA-Z0-9_-]+$')][string]$Session
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$design = Join-Path $PSScriptRoot design
$tool = Join-Path $PSScriptRoot tools/design/proof.py

if ($Action -in 'prepare','compare') {
    if ($Target -notmatch '^[a-zA-Z0-9_-]+$') { throw 'Specify a design target, for example layers.' }
    $manifest = "$design/targets/$Target.json"
    $spec = Get-Content -Raw -LiteralPath $manifest | ConvertFrom-Json -AsHashtable
    $identity = if ($Session) { $Session } else { $env:T3CODE_THREAD_ID ?? $env:CODEX_THREAD_ID ?? 'personal' }
    $key = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($identity)))
    $reference = "$PSScriptRoot/.ink-local/design/$($key.Substring(0,16))/$Target"
} elseif ($Action -eq 'link') {
    if ([IO.Path]::GetExtension($Target) -ine '.ink') { throw 'Choose a feature .ink path.' }
    $file = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Target)
} elseif ($Target) {
    throw "Unexpected target for $Action."
}

if ($Action -eq 'catalog') {
    $catalog = Join-Path $PSScriptRoot tools/design
    & "$PSScriptRoot/tools/dev/verify.ps1" -Scope $Scope -Steps {
        & "$work/ink.exe" --design-sync check $design
        if ($LASTEXITCODE) { throw 'Resolve design token drift first.' }
        . "$catalog/catalog-steps.ps1"
        uv run --with pillow --with numpy python -B "$catalog/catalog.py" $proof "$work/ink-cli.exe" --library "$design/Ink UI.ink"
        if ($LASTEXITCODE) { throw "Inspect $proof/catalog/coverage.json for changed or missing states." }
    }
    return
}
if ($Action -eq 'compare') {
    if (!(Test-Path -LiteralPath "$reference/reference.json")) { throw "Run .\design.ps1 prepare $Target and inspect both renders first." }
    & "$PSScriptRoot/tools/dev/verify.ps1" -Scope $Scope -Steps {
        & "$work/ink.exe" --design-sync check $design
        if ($LASTEXITCODE) { throw 'Resolve design token drift first.' }
        foreach ($mode in 'dark','light') {
            $events = ConvertTo-Json -InputObject $spec.modes[$mode].events -Depth 20 -Compress
            Show-InkStep $mode $events ($spec.viewport -join 'x')
        }
        uv run --with pillow --with numpy python -B $tool compare $manifest $build $reference $proof
        if ($LASTEXITCODE) { throw "Design comparison failed. See $proof" }
    }
    return
}

$build = & "$PSScriptRoot/dev.ps1" -Build -Scope $Scope
$ink = Join-Path $build ink.exe
switch ($Action) {
    check {
        & $ink --design-sync check $design
        node "$PSScriptRoot/tools/design/library/check.mjs"
    }
    sync { & $ink --design-sync sync $design }
    link {
        & $ink --design-sync check $design
        & $ink --design-sync link $design $file
    }
    prepare {
        & $ink --design-sync check $design
        uv run --with pillow --with numpy python -B $tool prepare $manifest $build $reference
    }
    edit {
        $pipe = 'ink-design-' + [guid]::NewGuid().ToString('N').Substring(0,20)
        $data = "$PSScriptRoot/.ink-local/design/$pipe"
        $environment = @{
            INK_UI_SYNC_DIR = $design
            INK_DATA_DIR = "$data/library"
            RUNE_DIRS_ROOT = "$data/rune"
            INK_SPEECH_MODELS = "$data/speech"
        }
        Start-Process -FilePath $ink -ArgumentList '--pipe',$pipe,('"{0}/Ink UI.ink"' -f $design) -Environment $environment
        Write-Host "Opened Ink UI with token sync on Save. Private pipe $pipe"
    }
}
