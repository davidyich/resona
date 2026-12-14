# Building Resona

[Русский](BUILD.ru.md) · [Package signing](docs/signing.md)

Install Node.js 24 or later, npm and stable Rust. On macOS, install Xcode Command Line Tools. On Windows, install Visual Studio Build Tools with C++ support and Windows SDK 10.0.22621 or later. Run the commands in **x64 Native Tools Command Prompt for VS**.

```sh
git clone https://github.com/davidyich/resona.git
cd resona
npm ci
npm run check
npm run build
npm test
npm start
```

The first build fetches Rust dependencies and the FFmpeg 8.1.2 binary for your platform, then verifies its SHA-256. Run `npm run native` after changing native code. Run `npm run dist` to package the desktop app in `release`. Maintainers can also use **Desktop → Run workflow** on GitHub Actions.

For speech tests, select **Check local ASR in the packaged app**. The workflow downloads about 2.8 GB of model weights. It checks GigaAM v4, Parakeet Ultra and Sortformer on synthetic speech, then checks Whisper Large v3 text and timestamps using a recording with a pause. The temporary library is deleted afterwards. Test your own microphone and system audio in **Settings → Shortcuts & access**.

## Portable Windows archive from a Mac

Run `npm run build`, then cross-compile the [Rust library](native/audio/README.md) and [audio capture helper](native/capture/README.md). Place the Windows binaries in `native/bin/win`. Use LLVM MinGW for both helpers.

```sh
x86_64-w64-mingw32-clang++ -std=c++17 -O2 -static native/keys/Keys.cpp -o native/bin/win/keys.exe -luser32 -lcrypt32
node scripts/ffmpeg.mjs win32-x64
mkdir -p .artifacts/win
cp package.json package-lock.json .artifacts/win/
(cd .artifacts/win && npm ci --os=win32 --cpu=x64 --omit=dev --ignore-scripts)
curl -fL https://github.com/electron/electron/releases/download/v45.7.0/electron-v45.7.0-win32-x64.zip -o .artifacts/win/electron.zip
node scripts/windows-portable.mjs
node scripts/ffmpeg.mjs source
```

On macOS, `npm run pack` reuses `release/mac.noindex/mac-arm64/Resona.app` to keep unpacked builds out of Spotlight. Run `node scripts/mac-dmg.mjs` to create the disk image in `release`. To keep privacy permissions across upgrades, sign every build with the same identity: a [Developer ID](docs/signing.md) with notarization, or a self-signed certificate, which is used automatically when its `Resona Local Signing` identity is present in the Keychain. Self-signed builds are not notarized and still use the manual installer. For independent development without the release certificate, run `npm run pack` or explicitly set `RESONA_SIGN_MAC_LOCAL=0` for a test ZIP or DMG. The [release workflow](docs/local-signing.md) requires both macOS signing secrets.

Include the FFmpeg source archive in the release and retain the [third-party notices](THIRD_PARTY_NOTICES.md).
