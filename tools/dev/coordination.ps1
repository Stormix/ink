function Get-InkHash([string]$Value) {
    $data = [Text.Encoding]::UTF8.GetBytes($Value)
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($data)).ToLowerInvariant()
}

function Enter-InkLock($Path, [switch]$Try) {
    $deadline = [datetime]::UtcNow.AddHours(1)
    while ($true) {
        try {
            return [IO.File]::Open($Path, 'OpenOrCreate', 'ReadWrite', 'None')
        } catch [IO.IOException] {
            if (($_.Exception.HResult -band 0xffff) -ne 32) { throw }
            if ($Try) { return }
            if ([datetime]::UtcNow -ge $deadline) { throw "Timed out waiting for $Path. Check dev.ps1 -Status." }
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

$inkWorkDir = "$env:LOCALAPPDATA\InkDev\work"

function Get-InkWork {
    if (![IO.Directory]::Exists($inkWorkDir)) { return }
    foreach ($file in [IO.Directory]::EnumerateFiles($inkWorkDir, '*.json')) {
        $job = Read-InkRecord $file
        if (!$job) { continue }
        $owner = Get-Process -Id $job.Pid -ErrorAction SilentlyContinue
        if ($owner -and $owner.StartTime.ToUniversalTime().Ticks -eq $job.Started) {
            [pscustomobject]$job
        }
    }
}

function New-InkWork($Checkout, $Kind, $Scope, [switch]$Automatic) {
    [void][IO.Directory]::CreateDirectory($inkWorkDir)
    $job = @{
        Pid = $PID
        Started = (Get-Process -Id $PID).StartTime.ToUniversalTime().Ticks
        Since = [datetime]::UtcNow.ToString('u')
        Checkout = $Checkout
        Kind = $Kind
        Scope = $Scope
        Automatic = $Automatic.IsPresent
        Status = 'Queued'
        Log = $null
    }
    Write-InkRecord "$inkWorkDir\$PID.json" $job
    $job
}

function Enter-InkCompiler($Job) {
    $lease = Enter-InkLock "$inkWorkDir\cargo.lock" -Try:$Job.Automatic
    if (!$lease) { return }
    try {
        if ($Job.Automatic -and (Get-InkWork | Where-Object { !$_.Automatic -and $_.Status -eq 'Queued' })) {
            $lease.Dispose()
            return
        }
        $Job.Status = 'Building'
        Write-InkRecord "$inkWorkDir\$PID.json" $Job
        $lease
    } catch {
        $lease.Dispose()
        throw
    }
}

function Complete-InkWork {
    [IO.File]::Delete("$inkWorkDir\$PID.json")
}

function Show-InkWork([switch]$Json) {
    $rows = @(Get-InkWork | Sort-Object Since)
    if ($Json) {
        ConvertTo-Json -InputObject $rows
    } elseif (!$rows) {
        'No active Ink builds or Tear runs.'
    } else {
        $rows | Format-List Status,Kind,Scope,Checkout,Since,Pid,Automatic,Log
    }
}

function Get-InkFileStamp($Files) {
    [string[]]$entries = foreach ($file in $Files) {
        "$($file.FullName) $($file.Length) $($file.LastWriteTimeUtc.Ticks)"
    }
    [array]::Sort($entries, [StringComparer]::Ordinal)
    Get-InkHash ($entries -join '|')
}

function Get-InkInputs($Checkout, $Scope) {
    # Hot reuses the speech worker, which also depends on ink-voice.
    $editor = 'ink-desktop','ink-pen','ink-provider'
    if ($Scope -ne 'Hot') { $editor += 'ink-voice' }
    $common = foreach ($dir in [IO.DirectoryInfo]::new("$Checkout\crates").EnumerateDirectories()) {
        if ($Scope -ne 'Full' -and $dir.Name -eq 'ink-setup') { continue }
        if ($Scope -notin 'Full','Hot' -and $dir.Name -eq 'ink-voice-worker') { continue }
        if ($Scope -eq 'Tear') {
            if ($dir.Name -in 'ink-desktop','ink-cli') { continue }
        } elseif ($dir.Name -in $editor) { continue }
        $dir.EnumerateFiles('*', 'AllDirectories')
    }
    $common += Get-Item -LiteralPath "$Checkout\Cargo.toml","$Checkout\Cargo.lock","$Checkout\.cargo\config.toml","$Checkout\THIRD-PARTY-NOTICES.md"
    $common += [IO.DirectoryInfo]::new("$Checkout\skills").EnumerateFiles('*', 'AllDirectories')
    if ($Scope -eq 'Full') { $common += Get-Item -LiteralPath "$Checkout\LICENSE" }
    if ($Scope -eq 'Tear') {
        $tear = "$Checkout\tools\tear"
        $common += Get-Item -LiteralPath "$tear\run.ps1","$tear\Cargo.toml","$tear\Cargo.lock"
        foreach ($part in 'src','tests') {
            $common += [IO.DirectoryInfo]::new("$tear\$part").EnumerateFiles('*', 'AllDirectories')
        }
    } else {
        $common += Get-Item -LiteralPath "$Checkout\tools\dev\build.ps1"
        if ($Scope -eq 'Hot') { $common += Get-Item -LiteralPath "$Checkout\tools\dev\hot.ps1" }
    }
    $script:inkRustcVersion ??= (rustc --version)
    $tools = Get-InkHash "$Scope|$script:inkRustcVersion|$env:RUSTUP_TOOLCHAIN|$env:RUSTFLAGS|$env:CARGO_ENCODED_RUSTFLAGS|$(Get-InkFileStamp $common)"
    if ($Scope -eq 'Tear') { return $tools }
    $desktop = foreach ($name in $editor) {
        [IO.DirectoryInfo]::new("$Checkout\crates\$name").EnumerateFiles('*', 'AllDirectories')
    }
    $desktop += Get-Item -LiteralPath "$Checkout\design\ink-ui.tokens.json"
    $inputs = @{ Source = Get-InkHash "$tools|$(Get-InkFileStamp $desktop)"; Tools = $tools }
    if ($Scope -eq 'Hot') {
        $fixed = $desktop.Where({ $_.FullName -notin $inkHotViews })
        $inputs.Host = Get-InkHash "$tools|$(Get-InkFileStamp $fixed)"
    }
    $inputs
}
