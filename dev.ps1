# Run from PowerShell 7 on Windows. The editor runs from a copy so it never locks Cargo's output.
param([switch]$Reload)

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$run = Join-Path $PSScriptRoot '.ink-local/dev'
$editor = Join-Path $run 'ink.exe'

if (!$Reload) {
    New-Item -ItemType Directory -Force -Path $run | Out-Null
    $lock = [IO.File]::Open((Join-Path $run 'watch.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
    try {
        cargo watch --no-restart --delay 0.8 -w crates -w Cargo.toml -w Cargo.lock -- pwsh -NoProfile -File dev.ps1 -Reload
    } finally {
        $lock.Dispose()
    }
    exit $LASTEXITCODE
}

cargo build --workspace --locked -j 4
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$current = Get-Process -Name ink -ErrorAction SilentlyContinue | Where-Object Path -EQ $editor
foreach ($window in $current) {
    if (!$window.CloseMainWindow()) { throw 'Close the Ink dev window to finish reloading.' }
    # Wait for the session to be written and its document locks to be released.
    $window.WaitForExit()
}

foreach ($name in 'ink.exe', 'ink-script-worker.exe', 'ink-mcp.exe') {
    $source = Join-Path $PSScriptRoot "target/debug/$name"
    $dest = Join-Path $run $name
    if (!(Test-Path -LiteralPath $dest) -or (Get-Item $dest).LastWriteTimeUtc -ne (Get-Item $source).LastWriteTimeUtc) {
        Copy-Item -LiteralPath $source -Destination $dest -Force
    }
}
$env:INK_DATA_DIR = Join-Path $run 'data'
$app = Start-Process -FilePath $editor -ArgumentList '--dev-session' -NoNewWindow -PassThru
Write-Output "Ink dev started at $(Get-Date -Format 'HH:mm:ss') with PID $($app.Id)"
