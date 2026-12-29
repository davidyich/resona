# Build a local native Windows directory. No installer, registration, or profile access.
param(
    [ValidateSet('Test','Stable')][string]$Channel = 'Test',
    [switch]$DebugBuild,
    [switch]$StockClock
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$destination = "$root/.artifacts/native/$Channel"
$configuration = if ($DebugBuild) {'debug'} else {'release'}
$manifest = "$root/rust/Cargo.toml"
if ($Channel -eq 'Test') {
    node "$PSScriptRoot/blueprint.mjs"
    if ($LASTEXITCODE) {throw 'Failed to prepare the Rust Test icon'}
} elseif (!(Test-Path "$root/dist/icon.ico")) {
    Push-Location $root
    try {node scripts/icons.mjs; if ($LASTEXITCODE) {throw 'Failed to prepare Resona icons'}}
    finally {Pop-Location}
}
$build = @('build','--locked','--manifest-path',$manifest,'--target-dir',"$root/rust/target",'-p','resona','-p','resona-cli','-p','resona-tinyasr')
. "$PSScriptRoot/windows-clock.ps1"
$backend = Get-ResonaWindowsBackend $root -StockClock:$StockClock
$build += @('--config',$backend,'--features','resona/dock-filter')
if ($Channel -eq 'Test') { $build += @('--features','test-channel') }
else { $build += @('--features','resona/installed,resona-cli/installed') }
if (-not $DebugBuild) { $build += '--release' }
& cargo @build
if ($LASTEXITCODE) {throw 'Native build failed'}
$bin = "$root/native/bin"
$speech = "$root/node_modules/@transcribe-cpp/win32-x64-cpu-vulkan"
if (-not (Test-Path "$speech/contract.json") -or -not (Test-Path "$bin/capture.exe")) {
    throw 'Build the platform helpers with npm run native and install the locked speech package first.'
}
New-Item -ItemType Directory -Force "$destination/bin" | Out-Null
foreach ($program in 'resona.exe','resona-cli.exe','resona-read.exe','resona-tinyasr.exe') {
    Copy-Item -LiteralPath "$root/rust/target/$configuration/$program" -Destination $destination -Force
}
foreach ($file in 'ffmpeg.exe','zlib1.dll','capture.exe','keys.exe','resona_window.dll') {
    Copy-Item -LiteralPath "$bin/$file" -Destination "$destination/bin" -Force
}
New-Item "$destination/speech" -ItemType Directory -Force | Out-Null
Copy-Item -Path "$speech/*" -Destination "$destination/speech" -Recurse -Force
node "$PSScriptRoot/snapshot-licenses.mjs" --stage-windows $Channel
if ($LASTEXITCODE) {throw 'Failed to prepare native notices'}
$licenseFolder = $backend.Split("'")[1]
Copy-Item -LiteralPath "$licenseFolder/LICENSE-APACHE" -Destination "$destination/GPUI-Windows-LICENSE" -Force
$version = (Get-Item "$destination/resona.exe").VersionInfo.ProductVersion
$notes = "$root/releases/v$version.md"
$copy = "$destination/release-notes.md"
if (Test-Path -LiteralPath $notes -PathType Leaf) {
    Copy-Item -LiteralPath $notes -Destination $copy -Force
} elseif (!$DebugBuild) {
    throw "Missing release notes for $version"
} elseif (Test-Path -LiteralPath $copy -PathType Leaf) {
    Remove-Item -LiteralPath $copy
}
$receipt = @{
    configuration=$configuration
    version=$version
    channel=$Channel
    executable=(Get-FileHash -LiteralPath "$destination/resona.exe").Hash
    notes=if (Test-Path -LiteralPath $copy) { (Get-FileHash -LiteralPath $copy).Hash } else { '' }
}
$receipt | ConvertTo-Json | Set-Content -LiteralPath "$destination/build.json" -Encoding utf8NoBOM
Get-Item "$destination/resona.exe","$destination/resona-cli.exe","$destination/resona-read.exe" | Select-Object Name,FullName,Length
