# Runs a command of the tools in this folder, compiling them the first time. After that the
# program notices changed sources and rebuilds itself.
$folder = "$PSScriptRoot/../../.ink-local/inkdev"
$tool = "$folder/inkdev.exe"
if (!(Test-Path -LiteralPath $tool)) {
    if (!(Get-Command blood -ErrorAction Ignore)) { throw 'Install Blood 0.0.22 first. See tools/inkdev/README.md.' }
    $null = New-Item -ItemType Directory -Force $folder
    Push-Location $PSScriptRoot
    try { blood build inkdev.main -o $tool | Out-Host } finally { Pop-Location }
    if ($LASTEXITCODE) { throw 'The tools in tools/inkdev do not compile.' }
}
& $tool @args
exit $LASTEXITCODE
