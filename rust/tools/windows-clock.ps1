# Use a Cargo source override for the staged build. Leave the registry and lockfile alone.
function Get-ResonaWindowsBackend([string]$root, [switch]$StockClock) {
    # Fetch the complete feature set needed by snapshot-licenses.mjs before it runs offline.
    $metadata = cargo metadata --format-version 1 --manifest-path "$root/rust/Cargo.toml" --locked --filter-platform x86_64-pc-windows-msvc --features resona/test-channel,resona/dock-filter
    if ($LASTEXITCODE) {throw 'Failed to locate the pinned GPUI Windows backend'}
    $packages = ($metadata | ConvertFrom-Json -AsHashtable -Depth 100).packages
    $parts = [ordered]@{'gpui_renderer_d3d11'='gpui-composition'; 'gpui'='gpui-core'; 'gpui_platform_windows'='gpui-windows'}
    $paths = foreach ($name in $parts.Keys) {
        $gpui = $packages | Where-Object { $_.name -eq $name -and $_.version -eq '0.3.0' }
        if ($gpui.source -ne 'registry+https://github.com/rust-lang/crates.io-index') {throw "Expected $name 0.3.0 from the registry"}
        $patch = "$root/rust/tools/$($parts[$name]).patch"
        $revision = (Get-FileHash $patch).Hash.Substring(0,12)
        $density = switch ($name) {
            'gpui' { "$root/rust/tools/gpui-density-core.patch" }
            'gpui_platform_windows' { "$root/rust/tools/gpui-density-windows.patch" }
            default { $null }
        }
        if ($density) { $revision += (Get-FileHash $density).Hash.Substring(0,12) }
        if ($name -eq 'gpui_platform_windows' -and $StockClock) { $revision += '-stock' }
        if ($name -eq 'gpui') {
            $scroll = "$root/rust/tools/scroll-effects.rs"
            $popup = "$root/rust/tools/popup-motion.rs"
            $revision += (Get-FileHash $popup).Hash.Substring(0,8)
            $revision += (Get-FileHash $scroll).Hash.Substring(0,8)
        }
        if ($name -eq 'gpui_renderer_d3d11') {
            $shader = "$root/rust/tools/dock.hlsl"
            $renderer = "$root/rust/tools/dock-renderer.rs"
            $region = "$root/rust/tools/metal-region.rs"
            $revision += (Get-FileHash $region).Hash.Substring(0,8)
            $effects = "$root/rust/tools/effects.rs"
            $revision += (Get-FileHash $shader).Hash.Substring(0,8) + (Get-FileHash $renderer).Hash.Substring(0,8) + (Get-FileHash $effects).Hash.Substring(0,8)
        }
        $source = Split-Path $gpui.manifest_path -Parent
        $folder = "rust/target/$($parts[$name])-$revision"
        if (-not (Test-Path -LiteralPath "$root/$folder/applied")) {
            New-Item -ItemType Directory -Force "$root/$folder" | Out-Null
            Copy-Item -LiteralPath "$source/Cargo.toml","$source/LICENSE-APACHE","$source/src" -Destination "$root/$folder" -Force -Recurse
            if (Test-Path -LiteralPath "$source/build.rs") {
                Copy-Item -LiteralPath "$source/build.rs" -Destination "$root/$folder" -Force
            }
            # The registry has LF sources even when Git checks out patches with CRLF.
            $diff = "$root/$folder/resona.patch"
            [IO.File]::WriteAllText($diff, [IO.File]::ReadAllText($patch).Replace([string][char]13, ''))
            if ($name -ne 'gpui_platform_windows' -or !$StockClock) {
                git -C $root apply --no-index --directory=$folder $diff
                if ($LASTEXITCODE) {throw 'The GPUI backend has changed. Check the patches.'}
            }
            if ($density) {
                [IO.File]::WriteAllText($diff, [IO.File]::ReadAllText($density).Replace([string][char]13, ''))
                git -C $root apply --no-index --directory=$folder $diff
                if ($LASTEXITCODE) {throw 'The GPUI density backend has changed. Check the patches.'}
            }
            if ($name -eq 'gpui') {
                Copy-Item -LiteralPath "$source/README.md","$source/resources" -Destination "$root/$folder" -Force -Recurse
                Copy-Item -LiteralPath $popup -Destination "$root/$folder/src/resona_popup.rs" -Force
                Copy-Item -LiteralPath $scroll -Destination "$root/$folder/src/resona.rs" -Force
            }
            if ($name -eq 'gpui_renderer_d3d11') {
                Copy-Item -LiteralPath $effects -Destination "$root/$folder/src/effects.rs" -Force
                Copy-Item -LiteralPath $renderer -Destination "$root/$folder/src/dock.rs" -Force
                Copy-Item -LiteralPath $region -Destination "$root/$folder/src/metal-region.rs" -Force
                Add-Content -LiteralPath "$root/$folder/src/shaders.hlsl" -Value ("`n" + (Get-Content -Raw -LiteralPath $shader)) -Encoding utf8
            }
            Set-Content -LiteralPath "$root/$folder/applied" -Value $gpui.id
        }
        "'$root/$folder'".Replace('\','/')
    }
    return "paths=[$($paths -join ',')]"
}
