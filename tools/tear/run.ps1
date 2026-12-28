# Behavior checks. The runner is tools/inkdev/tear.blood. Each file in tests/ is a suite.
& "$PSScriptRoot/../inkdev/run.ps1" tear @args
exit $LASTEXITCODE
