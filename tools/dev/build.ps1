# Keep the linker override on the preview targets. A target-wide change invalidates every dependency.
$inkPreviewCargo = @(
    '--locked','-p','ink-desktop'
    '--config','profile.dev.package.ink-desktop.opt-level=0'
    '--config','profile.dev.package.ink-desktop.codegen-units=64'
)
$inkPreviewLinker = '-Clinker=rust-lld','-Clink-arg=/DEBUG:NONE'

function Invoke-InkTools($Log, [switch]$Voice) {
    $targets = '-p','ink-agent','-p','ink-cli','-p','ink-script','--bin','ink-mcp','--bin','ink-cli','--bin','ink-script-worker'
    if ($Voice) { $targets += '-p','ink-voice-worker','--bin','ink-voice-worker' }
    cargo build --locked @targets *> $Log
    if ($LASTEXITCODE) { throw "Building the preview tools exited with $LASTEXITCODE" }
}

function Invoke-InkCargo($Scope, $Log, [switch]$ReuseTools) {
    if ($Scope -eq 'Full') {
        cargo build --workspace --locked -j 16 *> $Log
        if ($LASTEXITCODE) { throw "Cargo exited with $LASTEXITCODE" }
        return
    }

    if (!$ReuseTools) { Invoke-InkTools $Log }
    cargo rustc @inkPreviewCargo --bin ink '--' @inkPreviewLinker *>> $Log
    if ($LASTEXITCODE) { throw "Building the editor exited with $LASTEXITCODE" }
}

function Get-InkBuild($Scope, [switch]$Automatic, [switch]$ViewOnly, [switch]$RebuildHost) {
    $dev = Get-InkDevPath $root $Scope
    [void][IO.Directory]::CreateDirectory("$dev\builds")
    $lock = Enter-InkLock "$dev\build.lock" -Try:$Automatic
    if (!$lock) { return @{ Busy = $true } }
    try {
        $inputs = Get-InkInputs $root $Scope
        $current = Read-InkRecord "$dev\current.json"
        $previous = "$dev\builds\$($current.Build)"
        $required = if ($Scope -eq 'UI') { $uiBinaries } else { $binaries }
        $files = $required + @('build.json')
        if ($Scope -eq 'Hot' -and $current) {
            $files += $current.Libraries
            if ($current.View -ne $current.Build) { $files += "gen-$($current.View).dll" }
        }
        $complete = $current -and !$files.Where({ ![IO.File]::Exists("$previous\$_") })
        # A manual reload also refreshes hot source used from host callbacks and constants.
        if ($Scope -eq 'Hot' -and $RebuildHost -and
            ($current.View -ne $current.Build -or $current.Source -ne $inputs.Source)) {
            $complete = $false
        }
        $last = Read-InkRecord "$dev\attempt.json"
        if ($complete -and $current.Source -eq $inputs.Source) {
            if ($last.Status -ne 'Ready' -or $last.Source -ne $current.Source) {
                Write-InkRecord "$dev\attempt.json" @{ Source = $current.Source; Status = 'Ready'; Log = $current.Log }
            }
            return $current
        }
        $viewOnly = $Scope -eq 'Hot' -and ($Automatic -or $ViewOnly)
        if ($viewOnly -and (!$complete -or $current.Host -ne $inputs.Host)) {
            Write-InkRecord "$dev\attempt.json" @{ Source = $inputs.Source; Status = 'Reload required' }
            return
        }
        if ($Automatic -and $last.Source -eq $inputs.Source -and $last.Status -eq 'Failed') { return }

        # Release the compiler between attempts so a moving checkout cannot monopolize it.
        for ($i = 0; $i -lt 3; $i++) {
            $job = New-InkWork $root Build $Scope -Automatic:$Automatic
            $lease = $null
            try {
                $lease = Enter-InkCompiler $job
                if (!$lease) { return @{ Busy = $true } }
                $result = Publish-InkBuild $job $dev $current $required -Complete:$complete -ViewOnly:$viewOnly
                if ($result) { return $result }
                if ($Automatic) { return @{ Busy = $true } }
            } finally {
                if ($lease) { $lease.Dispose() }
                Complete-InkWork
            }
        }
        throw 'Sources changed during three builds. Retry after the edits settle.'
    } finally { $lock.Dispose() }
}

