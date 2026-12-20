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

The first build fetches Rust dependencies and the FFmpeg 8.1.2 binary for your platform, then verifies its SHA-256. Windows also downloads the pinned MSYS2 zlib package and places `zlib1.dll` alongside FFmpeg; both Windows packaging paths include it. Run `npm run native` after changing native code. Run `npm run dist` to package the desktop app in `release`. Maintainers can also use **Desktop → Run workflow** on GitHub Actions.

For speech tests, select **Check local ASR in the packaged app**. The workflow downloads about 2.8 GB of model weights. It checks GigaAM v4, Parakeet Ultra and Sortformer on synthetic speech, then checks Whisper Large v3 text and timestamps using a recording with a pause. The temporary library is deleted afterwards. Test your own microphone and system audio in **Settings → System**.

## Test builds and dictation timing

`npm start` and prerelease versions such as `0.1.22-beta.1` run as **Resona Test**. Set `RESONA_TEST_BUILD=1` for packaging commands to build a test copy from a numeric version. On Windows run `set RESONA_TEST_BUILD=1` in the build prompt before `npm run pack` or `npm run dist`. On macOS use `RESONA_TEST_BUILD=1 npm run pack`. The output is in `release/test.noindex`. Use the same variable when running the DMG or portable ZIP script. The blue icon identifies the separate test app and tray. It has its own profile, library and model directory. While both apps run, the regular app handles global shortcuts. After it quits, Resona Test automatically takes over.

To give a build its own beta version, set `RESONA_TEST_VERSION=0.1.22-beta.1` in the environment for every step from `npm run build` through packaging. Resona Test uses this version and the notes from `releases/v0.1.22-beta.1.md`. The version in `package.json` stays unchanged.

After `npm run build`, install GigaAM v4 and Silero in the regular app or set `RESONA_MODELS` to a directory with both files. Run the same synthetic Russian sample on both machines.

```sh
npm run benchmark:dictation -- 120
npm run benchmark:dictation -- 120 --auto
npm run benchmark:dictation -- 3 --compare
npm run benchmark:dictation -- 3 --compare --auto
node --expose-gc scripts/benchmark-dictation.mjs 500 --idle
```

On Windows, GigaAM v4 dictation uses CPU to avoid GPU startup overhead. Meetings use Vulkan, or CUDA when its support pack is installed. Speaker separation also uses an available Vulkan device, with CPU fallback. Use `--auto` to check automatic device selection, or `--cpu` to force CPU recognition. `--compare` also needs Whisper Large v3 and measures short meetings on the same audio. `--meeting --minutes=5 --require-backend=vulkan` checks a longer synthetic meeting and rejects a different recognition backend; set `RESONA_GIGAAM_BACKEND=vulkan` when CUDA is installed. Set `RESONA_DIARIZATION_BACKEND=cpu` to compare CPU speaker separation. The manual **Windows speech benchmark** workflow uses a temporary Windows runner with no production credentials.

Compare the actual backend, worker count, model load, pause detection, recognition, and time from queuing saved audio to the insertion callback. The first run is separate from the median and 95th percentile. The test uses a temporary library and no API keys. Microphone stop, AI cleanup and text entry in the target application are outside the measurement. The last command also reports memory and waits for worker shutdown after a minute of inactivity.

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
