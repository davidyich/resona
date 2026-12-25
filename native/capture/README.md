# Resona native capture

[Русский](README.ru.md)

Run `node native/capture/build.mjs` on the target operating system. The build writes `native/bin/capture` on macOS and `native/bin/capture.exe` on Windows. The macOS build needs Xcode Command Line Tools with a macOS 13 or later SDK. The Windows build needs MSVC and a Windows SDK with `audioclientactivationparams.h`, such as SDK 10.0.22621.0.

- `capture list` returns `{"type":"apps","apps":[{"pid":123,"name":"App"}]}`.
- `capture microphones` returns `{"type":"microphones","devices":[{"id":"device-id","name":"Microphone"}]}` for currently available inputs. Treat the IDs as opaque strings.
- On macOS, `capture access` returns the microphone status and `CGPreflightScreenCaptureAccess()` result without starting capture or requesting permission. Run it from the installed app. A direct shell invocation may test the terminal’s own permissions.
- `capture record <system|mic|both> [pid[,pid...]] [deviceID]` emits `{"type":"ready"}` once the requested sources start. Each `audio` message includes `channel`, `at` in milliseconds on the shared recording timeline, and `data` with base64 PCM signed 16-bit little-endian, mono, 16 kHz. `at` identifies the first sample in the block. Send `stop\n` or close stdin to stop.
- `capture probe <system|mic|both> [pid[,pid...]] [deviceID]` emits a result such as `{"type":"probe","mic":true,"system":true,"micSignal":true,"systemSignal":false}`. The first pair reports buffer delivery, including silent buffers. The signal flags require at least 400 samples of absolute amplitude 200 or more during the three-second check (16 kHz, signed 16-bit). The check ends early when all open sources have signal. No audio leaves the helper during a probe.
- Use `0` or omit the PID argument for the system mix. Use one or more comma-separated positive PIDs for application-only audio. The requested applications share one `system` channel. The microphone uses its own `mic` channel.
- The optional `deviceID` selects a microphone for `mic` or `both`. Use a PID of `0` to select the system mix along with a microphone. Omit the device ID or pass an empty string to use the OS default input. An unavailable ID reports an error.
- The macOS-only `capture request system 0` invokes the system permission request and reports its immediate result using the `probe` message. Run it from the shipped app after an explicit user action. A permission change may require relaunching the app.
- Errors are `{"type":"error","message":"…"}` messages. An unsuccessful probe still returns its observed results. The helper does not save audio to disk.

## macOS arm64

ScreenCaptureKit requires macOS 13 and Screen & System Audio Recording permission. The audio input uses AVAudioEngine. Microphone IDs are Core Audio device UIDs. The Electron app's Info.plist and the capture helper's embedded Info.plist both need `NSMicrophoneUsageDescription`. Keep a stable signing identity and sign the embedded helper as part of packaging. With Hardened Runtime, include the audio input entitlement on the helper and on app processes that access the microphone. The app should request microphone access from its UI before invoking capture. Probe and record use permission preflight checks.

PID `0` captures the system mix exposed by ScreenCaptureKit using its first available display. The selected PIDs share one ScreenCaptureKit application filter. The system can omit protected audio and applies its own application attribution. The app list contains regular GUI applications. See [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos).

## Windows x64

On Windows, `capture microphones` also reports `isDefault` for the console input and a `playback` hint. The helper matches the input and default output by device container and headset form factor. For a match, it [queries the communications mix format](https://learn.microsoft.com/en-us/windows/win32/coreaudio/communications-audio-format-capabilities) without starting a stream. `stereo` means at least two channels at 32 kHz or higher, `limited` means fewer channels or a lower rate, and `unknown` means the format query failed. `separate` means no match was established. The helper does not measure sound quality or identify the Bluetooth codec. A per-app output override or missing endpoint metadata can prevent detection.

To keep playback on the headphones, select a separate microphone in **Settings → Voice** and save. For a meeting that needs only computer audio, choose **Do not use microphone**. The helper never changes the selected input or Windows defaults. [Stereo with a headset microphone](https://support.microsoft.com/en-us/windows/hardware/bluetooth/configuring-bluetooth-le-audio-quality-settings-on-windows-11) requires compatible hardware and drivers.

A macOS host with LLVM MinGW can produce a Windows x64 binary for local verification:

```sh
mkdir -p native/bin/win
x86_64-w64-mingw32-clang++ -std=c++17 -O2 -static -municode native/capture/capture_win.cpp \
  -o native/bin/win/capture.exe -lmmdevapi -lole32 -luser32
```

PID `0` uses Windows process loopback across output endpoints and excludes the capture helper itself. When Windows cannot activate process loopback, PID `0` falls back to the default output endpoint. Selected PIDs capture process trees across endpoints and require Windows build 20348 or later. The helper opens one stream per selected tree, aligns samples by WASAPI timestamps, and mixes them into the system channel. When a selected ancestor already covers a selected descendant, both share that ancestor's stream. Microphone IDs are WASAPI capture endpoint IDs. Access is subject to desktop-app microphone privacy settings. The app list contains processes with visible top-level windows. A silent or idle output endpoint can produce no buffers during the probe. See [WASAPI application loopback](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/).
