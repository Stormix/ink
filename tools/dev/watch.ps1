function Watch-InkCheckout {
    $lease = Enter-InkLock "$run\coordinator.lock" -Try
    if (!$lease) { return }
    try {
        $lastStamp = $null
        while ($true) {
            $gate = Enter-InkLock "$run\startup.lock"
            try {
                if (!(Get-InkSessions -Local)) {
                    $lease.Dispose()
                    return
                }
            } finally { $gate.Dispose() }
            try {
                $stamp = Get-InkSourceStamp
                if ($lastStamp -ne $stamp) {
                    $lastStamp = $stamp
                    Start-Sleep -Milliseconds 800
                    $version = Get-InkBuild -Automatic
                    if ($version) { Remove-OldInkBuilds }
                }
                $version = Read-InkRecord "$run\current.json"
                if ($version) { Update-InkFollowers $version }
            } catch {
                Write-Warning $_
            }
            Start-Sleep -Milliseconds 1000
        }
    } finally { $lease.Dispose() }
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
