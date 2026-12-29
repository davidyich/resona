# Both installer and archive are built from the same allow-list.
param(
    [ValidateSet('Test','Stable')][string]$Channel = 'Test',
    [string]$Compiler,
    [switch]$Verify
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/../..").Path
$stage="$root\.artifacts\native\$Channel"
$spec = if ($Channel -eq 'Test') {
    $beta=[regex]::Match([IO.File]::ReadAllText("$root/rust/desktop/Cargo.toml"), '(?m)^version = "(\d+\.\d+\.\d+-beta\.[1-9]\d*)"').Groups[1].Value
    if (!$beta) { throw 'Expected a Test package version' }
    @{title='Resona Test';version=$beta;icon='icon-gpui.ico'}
} else {
    $stable=([IO.File]::ReadAllText("$root/package.json") | ConvertFrom-Json).version
    if ($stable -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected a stable package version' }
    @{title='Resona';version=$stable;icon='icon.ico'}
}
$info=(Get-Item "$stage\resona.exe").VersionInfo
if($info.ProductName -cne $spec.title -or $info.ProductVersion -cne $spec.version) {throw 'Unexpected channel or version. Run stage.ps1 first.'}
$receipt = Get-Content -LiteralPath "$stage/build.json" -Raw | ConvertFrom-Json
$notes = "$root/releases/v$($spec.version).md"
if ($receipt.configuration -cne 'release' -or $receipt.channel -cne $Channel -or $receipt.version -cne $spec.version -or
    $receipt.executable -cne (Get-FileHash -LiteralPath "$stage/resona.exe").Hash -or
    !$receipt.notes -or $receipt.notes -cne (Get-FileHash -LiteralPath $notes).Hash -or
    $receipt.notes -cne (Get-FileHash -LiteralPath "$stage/release-notes.md").Hash) {
    throw 'Stage a release with its matching bilingual notes before packaging.'
}
if(!$Compiler) {
    $bin=Get-Command makensis.exe -ErrorAction SilentlyContinue
    if($bin){ $Compiler=$bin.Source }
    foreach ($location in 'ProgramFilesX86','ProgramFiles') {
        $candidate = Join-Path ([Environment]::GetFolderPath($location)) 'NSIS\makensis.exe'
        if (!$Compiler -and (Test-Path -LiteralPath $candidate -PathType Leaf)) { $Compiler=$candidate }
    }
    $cache="$env:LOCALAPPDATA\electron-builder\Cache\nsis-3.0.4.1"
    if (!$Compiler -and (Test-Path -LiteralPath $cache -PathType Container)) {
        $Compiler=Get-ChildItem -LiteralPath $cache -File -Filter 'makensis.exe' -Recurse |
            Where-Object {$_.Directory.Name -ne 'Bin'} | Select-Object -First 1 -ExpandProperty FullName
    }
}
if(!$Compiler){throw 'NSIS compiler not found'}
$dir=(New-Item -ItemType Directory -Path "$root\.artifacts\kit-$Channel-$([guid]::NewGuid().ToString('N'))").FullName
$dir
$archive="$dir\$($spec.title) $($spec.version) GPUI x64.zip"
$installer="$dir\$($spec.title) $($spec.version) GPUI Setup x64.exe"
$notices = @(node "$PSScriptRoot/snapshot-licenses.mjs" --windows-names)
if ($LASTEXITCODE -or !$notices.Count) {throw 'Failed to list native notices'}
$files=@('resona.exe','resona-cli.exe','resona-read.exe','resona-tinyasr.exe','GPUI-Windows-LICENSE','release-notes.md','build.json',
    'bin\ffmpeg.exe','bin\capture.exe','bin\keys.exe','bin\zlib1.dll','bin\resona_window.dll')
$files += $notices
# The runtime requires the entire pinned bundle, including package.json.
$pins = (Get-Content "$root/rust/crates/audio/src/speech/bundles.json" -Raw | ConvertFrom-Json -AsHashtable)['win32-x64-cpu-vulkan']
if (!$pins.Count) { throw 'Missing Windows speech manifest' }
foreach ($name in $pins.Keys) {
    if ($name -cnotmatch '^(?:licenses/)?[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*$') { throw "Invalid speech path $name" }
    $path = 'speech\' + $name.Replace('/','\')
    $file = Get-Item -LiteralPath "$stage\$path"
    if ($file.LinkType -or $file.Length -ne $pins[$name].size -or
        (Get-FileHash -LiteralPath $file.FullName).Hash -ne $pins[$name].sha256) { throw "Unexpected speech file $name" }
    $files += $path
}
$files=$files|Sort-Object -Unique
$install=@();$uninstall=@();$digests=@{}
$zip=[IO.Compression.ZipFile]::Open($archive,[IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($path in $files) {
        $src=Get-Item -LiteralPath "$stage\$path"
        if ($src.LinkType) {throw "Unexpected link $path"}
        $digests[$path]=(Get-FileHash -LiteralPath $src.FullName).Hash
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$src.FullName,$path.Replace('\','/'))
        $parent=Split-Path $path -Parent
        $install+='SetOutPath "$INSTDIR\'+$parent+'"'
        $install+='File "'+$src.FullName.Replace('$','$$')+'"'
        $uninstall+='Delete "$INSTDIR\'+$path+'"'
    }
} finally {$zip.Dispose()}
$uninstall+=@('RMDir "$INSTDIR\speech\licenses"','RMDir "$INSTDIR\speech"','RMDir "$INSTDIR\bin"')
Set-Content "$dir\install.nsh" -Value $install -Encoding utf8BOM
Set-Content "$dir\uninstall.nsh" -Value $uninstall -Encoding utf8BOM
& $Compiler '/V2' "/DPRODUCT=$($spec.title)" "/DVERSION=$($spec.version)" "/DCHANNEL=$Channel" "/DICON=$root\dist\$($spec.icon)" "/DMANIFEST=$dir" "/DPACKAGE=$installer" "$PSScriptRoot\local.nsi"
if($LASTEXITCODE -or !(Test-Path $installer)){throw 'Installer build failed'}
Get-FileHash -LiteralPath $installer,$archive|ForEach-Object{"$($_.Hash)  $(Split-Path $_.Path -Leaf)"} | Set-Content "$dir\SHA256SUMS" -Encoding ascii
Get-Content "$dir\SHA256SUMS"
if(!$Verify){return}
function Test-Payload([string]$Folder){
    foreach($path in $files){
        if((Get-FileHash -LiteralPath "$Folder\$path").Hash -ne $digests[$path]){throw "Mismatch in $path"}
    }
}
[IO.Compression.ZipFile]::ExtractToDirectory($archive,"$dir\portable")
Test-Payload "$dir\portable"
$target="$dir\isolated app"
New-Item -ItemType Directory -Path $target | Out-Null
$occupied=New-Item -ItemType Directory -Path "$dir\other app"
Set-Content -LiteralPath "$occupied\sentinel" -Value fixture -Encoding ascii
$proc=Start-Process -FilePath $installer -ArgumentList @('/S',"/D=$occupied") -PassThru -Wait -WindowStyle Hidden
if(!$proc.ExitCode -or @(Get-ChildItem -LiteralPath $occupied -Force).Count -ne 1 -or
    (Get-Content -LiteralPath "$occupied\sentinel") -ne 'fixture'){throw 'Unrelated directory accepted or modified'}
if ($Channel -eq 'Stable') {
    # A stray native marker in another application's directory proves nothing.
    Set-Content -LiteralPath "$occupied\.gpui-Stable" -Value '0.3.2' -NoNewline
    $proc=Start-Process -FilePath $installer -ArgumentList @('/S','/UPDATE',"/D=$occupied") -PassThru -Wait -WindowStyle Hidden
    if (!$proc.ExitCode -or (Test-Path "$occupied\resona.exe")) {throw 'Accepted an unverified update target'}
    if (Test-Path "$dir\portable\.resona-installed") {throw 'Portable archive contains registration marker'}
}
foreach($cycle in 1,2) {
    $options = @('/S',"/D=$target")
    if ($Channel -eq 'Stable' -and $cycle -eq 2) {
        $options = @('/S','/UPDATE',"/D=$target")
        $lock = [IO.File]::Open("$target\resona.exe",'Open','Read','None')
        try {
            $locked=Start-Process -FilePath $installer -ArgumentList $options -PassThru -Wait -WindowStyle Hidden
            if (!$locked.ExitCode) {throw 'Accepted a locked program'}
        } finally { $lock.Dispose() }
        Test-Payload $target
    }
    $proc=Start-Process -FilePath $installer -ArgumentList $options -PassThru -Wait -WindowStyle Hidden
    if($proc.ExitCode -ne 0){throw "Installation $cycle failed"}
    Test-Payload $target
    if (Test-Path "$target\.resona-installed") {throw 'Isolated installer registered the application'}
    if ($cycle -eq 1){Set-Content -LiteralPath "$target\preserved.txt" -Value 'fixture' -Encoding ascii}
}
if(!(Test-Path -LiteralPath "$target\.gpui-$Channel")){throw 'Wrong channel marker'}
$proc=Start-Process -FilePath "$target\Uninstall.exe" -ArgumentList '/S' -Wait -PassThru -WindowStyle Hidden
if($proc.ExitCode -or (Test-Path "$target\resona.exe") -or (Get-Content "$target\preserved.txt") -ne 'fixture'){throw 'Uninstall failed'}
"Verified $($files.Count) files, occupied path refusal, empty path install, reinstall, uninstall and unrelated file preservation"
& "$PSScriptRoot\smoke-windows.ps1" -Kit $dir -Channel $Channel
