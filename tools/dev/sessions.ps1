function Get-InkDevPath($Checkout, $Scope) {
    if ($Scope -eq 'UI') { return "$Checkout\.ink-local\dev\ui" }
    if ($Scope -eq 'Hot') { return "$Checkout\.ink-local\dev\hot" }
    "$Checkout\.ink-local\dev"
}

function Get-InkProcess($Record) {
    if (!$Record) { return }
    $app = Get-Process -Id $Record.Pid -ErrorAction SilentlyContinue
    $dev = Get-InkDevPath $Record.Checkout $Record.Scope
    $expected = "$dev\builds\$($Record.Build)\ink.exe"
    if ($app -and $app.Path -eq $expected -and $app.StartTime.ToUniversalTime().Ticks -eq $Record.Started) {
        return $app
    }
}

function Get-InkSessions([switch]$Local) {
    foreach ($file in [IO.Directory]::EnumerateFiles($registry, '*.json')) {
        $record = Read-InkRecord $file
        if (!$record -or ($Local -and $record.Checkout -ne $root)) { continue }
        if ($record.Id -notmatch '^[a-f0-9]{24}$' -or $file -ne "$registry\$($record.Id).json") { continue }
        $app = Get-InkProcess $record
        if (!$app) {
            $lock = Enter-InkLock "$registry\$($record.Id).lock" -Try
            if ($lock) {
                try {
                    if (!(Get-InkProcess (Read-InkRecord $file))) { [IO.File]::Delete($file) }
                } finally { $lock.Dispose() }
            }
            continue
        }
        $record.MemoryMiB = [math]::Round($app.WorkingSet64 / 1MB)
        $record
    }
}

function Show-InkSessions($Records) {
    $rows = foreach ($record in $Records) {
        $record.Scope ??= 'Full'
        $dev = Get-InkDevPath $record.Checkout $record.Scope
        $attempt = Read-InkRecord "$dev\attempt.json"
        $current = Read-InkRecord "$dev\current.json"
        $record.BuildLog = $attempt.Log
        $record.Latest = $current.Build
        if ($record.Status -eq 'Ready') {
            if ($record.Scope -eq 'Hot') { Set-InkHotStatus $record $current $attempt }
            elseif ($record.Build -ne $current.Build) { $record.Status = 'Update available' }
            if ($attempt.Status -eq 'Failed') { $record.Status = 'Build failed' }
            elseif ($attempt.Status -eq 'Building') { $record.Status = 'Building' }
        }
        [pscustomobject]$record
    }
    if ($Json) {
        ConvertTo-Json -InputObject @($rows)
    } elseif (!$rows) {
        'No running Ink dev sessions.'
    } else {
        $rows | Sort-Object Checkout,Name | Format-Table @{n='Session';e={$_.Id.Substring(0,8)}},
            Name,Scope,@{n='Checkout';e={Split-Path $_.Checkout -Leaf}},Branch,
            @{n='Build (UTC)';e={$_.Built.Substring(11,8)}},Mode,Status,Pid,MemoryMiB -AutoSize
    }
}

function Close-InkWindow($Record) {
    $app = Get-InkProcess $Record
    if (!$app) { return }
    if (!$app.CloseMainWindow() -or !$app.WaitForExit(5000)) {
        $Record.Status = 'Close blocked'
        Write-InkRecord "$registry\$($Record.Id).json" $Record
        throw "Finish saving or close $($Record.Name) in Ink, then retry."
    }
    [IO.File]::Delete("$registry\$($Record.Id).json")
}

function Start-InkWindow($Record, $Version) {
    $id = $Record.Id
    $folder = "$run\sessions\$id"
    $dev = Get-InkDevPath $root $Record.Scope
    $bin = "$dev\builds\$($Version.Build)"
    $title = "$($Record.Name) (Ink Dev $($id.Substring(0,8)))"
    $environment = @{
        INK_DATA_DIR = "$folder\data"
        RUNE_DIRS_ROOT = "$folder\rune"
        INK_SPEECH_MODELS = "$env:LOCALAPPDATA\InkDev\speech"
        INK_DEV_TITLE = $title
    }
    if ($Record.Scope -eq 'UI') {
        $environment.INK_SPEECH_MODELS = "$folder\no-speech"
    }
    if ($Record.Scope -in 'UI','Hot') {
        $environment.INK_DEV_TITLE = "$title [$($Record.Scope) preview]"
    }
    [void][IO.Directory]::CreateDirectory("$folder\captures")
    $log = "$folder\$($Version.Build).log"
    $start = @{
        FilePath = "$bin\ink.exe"
        ArgumentList = '--dev-session','--pipe',$Record.Pipe
        Environment = $environment
        WindowStyle = 'Hidden'
        RedirectStandardError = $log
    }
    if ($Record.Scope -eq 'Hot') {
        $Record.View = $Version.View
        $environment.INK_HOT_SESSION = $folder
        [IO.File]::Delete("$folder\applied.json")
        Write-InkRecord "$folder\view.json" $Version.View
    }
    $app = Start-Process @start -PassThru
    $Record.Pid = $app.Id
    $Record.Started = $app.StartTime.ToUniversalTime().Ticks
    $Record.Build = $Version.Build
    $Record.Built = $Version.Built
    $Record.Branch = $Version.Branch
    $Record.Log = $log
    $Record.Status = 'Ready'
    $Record.Mcp = "& '$($bin.Replace("'","''"))\ink-mcp.exe' --pipe $($Record.Pipe)"
    Write-InkRecord "$registry\$id.json" $Record
    if ($app.WaitForExit(750)) {
        [IO.File]::Delete("$registry\$id.json")
        throw "Ink exited during startup. See $log. Try -Previous to use the previous build."
    }
}

function Test-InkUpdate($Record, $Version) {
    if (!$Version.Build -or ($Record.Scope ?? 'Full') -ne ($Version.Scope ?? 'Full')) { return $false }
    if ($Record.Scope -eq 'Hot') {
        return $Record.Build -eq $Version.Build -and $Record.View -lt $Version.View
    }
    $Record.Build -lt $Version.Build
}

function Update-InkFollowers($Version) {
    foreach ($entry in Get-InkSessions -Local) {
        if ($entry.Mode -ne 'Follow' -or $entry.Status -ne 'Ready' -or !(Test-InkUpdate $entry $Version)) { continue }
        $lock = Enter-InkLock "$registry\$($entry.Id).lock" -Try
        if (!$lock) { continue }
        try {
            $record = Read-InkRecord "$registry\$($entry.Id).json"
            if (!(Test-InkUpdate $record $Version)) { continue }
            if ($record.Mode -ne 'Follow' -or $record.Pid -ne $entry.Pid -or !(Get-InkProcess $record)) { continue }
            if ($record.Scope -eq 'Hot') {
                Send-InkView $record $Version
                continue
            }
            Close-InkWindow $record
            Start-InkWindow $record $Version
        } catch {
            Write-Warning $_
        } finally { $lock.Dispose() }
    }
}
