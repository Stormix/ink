function Get-InkHash([string]$Value) {
    $data = [Text.Encoding]::UTF8.GetBytes($Value)
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($data)).ToLowerInvariant()
}

function Enter-InkLock($Path, [switch]$Try) {
    while ($true) {
        try {
            return [IO.File]::Open($Path, 'OpenOrCreate', 'ReadWrite', 'None')
        } catch [IO.IOException] {
            if (($_.Exception.HResult -band 0xffff) -ne 32) { throw }
            if ($Try) { return }
            Start-Sleep -Milliseconds 150
        }
    }
}

function Read-InkRecord($Path) {
    if ([IO.File]::Exists($Path)) {
        try {
            # A concurrent publisher must be able to replace the file on Windows.
            $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read, Delete')
            try {
                $reader = [IO.StreamReader]::new($stream)
                try { $reader.ReadToEnd() | ConvertFrom-Json -AsHashtable }
                finally { $reader.Dispose() }
            } finally { $stream.Dispose() }
        } catch [IO.FileNotFoundException] {
            # The owner retired the session during a listing.
        }
    }
}

function Write-InkRecord($Path, $Record) {
    $temp = "$Path.$PID.tmp"
    [IO.File]::WriteAllText($temp, ($Record | ConvertTo-Json -Compress))
    [IO.File]::Move($temp, $Path, $true)
}

function Get-InkProcess($Record) {
    if (!$Record) { return }
    $app = Get-Process -Id $Record.Pid -ErrorAction SilentlyContinue
    $expected = "$($Record.Checkout)\.ink-local\dev\builds\$($Record.Build)\ink.exe"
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
        $dev = "$($record.Checkout)\.ink-local\dev"
        $attempt = Read-InkRecord "$dev\attempt.json"
        $current = Read-InkRecord "$dev\current.json"
        $record.BuildLog = $attempt.Log
        $record.Latest = $current.Build
        if ($record.Status -eq 'Ready') {
            if ($attempt.Status -eq 'Failed') { $record.Status = 'Build failed' }
            elseif ($attempt.Status -eq 'Building') { $record.Status = 'Building' }
            elseif ($record.Build -ne $current.Build) { $record.Status = 'Update available' }
        }
        [pscustomobject]$record
    }
    if ($Json) {
        ConvertTo-Json -InputObject @($rows)
    } elseif (!$rows) {
        'No running Ink dev sessions.'
    } else {
        $rows | Sort-Object Checkout,Name | Format-Table @{n='Session';e={$_.Id.Substring(0,8)}},
            Name,@{n='Checkout';e={Split-Path $_.Checkout -Leaf}},Branch,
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
    $bin = "$run\builds\$($Version.Build)"
    $title = "$($Record.Name) (Ink Dev $($id.Substring(0,8)))"
    $environment = @{
        INK_DATA_DIR = "$folder\data"
        RUNE_DIRS_ROOT = "$folder\rune"
        INK_SPEECH_MODELS = "$env:LOCALAPPDATA\InkDev\speech"
        INK_DEV_TITLE = $title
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

function Update-InkFollowers($Version) {
    foreach ($entry in Get-InkSessions -Local) {
        if ($entry.Mode -ne 'Follow' -or $entry.Build -ge $Version.Build -or $entry.Status -ne 'Ready') { continue }
        $lock = Enter-InkLock "$registry\$($entry.Id).lock" -Try
        if (!$lock) { continue }
        try {
            $record = Read-InkRecord "$registry\$($entry.Id).json"
            if ($record.Mode -ne 'Follow' -or $record.Pid -ne $entry.Pid -or !(Get-InkProcess $record)) { continue }
            Close-InkWindow $record
            Start-InkWindow $record $Version
        } catch {
            Write-Warning $_
        } finally { $lock.Dispose() }
    }
}
