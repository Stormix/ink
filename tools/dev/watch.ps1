function Watch-InkCheckout {
    $lease = Enter-InkLock "$run\coordinator.lock" -Try
    if (!$lease) { return }
    $sources = @()
    try {
        $poll = $false
        try {
            foreach ($folder in 'crates','skills') {
                $source = [IO.FileSystemWatcher]::new("$root\$folder")
                $source.IncludeSubdirectories = $true
                $sources += $source
            }
            $source = [IO.FileSystemWatcher]::new($root)
            foreach ($name in 'Cargo.toml','Cargo.lock','THIRD-PARTY-NOTICES.md','LICENSE') {
                $source.Filters.Add($name)
            }
            $sources += $source
            $sources += [IO.FileSystemWatcher]::new("$root\.cargo", 'config.toml')
            $sources += [IO.FileSystemWatcher]::new("$root\design", 'ink-ui.tokens.json')
            foreach ($source in $sources) {
                foreach ($eventName in 'Changed','Created','Deleted','Renamed','Error') {
                    $null = Register-ObjectEvent -InputObject $source -EventName $eventName
                }
                $source.EnableRaisingEvents = $true
            }
        } catch {
            Write-Warning "Using periodic source checks: $_"
            $poll = $true
        }

        $checked = @{}
        $changed = $true
        $hadHot = $false
        while ($true) {
            $gate = Enter-InkLock "$run\startup.lock"
            try {
                $sessions = @(Get-InkSessions -Local)
                $hasHot = 'Hot' -in $sessions.Scope
                if ($hadHot -and !$hasHot) { Remove-OldInkBuilds 'Hot' }
                $hadHot = $hasHot
                if (!$sessions) {
                    $lease.Dispose()
                    return
                }
            } finally { $gate.Dispose() }
            foreach ($kind in 'Hot','UI','Full') {
                $followers = $sessions.Where({ $_.Mode -eq 'Follow' -and ($_.Scope ?? 'Full') -eq $kind })
                if (!$followers) {
                    $checked.Remove($kind)
                    continue
                }
                try {
                    $dev = Get-InkDevPath $root $kind
                    if ($changed -or $poll -or !$checked[$kind]) {
                        $checked[$kind] = $false
                        $result = Get-InkBuild $kind -Automatic
                        if ($result.Busy) { continue }
                        $checked[$kind] = $true
                    }
                    $version = Read-InkRecord "$dev\current.json"
                    if ($version -and $followers.Where({ Test-InkUpdate $_ $version })) {
                        Update-InkFollowers $version
                        if ($kind -ne 'Hot') { Remove-OldInkBuilds $kind }
                    }
                } catch {
                    Write-Warning $_
                    $checked[$kind] = $false
                }
            }
            $changed = $null -ne (Wait-Event -Timeout 1)
            if ($changed) {
                Start-Sleep -Milliseconds 100
                foreach ($change in Get-Event) {
                    if ($change.SourceEventArgs -is [IO.ErrorEventArgs]) { $poll = $true }
                    Remove-Event -EventIdentifier $change.EventIdentifier
                }
            }
        }
    } finally {
        foreach ($source in $sources) { $source.Dispose() }
        $lease.Dispose()
    }
}

function Start-InkWatcher {
    $gate = Enter-InkLock "$run\startup.lock"
    try {
        $lease = Enter-InkLock "$run\coordinator.lock" -Try
        if (!$lease) { return }
        $lease.Dispose()
        $start = @{
            FilePath = "$PSHOME\pwsh.exe"
            ArgumentList = '-NoProfile','-File',('"' + $root + '\dev.ps1"'),'-Watch'
            WindowStyle = 'Hidden'
            RedirectStandardOutput = "$run\coordinator.log"
            RedirectStandardError = "$run\coordinator.err"
        }
        $watcher = Start-Process @start -PassThru
        for ($i = 0; $i -lt 100; $i++) {
            if ($watcher.WaitForExit(100)) { break }
            $lease = Enter-InkLock "$run\coordinator.lock" -Try
            if (!$lease) { return }
            $lease.Dispose()
        }
        throw "The watcher did not start. See $run\coordinator.err"
    } finally { $gate.Dispose() }
}
