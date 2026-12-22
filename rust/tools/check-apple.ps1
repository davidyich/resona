# Type-check the native macOS target on Windows. The real Metal source and
# generated scene bindings are embedded with GPUI's runtime_shaders feature.
# Linking, compiling Metal, signing and rendering still require a Mac.
param([switch]$Stable, [switch]$MetalTests, [switch]$Installed)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/../..").Path.Replace('\','/')
$target='aarch64-apple-darwin'
$channel=if ($Stable){'Stable'}else{'Test'}
$stage=node "$PSScriptRoot/package-mac.mjs" $channel --stage-metal-cross
if ($LASTEXITCODE) {throw 'Failed to prepare the pinned GPUI Metal backend'}
$stage=$stage | ConvertFrom-Json
$check="$root/rust/target/check-apple-$channel"
New-Item -ItemType Directory -Force -Path $check | Out-Null
$utf8=New-Object System.Text.UTF8Encoding($false)
# The host build script needs cbindgen on Windows as well. This one
# dependency-graph change belongs to the isolated root, never the app lock.
$apple="$root/$($stage.dir)/apple"
$desktop=[IO.File]::ReadAllText("$root/rust/desktop/Cargo.toml").Replace('../crates/',"$root/rust/crates/")
$desktop=$desktop.Replace('[package]', "[package]`nbuild = `"$root/rust/desktop/build.rs`"")
$manifest=@"
$desktop
[workspace]
resolver = "3"
[[bin]]
name = "resona"
path = "$root/rust/desktop/src/main.rs"
[patch.crates-io]
gpui_platform_apple = { path = "$apple" }
[profile.dev]
debug = 0
"@
[IO.File]::WriteAllText("$check/Cargo.toml", $manifest, $utf8)
[IO.File]::WriteAllText("$check/metal.toml", $stage.paths, $utf8)
Copy-Item -LiteralPath "$root/rust/Cargo.lock" -Destination "$check/Cargo.lock" -Force
$features='gpui_platform/runtime_shaders,dock-filter'
if (!$Stable) { $features+=',test-channel' }
if ($Installed) { $features+=',installed' }
cargo check --config "$check/metal.toml" --manifest-path "$check/Cargo.toml" --target-dir "$root/rust/target" --target $target --all-targets --features $features --message-format short
if ($LASTEXITCODE) {throw 'Apple target check failed'}
if ($MetalTests) {
    # Execute only pure geometry checks on the host. The renderer tests must
    # be run on Apple Silicon using package-mac.mjs Test --test-metal.
    $probe="$check/metal-region-tests.exe"
    rustc --edition 2024 --test "$PSScriptRoot/metal-region.rs" -o $probe
    if ($LASTEXITCODE) {throw 'Could not compile Metal region tests'}
    & $probe
    if ($LASTEXITCODE) {throw 'Metal region tests failed'}
    cargo check --config "$check/metal.toml" --manifest-path "$apple/Cargo.toml" --target-dir "$root/rust/target" --target $target -p gpui_platform_apple --tests --features runtime_shaders,test-support --message-format short
    if ($LASTEXITCODE) {throw 'Could not type-check the Metal renderer tests'}
}
