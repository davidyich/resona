# Windows D3D11 test with GPUI-only density overrides. Never calls a Windows
# DPI setter and never starts a screen reader or displays a test window.
param([switch]$Stable)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../..").Path
. "$PSScriptRoot/windows-clock.ps1"
$previousOffline = $env:CARGO_NET_OFFLINE
$previousOutput = $env:RESONA_DPI_PROBE
try {
    $env:CARGO_NET_OFFLINE = 'true'
    $backend = Get-ResonaWindowsBackend $root
    $gpui = [regex]::Match($backend,"'([^']+/gpui-core-[0-9A-Fa-f]+)'").Groups[1].Value
    if (!$gpui -or !(Test-Path -LiteralPath "$gpui/applied")) { throw 'Expected the staged GPUI core' }
    $revision = (Get-FileHash -LiteralPath $PSCommandPath).Hash.Substring(0,12)
    $probe = "$gpui-dpi-$revision"
    # Keep instrumentation local to this separate path override. AccessKit's
    # debug JSON normally omits physical bounds, although AccessKit has them.
    if (!(Test-Path -LiteralPath "$probe/dpi-ready")) {
        $stage = "$probe-$([guid]::NewGuid().ToString('N'))"
        Copy-Item -LiteralPath $gpui -Destination $stage -Recurse
        function Add-ResonaDpiInstrumentation([string]$file,[string]$old,[string]$replacement) {
            $code = [IO.File]::ReadAllText($file)
            if ($code.IndexOf($old) -lt 0 -or $code.IndexOf($old) -ne $code.LastIndexOf($old)) { throw "Expected a unique GPUI 0.3.0 anchor in $file" }
            [IO.File]::WriteAllText($file, $code.Replace($old,$replacement),[Text.UTF8Encoding]::new($false))
        }
        $window = "$stage/src/window.rs"
        Add-ResonaDpiInstrumentation $window 'let a11y_active_flag = Arc::new(AtomicBool::new(false));' @'
        let probe = cfg!(feature="test-support") && std::env::var_os("RESONA_DPI_PROBE").is_some();
        let a11y_active_flag = Arc::new(AtomicBool::new(probe));
'@
        Add-ResonaDpiInstrumentation $window 'if !accessibility_force_disabled {' 'if !accessibility_force_disabled && !probe {'
        Add-ResonaDpiInstrumentation $window 'if should_send_a11y_update {' 'if should_send_a11y_update && std::env::var_os("RESONA_DPI_PROBE").is_none() {'
        Add-ResonaDpiInstrumentation $window 'pub fn set_scale_factor(&mut self, scale_factor: f32) {' @'
        pub fn set_scale_factor(&mut self, scale_factor: f32) {
            if std::env::var_os("RESONA_DPI_PROBE").is_some() {
                self.viewport_size = crate::size(crate::px(560.0),crate::px(410.0));
            }
'@
        Add-ResonaDpiInstrumentation "$stage/src/window/a11y/debug.rs" 'map.insert("aria".into(), serde_json::Value::Object(aria));' @'
        if let Some(b) = node.bounds() {
            map.insert("bounds".into(),json!([b.x0,b.y0,b.x1,b.y1]));
        }
        map.insert("aria".into(), serde_json::Value::Object(aria));
'@
        Set-Content -LiteralPath "$stage/dpi-ready" -Value $revision
        Rename-Item -LiteralPath $stage -NewName (Split-Path $probe -Leaf)
    }
    $backend = $backend.Replace($gpui,$probe)
    $features = if ($Stable) {'dock-filter,gpu-probe'} else {'dock-filter,test-channel,gpu-probe'}
    $output = New-Item -ItemType Directory -Path "$root/.artifacts/dpi-$([guid]::NewGuid().ToString('N'))"
    $env:RESONA_DPI_PROBE = $output.FullName
    $output.FullName
    cargo test --config $backend --manifest-path "$root/rust/Cargo.toml" --locked --offline -p resona --features $features --message-format short style::dpi::hidden_dpi -- --ignored --exact --nocapture
    if ($LASTEXITCODE) {throw 'Failed hidden GPUI DPI checks'}
} finally {
    $env:CARGO_NET_OFFLINE = $previousOffline
    $env:RESONA_DPI_PROBE = $previousOutput
}
