#Requires -Version 7.4
[CmdletBinding(DefaultParameterSetName='Start')]
param(
    [Parameter(ParameterSetName='Start')][ValidateLength(1,48)][ValidatePattern('\S')][string]$Name,
    [Parameter(ParameterSetName='Start')][switch]$Previous,
    [Parameter(ParameterSetName='Build', Mandatory)][switch]$Build,
    [Parameter(ParameterSetName='List', Mandatory)][switch]$List,
    [Parameter(ParameterSetName='Reload', Mandatory)][switch]$Reload,
    [Parameter(ParameterSetName='Pin', Mandatory)][switch]$Pin,
    [Parameter(ParameterSetName='Follow', Mandatory)][switch]$Follow,
    [Parameter(ParameterSetName='Stop', Mandatory)][switch]$Stop,
    [Parameter(ParameterSetName='Watch', Mandatory)][switch]$Watch,
    [Parameter(ParameterSetName='Connect')][ValidatePattern('^[0-9a-f]{8,24}$')][string]$Join,
    [Parameter(ParameterSetName='Connect')][switch]$Mcp,
    [Parameter(ParameterSetName='Connect')][ValidateNotNullOrEmpty()][string[]]$Cli,
    [ValidatePattern('\S')][string]$Session,
    [switch]$Json
)

$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'The Ink dev launcher requires Windows.' }
$root = (Get-Item -LiteralPath $PSScriptRoot).FullName
$run = "$root\.ink-local\dev"
$registry = "$env:LOCALAPPDATA\InkDev\sessions"
$binaries = 'ink.exe','ink-script-worker.exe','ink-voice-worker.exe','ink-mcp.exe','ink-cli.exe'
. "$root\tools\dev\sessions.ps1"
. "$root\tools\dev\build.ps1"
. "$root\tools\dev\watch.ps1"

function Invoke-InkDev {
    $version = $null
    if ($Reload) {
        # A cargo-watch started before this upgrade still calls dev.ps1 -Reload.
        $parent = (Get-Process -Id $PID).Parent
        if ($parent.Name -eq 'cmd') { $parent = $parent.Parent }
        if ($parent.Name -eq 'cargo-watch') {
            Write-Warning 'Stop the old cargo-watch process and run dev.ps1 once to start the new watcher.'
            return
        }
    }
    [void][IO.Directory]::CreateDirectory("$run\builds")
    if ($Build) {
        $version = Get-InkBuild
        Remove-OldInkBuilds
        return "$run\builds\$($version.Build)"
    }
    [void][IO.Directory]::CreateDirectory($registry)
    if ($List) { Show-InkSessions (Get-InkSessions); return }
    if ($Watch) { Watch-InkCheckout; return }

    $owner = if ($Session) { "session:$Session" }
        elseif ($env:T3CODE_THREAD_ID) { "t3:$env:T3CODE_THREAD_ID" }
        elseif ($env:CODEX_THREAD_ID) { "codex:$env:CODEX_THREAD_ID" }
        else { 'personal' }
    $id = (Get-InkHash "$($root.ToLowerInvariant())|$owner").Substring(0,24)
    if ($Join -or $Cli -or $Mcp) {
        if ($Cli -and $Mcp) { throw 'Choose -Cli or -Mcp.' }
        if ($Join -and $Session) { throw 'Choose -Join or -Session.' }
        if ($Join) {
            $matchesFound = @(Get-InkSessions | Where-Object Id -Like "$Join*")
            if ($matchesFound.Count -ne 1) { throw 'Use -List to find a unique live session ID.' }
            $id = $matchesFound[0].Id
        } elseif ($owner -eq 'personal') {
            throw 'No thread identity. Specify -Session or use -Join with the ID from -List.'
        }
        $record = Read-InkRecord "$registry\$id.json"
        if (!(Get-InkProcess $record)) { throw 'Start the private window first with dev.ps1.' }
        $bin = "$($record.Checkout)\.ink-local\dev\builds\$($record.Build)"
        if ($Mcp) {
            & "$bin\ink-mcp.exe" --pipe $record.Pipe
        } elseif ($Cli) {
            $lines = foreach ($line in $Cli) { '-c'; $line }
            & "$bin\ink-cli.exe" --pipe $record.Pipe @lines
        } else {
            return $record.Mcp
        }
        if ($LASTEXITCODE) { throw "Ink client exited with $LASTEXITCODE." }
        return
    }

    $path = "$registry\$id.json"
    $lock = Enter-InkLock "$registry\$id.lock"
    try {
        $record = Read-InkRecord $path
        if (!(Get-InkProcess $record)) {
            [IO.File]::Delete($path)
            if ($Stop) { return }
            if ($Pin -or $Follow -or $Reload) { throw 'Start this session with dev.ps1 first.' }
            $label = if ($Name) { $Name }
                elseif ($Session) { $Session }
                elseif ($owner -eq 'personal') { 'Personal' }
                else { $owner.Split(':')[0].ToUpperInvariant() + ' thread' }
            $record = @{
                Id = $id
                Name = ($label -replace '\p{C}', ' ').Trim()
                Checkout = $root
                Owner = $owner
                Pipe = "dev-$id"
                Mode = 'Follow'
            }
        } elseif ($Stop) {
            Close-InkWindow $record
            return
        } elseif ($Name -and $Name -ne $record.Name) {
            throw "Already running as $($record.Name). Stop it before changing the name."
        }

        if ($Pin) { $record.Mode = 'Pinned' }
        if ($Previous) {
            $current = Read-InkRecord "$run\current.json"
            $version = Read-InkRecord "$run\builds\$($current.Previous)\build.json"
            if (!$version) { throw 'No previous build is available.' }
            $record.Mode = 'Pinned'
        } elseif ($Follow) {
            $record.Mode = 'Follow'
            $version = Read-InkRecord "$run\current.json"
        } elseif (!$record.Pid -or $Reload) {
            $version = Get-InkBuild
        }
        if ($record.Pid -and ($Pin -or $Follow -or $Previous)) {
            Write-InkRecord $path $record
        }
        if ($version -and ($Reload -or $record.Build -ne $version.Build)) {
            if ($record.Pid) { Close-InkWindow $record }
            Start-InkWindow $record $version
        }
        Start-InkWatcher
        Show-InkSessions (Get-InkSessions -Local | Where-Object Id -EQ $id)
        if (!$Json) { $record.Mcp }
    } finally { $lock.Dispose() }
}

Push-Location -LiteralPath $root
try { Invoke-InkDev } finally { Pop-Location }
