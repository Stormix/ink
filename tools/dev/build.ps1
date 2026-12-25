# The launcher and the watcher use the same lock. A waiting caller rechecks
# the published build after acquiring it, so a burst of requests runs Cargo once.
function Get-InkSourceStamp {
    $files = @([IO.DirectoryInfo]::new("$root\crates").EnumerateFiles('*', 'AllDirectories'))
    $files += Get-Item -LiteralPath "$root\Cargo.toml", "$root\Cargo.lock", "$root\.cargo\config.toml"
    $entries = foreach ($file in $files) {
        "$($file.FullName) $($file.Length) $($file.LastWriteTimeUtc.Ticks)"
    }
    Get-InkHash ($entries -join "|")
}

function Get-InkBuild([switch]$Automatic) {
    $lock = Enter-InkLock "$run\build.lock"
    try {
        $stamp = Get-InkSourceStamp
        $current = Read-InkRecord "$run\current.json"
        if ($current.Source -eq $stamp) {
            $missing = $binaries.Where({ ![IO.File]::Exists("$run\builds\$($current.Build)\$_") })
            if (!$missing) { return $current }
        }
        $last = Read-InkRecord "$run\attempt.json"
        if ($Automatic -and $last.Source -eq $stamp -and $last.Status -eq 'Failed') { return }

        $version = [DateTime]::UtcNow.ToString('yyyyMMddHHmmssfff')
        $log = "$run\builds\$version.log"
        $attempt = @{ Source = $stamp; Status = 'Building'; Log = $log }
        Write-InkRecord "$run\attempt.json" $attempt
        try {
            cargo build --workspace --locked -j 4 *> $log
            if ($LASTEXITCODE) { throw "Cargo exited with $LASTEXITCODE" }
            $dir = [IO.Directory]::CreateDirectory("$run\builds\$version")
            foreach ($exe in $binaries) {
                [IO.File]::Copy("$root\target\debug\$exe", "$dir\$exe")
            }
            $branch = git branch --show-current
            if (!$branch) { $branch = git rev-parse --short HEAD }
            $result = @{
                Build = $version
                Built = [DateTime]::UtcNow.ToString('u')
                Source = $stamp
                Branch = $branch
                Previous = $current.Build
                Log = $log
            }
            Write-InkRecord "$dir\build.json" $result
            Write-InkRecord "$run\current.json" $result
            $attempt.Status = 'Ready'
            return $result
        } catch {
            $attempt.Status = 'Failed'
            throw "$_ — see $log"
        } finally {
            Write-InkRecord "$run\attempt.json" $attempt
        }
    } finally {
        $lock.Dispose()
    }
}

function Remove-OldInkBuilds {
    $lock = Enter-InkLock "$run\build.lock" -Try
    if (!$lock) { return }
    try {
        $current = Read-InkRecord "$run\current.json"
        $keep = @($current.Build, $current.Previous)
        $keep += Get-Process -Name ink,ink-cli,ink-mcp,ink-script-worker -ErrorAction SilentlyContinue |
            Where-Object Path | ForEach-Object { Split-Path (Split-Path $_.Path) -Leaf }
        foreach ($dir in Get-ChildItem -LiteralPath "$run\builds" -Directory) {
            if ($dir.Name -notmatch '^\d{17}$' -or $dir.LinkType -or $dir.Name -in $keep) { continue }
            if ((Read-InkRecord "$dir\build.json").Build -ne $dir.Name) { continue }
            # Give a build-only caller time to copy its binaries.
            if ($dir.CreationTimeUtc -gt [DateTime]::UtcNow.AddMinutes(-10)) { continue }
            try {
                foreach ($exe in $binaries) { [IO.File]::Delete("$dir\$exe") }
                [IO.File]::Delete("$dir\build.json")
                [IO.Directory]::Delete($dir.FullName)
            } catch [IO.IOException] {
                # An adapter may still be using this build.
            }
        }
    } finally {
        $lock.Dispose()
    }
}
