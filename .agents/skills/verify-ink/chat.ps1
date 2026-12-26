# Dot-source inside verify.ps1 -Steps, after Doctor.
if ($work -ne "$root\.ink-local\verify-ink\$id\scratch" -or $id -notmatch '^[a-f0-9]{32}$') {
    throw 'Use the disposable verification run'
}
$node = (Get-Command node.exe).Source
rustc --edition 2024 "$PSScriptRoot\chat-provider.rs" -o "$work\claude.exe"
if ($LASTEXITCODE) { throw 'Could not build the local chat provider' }
Copy-Item "$PSScriptRoot\drafts.cjs" $work
$catalog = [IO.Directory]::CreateDirectory("$work\claude\cache\model-catalog")
$model = @{
    id = 'sonnet'
    name = 'Test Sonnet'
    section = 'main'
    runtime = @{ effort_levels = 'low','medium','high'; default_effort = 'medium' }
}
@{ catalog = @{ surface = 'cc'; config = @{ models = @($model) } } } |
    ConvertTo-Json -Depth 8 | Set-Content "$catalog\test-cc.json"

$skills = "$work\home\.agents\skills"
@{
    'design-review' = 'Critique a screen for hierarchy, contrast and spacing.'
    'humanizer' = 'Rewrite interface text so it reads like the designer wrote it.'
}.GetEnumerator() | ForEach-Object {
    $folder = [IO.Directory]::CreateDirectory("$skills\$($_.Key)")
    Set-Content "$folder\SKILL.md" "---`nname: $($_.Key)`ndescription: $($_.Value)`n---`n`nCompare the heading with the caption. Read references/scale.md."
    [void][IO.Directory]::CreateDirectory("$folder\references")
    Set-Content "$folder\references\scale.md" 'Use 12, 16 and 24 px.'
}

function Show-InkChat([string]$Tag, [string]$Actions = '[]', [int]$At = 4) {
    $out = New-InkArtifact $Tag
    $open = '[{"t":0.04,"type":"key","name":"k","cmd":true},{"t":0.11,"type":"type","text":"Open chat","every":0.005},{"t":0.23,"type":"key","name":"Enter"}]'
    $events = @(ConvertFrom-Json $open) + @(ConvertFrom-Json $Actions)
    ConvertTo-Json -InputObject $events -Depth 6 | Set-Content "$out.events.json"
    $saved = $env:Path, $env:INK_VERIFY_NODE, $env:T3CODE_HOME, $env:CODEX_HOME, $env:CLAUDE_CONFIG_DIR, $env:USERPROFILE
    try {
        $env:USERPROFILE = "$work\home"
        $env:Path = "$work;$env:SystemRoot\System32"
        $env:INK_VERIFY_NODE = $node
        $env:T3CODE_HOME = "$work\t3"
        $env:CODEX_HOME = "$work\codex"
        $env:CLAUDE_CONFIG_DIR = "$work\claude"
        & "$work\ink.exe" --demo --pipe $id -- --size 1280x820 --scale 1 --settle --at $At --script "$out.events.json" --snap "$out.png" --tree "$out.tree.json" > "$out.stdout" 2> "$out.stderr"
        $code = $LASTEXITCODE
        Set-Content "$out.exit" $code
        if ($code) { throw "Editor exited $code. See $out.stderr" }
    } finally {
        $env:Path, $env:INK_VERIFY_NODE, $env:T3CODE_HOME, $env:CODEX_HOME, $env:CLAUDE_CONFIG_DIR, $env:USERPROFILE = $saved
    }
    $ui = Get-Content -Raw "$out.tree.json" | ConvertFrom-Json -AsHashtable
    if (!$ui.settle.ready -or $ui.settle.timedOut -or !(Get-Item "$out.png").Length) {
        throw "Unsettled capture. See $out.tree.json"
    }
    if ($ui.warnings) { Write-Warning "$Tag — $($ui.warnings -join ', ')" }
}