function Publish-InkBuild($Job, $Dev, $Current, $Required, [switch]$Complete, [switch]$ViewOnly) {
    $inputs = Get-InkInputs $root $Job.Scope
    $version = [datetime]::UtcNow.ToString('yyyyMMddHHmmssfff')
    $log = "$Dev\builds\$version.log"
    $Job.Log = $log
    Write-InkRecord "$inkWorkDir\$PID.json" $Job
    $attempt = @{ Source = $inputs.Source; Status = 'Building'; Log = $log }
    Write-InkRecord "$Dev\attempt.json" $attempt
    try {
        $previous = "$Dev\builds\$($Current.Build)"
        $hot = $Job.Scope -eq 'Hot'
        $swap = $hot -and $Complete -and $Current.Host -eq $inputs.Host
        $tools = $Required -ne 'ink.exe'
        $reuse = $Job.Scope -ne 'Full' -and $Current.Tools -eq $inputs.Tools -and
            !$tools.Where({ ![IO.File]::Exists("$previous\$_") })
        if ($swap) {
            New-InkView $Current $previous $version $log
        } elseif ($ViewOnly) {
            $attempt.Status = 'Reload required'
            return @{ Reload = $true }
        } elseif ($hot) {
            if (!$reuse) { Invoke-InkTools $log -Voice }
            $runtime = New-InkRuntime $version $log
        } else {
            Invoke-InkCargo $Job.Scope $log -ReuseTools:$reuse
        }
        if ((Get-InkInputs $root $Job.Scope).Source -ne $inputs.Source) {
            $attempt.Status = 'Superseded'
            return
        }

        if ($swap) {
            [IO.File]::Copy("$root\target\debug\examples\ink_view.dll", "$previous\gen-$version.dll")
            $Current.View = $version
            $Current.Source = $inputs.Source
            $Current.Log = $log
            Write-InkRecord "$previous\build.json" $Current
            Write-InkRecord "$Dev\current.json" $Current
            $attempt.Status = 'Ready'
            return $Current
        }

        $dir = [IO.Directory]::CreateDirectory("$Dev\builds\$version")
        if ($hot) {
            foreach ($name in $runtime.Files.Keys) {
                [IO.File]::Copy($runtime.Files[$name], "$dir\$name")
            }
            $Required = $tools
        }
        foreach ($exe in $Required) {
            $src = if ($reuse -and $exe -in $tools) { $previous } else { "$root\target\debug" }
            [IO.File]::Copy("$src\$exe", "$dir\$exe")
        }
        $branch = git branch --show-current
        if (!$branch) { $branch = git rev-parse --short HEAD }
        $result = @{
            Build = $version
            Built = [datetime]::UtcNow.ToString('u')
            Source = $inputs.Source
            Tools = $inputs.Tools
            Scope = $Job.Scope
            Branch = $branch
            Previous = $Current.Build
            Log = $log
        }
        if ($hot) {
            $result.Host = $inputs.Host
            $result.View = $version
            $result.Libraries = @($runtime.Files.Keys | Where-Object { $_ -ne 'ink.exe' })
            $result.Dirs = $runtime.Dirs
        }
        Write-InkRecord "$dir\build.json" $result
        Write-InkRecord "$Dev\current.json" $result
        $attempt.Status = 'Ready'
        return $result
    } catch {
        $attempt.Status = 'Failed'
        throw "$_ — see $log"
    } finally {
        Write-InkRecord "$Dev\attempt.json" $attempt
    }
}

function Remove-OldInkBuilds($Scope) {
    $dev = Get-InkDevPath $root $Scope
    $lock = Enter-InkLock "$dev\build.lock" -Try
    if (!$lock) { return }
    try {
        $current = Read-InkRecord "$dev\current.json"
        $live = @(Get-Process -Name ($binaries -replace '\.exe$') -ErrorAction SilentlyContinue |
            Where-Object Path | ForEach-Object { Split-Path (Split-Path $_.Path) -Leaf })
        $keep = @($current.Build, $current.Previous)
        foreach ($dir in Get-ChildItem -LiteralPath "$dev\builds" -Directory) {
            if ($dir.Name -notmatch '^\d{17}$' -or $dir.LinkType -or $dir.Name -in $live) { continue }
            $manifest = Read-InkRecord "$dir\build.json"
            if ($manifest.Build -ne $dir.Name) { continue }
            if ($dir.Name -in $keep) {
                if ($Scope -eq 'Hot') { Remove-InkViews $dir.FullName $manifest.View }
                continue
            }
            # Give a build-only caller time to copy its binaries.
            if ($dir.CreationTimeUtc -gt [DateTime]::UtcNow.AddMinutes(-10)) { continue }
            try {
                foreach ($exe in $binaries) { [IO.File]::Delete("$dir\$exe") }
                if ($Scope -eq 'Hot') {
                    Remove-InkViews $dir.FullName $null
                    foreach ($lib in $manifest.Libraries) {
                        if ($lib -match '^(ink_(runtime|backend)|std)(-[0-9a-f]+)?\.dll(\.lib)?$') {
                            [IO.File]::Delete("$dir\$lib")
                        }
                    }
                }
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
