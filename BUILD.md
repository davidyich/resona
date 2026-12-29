# Build Resona 0.3.8

[Русский](BUILD.ru.md) · [Installation](INSTALL.md) · [Release notes](releases/v0.3.8.md#english)

Use tag `rust-v0.3.8`, Rust 1.100.1 or later, Node.js 24 or later, npm and Git. Run these commands from the repository root. Node prepares the helpers, icons and pinned speech libraries. The application runs without Node or Electron.

Stable uses the [update service](update-service/README.md) at `https://devos.run/resona` on both platforms. To override the base URL, set `RESONA_UPDATE_ORIGIN` at build time. The Windows workflow reads the repository variable of the same name. An empty value keeps the default. The client appends `/v1/latest`. Set `RESONA_DISABLE_UPDATE_STATS=1` at launch to check GitHub directly.

## macOS on Apple silicon

Install Xcode with the command line tools. Use an arm64 shell.

```sh
npm ci --ignore-scripts
npm run native
cargo test --manifest-path rust/Cargo.toml --locked --workspace --features gpui_platform/runtime_shaders
cargo test --manifest-path rust/crates/audio/Cargo.toml --locked
node rust/tools/package-mac.mjs Stable
```

The last command prints the path to an ad hoc signed Resona.app. The distributed build uses the Resona signing certificate and embedded Metal shader source. Apple has not notarized it.

## Windows x64

Install Visual Studio Build Tools with C++, Windows SDK 10.0.22621 or later, PowerShell 7 and NSIS. Open PowerShell 7 from the x64 Native Tools Command Prompt for Visual Studio.

```powershell
npm ci --ignore-scripts
npm run native
./rust/tools/stage.ps1 -Channel Stable
./rust/tools/package.ps1 -Channel Stable -Verify
```

The package directory contains an installer, ZIP and checksums. Verification exercises installation and the unpacked client on a disposable desktop. The manual Desktop workflow performs the same build and checks.

## Local development

For local dictation builds, keep `resona-tinyasr` next to the Resona executable. Run `cargo build --manifest-path rust/Cargo.toml --locked -p resona-tinyasr` with the same profile as the app. Both packaging scripts already include this step. Model weights download separately from Voice settings.

Both packaging scripts patch local copies of GPUI and enable the installed profile. Set `RESONA_PROFILE` to an empty absolute temporary directory for the app and CLI when testing. A plain Cargo build uses an isolated profile by default. Keep the entire packaged directory together. See [third-party notices](THIRD_PARTY_NOTICES.md) and [Rust licenses](RUST-NOTICES.txt).

The [Electron sources and build guide](https://github.com/davidyich/resona/blob/v0.2.5/BUILD.md) remain available at the old tag.
