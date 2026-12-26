# The view target in crates/ink-desktop/src/hot.rs shares state with the loaded host.
$inkHotViews = foreach ($file in @(
    'chrome.rs','icons.rs','inspector.rs','layers.rs','tabs_pages.rs','widgets.rs'
    'overlay.rs','overlay\reservations.rs','settings\glyphs.rs','settings\toolbar.rs'
)) {
    "$root\crates\ink-desktop\src\$file"
}

function Send-InkView($Record, $Version) {
    $id = $Record.Id
    Write-InkRecord "$run\sessions\$id\view.json" $Version.View
    $Record.View = $Version.View
    Write-InkRecord "$registry\$id.json" $Record
}

function Set-InkHotStatus($Record, $Current, $Attempt) {
    $Record.LatestView = $Current.View
    $applied = Read-InkRecord "$($Record.Checkout)\.ink-local\dev\sessions\$($Record.Id)\applied.json"
    $Record.Applied = $applied.Applied ?? $Record.Build
    if ($Record.Build -ne $Current.Build -or $Attempt.Status -eq 'Reload required') {
        $Record.Status = 'Reload required'
    } elseif ($applied.Error -and $applied.View -eq $Record.View) {
        $Record.Status = 'View failed'
        $Record.ViewError = $applied.Error
    } elseif ($Record.View -ne $Record.Applied) {
        $Record.Status = 'Loading view'
    } elseif ($Record.View -ne $Current.View) {
        $Record.Status = 'Update available'
    }
}

function Get-InkLibraryName($Path) {
    # The import library names Cargo's hashed DLL, even when Cargo also publishes a plain alias.
    $pe = [Reflection.PortableExecutable.PEReader]::new([IO.File]::OpenRead($Path))
    try {
        $exports = $pe.GetSectionData($pe.PEHeaders.PEHeader.ExportTableDirectory.RelativeVirtualAddress).GetReader()
        $exports.Offset = 12 # IMAGE_EXPORT_DIRECTORY.Name
        $name = $pe.GetSectionData($exports.ReadInt32()).GetReader().ReadUTF8(64).Split([char]0)[0]
        if ($name -notmatch '^ink_(backend|runtime)(-[0-9a-f]+)?\.dll$') { throw "Unexpected import name $name" }
        $name
    } finally { $pe.Dispose() }
}

function Invoke-InkHotCargo($Part, $Log, $Libraries, $Dirs) {
    $target = $inkPreviewCargo + @('--features','hot','--example',"ink_$Part")
    $flags = @('--','--cfg','ink_hot_linked','-Cprefer-dynamic') + $inkPreviewLinker
    if ($Part -eq 'view') { $flags += '--cfg','ink_hot_view' }
    foreach ($dir in $Dirs) { $flags += "-Ldependency=$dir" }
    foreach ($path in $Libraries) {
        $name = [IO.Path]::GetFileNameWithoutExtension($path).Split('-')[0]
        $flags += '--extern',"$name=$path"
    }
    # Cargo supplies direct dependencies via --extern. When a dylib needs the same
    # crates transitively, rustc also needs their exact directories on its search path.
    if ($Part -eq 'backend') {
        $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
        if ($LASTEXITCODE) { throw 'Could not read the desktop dependencies.' }
        $direct = ($metadata.packages | Where-Object name -eq 'ink-desktop').dependencies.name -replace '-','_'
        cargo rustc @target --message-format json-render-diagnostics @flags 2>> $Log | ForEach-Object {
            $artifact = $_ | ConvertFrom-Json
            if ($artifact.reason -eq 'compiler-artifact' -and $artifact.target.name -in $direct) {
                foreach ($file in $artifact.filenames) {
                    if ($file.EndsWith('.rlib')) { [IO.Path]::GetDirectoryName($file) }
                }
            }
        }
    } else {
        cargo rustc @target @flags *>> $Log
    }
    if ($LASTEXITCODE) { throw "Building ink_$Part exited with $LASTEXITCODE" }
}

function New-InkRuntime($Build, $Log) {
    $out = "$root\target\debug\examples"
    $old = $env:INK_HOT_BUILD
    try {
        $env:INK_HOT_BUILD = $Build
        $dirs = @(Invoke-InkHotCargo backend $Log | Sort-Object -Unique)
        $libs = @("$out\ink_backend.dll")
        Invoke-InkHotCargo runtime $Log $libs ($dirs + $out)
        $libs += "$out\ink_runtime.dll"
        Invoke-InkHotCargo start $Log $libs ($dirs + $out)
        $libdir = rustc --print target-libdir
        $std = @(Get-ChildItem -LiteralPath $libdir -Filter 'std-*.dll')
        if ($std.Count -ne 1) { throw 'Expected the Windows MSVC Rust standard library.' }
        $files = @{ 'ink.exe' = "$out\ink_start.exe"; $std[0].Name = $std[0].FullName }
        foreach ($lib in $libs) {
            $name = Get-InkLibraryName $lib
            $files[$name] = $lib
            $files["$name.lib"] = "$lib.lib"
        }
        @{ Files = $files; Dirs = $dirs }
    } finally { $env:INK_HOT_BUILD = $old }
}

function New-InkView($Current, $Directory, $View, $Log) {
    $libs = foreach ($file in $Current.Libraries) {
        if ($file -like 'ink_*.dll') { "$Directory\$file" }
    }
    $old = $env:INK_HOT_VIEW
    try {
        $env:INK_HOT_VIEW = $View
        Invoke-InkHotCargo view $Log $libs ($Current.Dirs + $Directory)
    } finally { $env:INK_HOT_VIEW = $old }
}

function Remove-InkViews($Directory, $Keep) {
    foreach ($file in [IO.Directory]::EnumerateFiles($Directory, 'gen-*.dll')) {
        $name = [IO.Path]::GetFileName($file)
        if ($name -notmatch '^gen-\d{17}\.dll$' -or $name -eq "gen-$Keep.dll") { continue }
        try { [IO.File]::Delete($file) }
        catch [IO.IOException], [UnauthorizedAccessException] {
            # Loaded views remain mapped until every host using them closes.
        }
    }
}
