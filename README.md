<p align="center">
  <img src="assets/icon.png" width="92" height="92" alt="">
</p>
<h1 align="center">Resona</h1>
<p align="center">
  <strong>Record meetings without a bot. Turn speech into searchable notes on your computer.</strong><br>
  Dictate into any text field, follow a project across meetings and sync your library through your own account.
</p>
<p align="center">
  <a href="README.ru.md"><img src="assets/read-in-russian.svg" height="32" alt="Читать на русском"></a>
</p>

<p align="center">
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-0.3.0-mac-arm64.dmg"><img src="assets/download-macos.png" width="230" alt="Download for macOS on Apple silicon"></a>
  &nbsp;
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-Setup-0.3.0-win-x64.exe"><img src="assets/download-windows.png" width="230" alt="Download for Windows x64"></a>
</p>
<p align="center">
  <a href="https://github.com/davidyich/resona/releases/tag/rust-v0.3.0"><b>Resona 0.3.0</b></a> ·
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-0.3.0-mac-arm64.zip">macOS ZIP</a> ·
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-0.3.0-win-x64.zip">Portable Windows ZIP</a> ·
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/SHA256SUMS.txt">SHA-256</a>
</p>
<p align="center">
  <a href="INSTALL.md">Install or update</a> ·
  <a href="GUIDE.md">User guide</a> ·
  <a href="releases/v0.3.0.md#english">Release notes</a> ·
  <a href="#electron-archive">Electron archive</a> ·
  <a href="#documentation">All documentation</a>
</p>

**macOS 13+ on Apple silicon** · The app is self-signed and hasn’t been notarized by Apple. [Opening Resona for the first time](INSTALL.md#gatekeeper).

**Windows 11 x64** · The packages are unsigned. Local transcription requires the [Visual C++ runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170).

**Already using Resona 0.2.5?** Click the version in the sidebar and choose **Download**. [How to switch to Rust and import your library](INSTALL.md#moving-from-electron).

<!-- latest-release -->
## Latest changes · 0.3.0

- **Resona now runs on Rust and GPUI** on Windows and Apple silicon Macs. The [last Electron release](https://github.com/davidyich/resona/releases/tag/v0.2.5) is still available.
- **Bring your 0.2.5 library with you.** Resona can import a copy, including local audio, attachments and sync history. The original stays intact. Password-protected libraries work too. Reconnect sync and re-enter your API keys in the new app.
- **Spaces** let you group tasks and calendar events by project or keep work and home separate. Choose All to see them together.
- **Ask the assistant to create several tasks at once.** It uses the current space and saves them without asking you to confirm each one. Open the tasks from chat.

[All changes and downloads](https://github.com/davidyich/resona/releases/tag/rust-v0.3.0)
<!-- end-latest-release -->

## Working with meetings

1. **Capture the conversation.** Select **Meeting**, choose a microphone and record the whole computer or just the apps you need. For a voice memo, select **Note**. You can also drop an audio or video file into the library.
2. **Find a decision.** Search for a phrase, open the transcript and click a timestamp to hear the original. Correct names in the transcript or add them to your dictionary for next time.
3. **Connect the follow-up.** Type `@` in your notes to mention a person or project. Open the graph to see who is involved, or follow a card back to the meeting where it came up. Track tasks on the board.
4. **Review the week.** The calendar keeps recordings and summaries together. With an AI provider connected, ask the assistant what changed or save a recipe to draft the same report each week.

## Dictation shortcuts

Place the cursor in a text field in another app. Resona saves a copy in **Dictations**. Change either shortcut in **Settings → System**.

| | Windows | macOS |
| --- | --- | --- |
| Hold to talk | <kbd>Ctrl</kbd> + <kbd>Win</kbd> | <kbd>Fn</kbd> |
| Start hands-free | <kbd>Alt</kbd> + <kbd>D</kbd> | <kbd>Fn</kbd> + <kbd>Space</kbd> |
| Stop hands-free | <kbd>Alt</kbd> + <kbd>D</kbd> | <kbd>Fn</kbd> |

## Where your data goes

**Local by default.** Choose a speech model in **Settings → Voice** and confirm the download. Local recognition works offline. New libraries start unencrypted. Anyone with access to the folder can read its contents, including saved credentials. Enable encryption in **Settings → Data** and save the password.

**Optional sync.** Connect a [private GitHub repository](sync/README.md) or [your own Cloudflare Worker and R2 bucket](sync/cloudflare-worker/README.md). Use one connection per library. You decide whether to include audio. Attached files stay on the device where you added them.

**Optional cloud services.** OpenAI transcription sends audio to OpenAI. AI chat, summaries and dictation cleanup send relevant text to the provider you choose.

## Local transcription performance

These measurements come from the earlier Electron release. Processing times in 0.3.0 may differ.

Recognition time and word error rate (WER) on an Apple M5 with Metal. Each sample contains 100 clips of read speech. Lower WER means fewer errors.

| Model | English · 16 min 34 s | Russian · 20 min 8 s |
| --- | ---: | ---: |
| GigaAM v4 | 9.02 s · 5.74% | 10.41 s · 3.68% |
| Whisper Large v3 Turbo | 90.38 s · 5.42% | 109.63 s · 3.78% |
| Whisper Large v3 | 194.26 s · 5.19% | 238.54 s · 3.58% |

These times exclude conversion, model loading and speaker separation. Meeting audio and different hardware will give different results. [All six models and methodology](docs/speech-benchmarks.md).

## Electron archive

The last Electron build is [Resona 0.2.5](https://github.com/davidyich/resona/releases/tag/v0.2.5). Its [source](https://github.com/davidyich/resona/tree/v0.2.5), installers and checksums remain available. The screenshots below show that version. See [moving to Rust](INSTALL.md#moving-from-electron) to import your library.

<p align="center">
  <a href="assets/preview-library-en.png"><img src="assets/preview-library-en.png" width="49%" alt="Resona 0.2.5 with the weekly calendar, recording library, compact recorder and choice of transcription models"></a>
  <a href="assets/preview-objects-en.png"><img src="assets/preview-objects-en.png" width="49%" alt="The Summer exhibition project in the object graph, with linked people, a checklist in the block editor and library search results"></a>
</p>

## Documentation

| Topic | English | Русский |
| --- | --- | --- |
| Install and update | [English](INSTALL.md) | [Русский](INSTALL.ru.md) |
| User guide | [English](GUIDE.md) | [Русский](GUIDE.ru.md) |
| GitHub sync | [English](sync/README.md) | [Русский](sync/README.ru.md) |
| Cloudflare Worker and R2 | [English](sync/cloudflare-worker/README.md) | [Русский](sync/cloudflare-worker/README.ru.md) |
| Speech benchmarks | [English](docs/speech-benchmarks.md) | [Русский](docs/speech-benchmarks.ru.md) |
| Build from source | [English](BUILD.md) | [Русский](BUILD.ru.md) |
| Audio capture | [English](native/capture/README.md) | [Русский](native/capture/README.ru.md) |
| Third-party notices | [English](THIRD_PARTY_NOTICES.md) | [Русский](THIRD_PARTY_NOTICES.ru.md) |
| Release notes · 0.3.0 | [English](releases/v0.3.0.md#english) | [Русский](releases/v0.3.0.md#русский) |

Resona is available under the [MIT License](LICENSE). · [All releases](https://github.com/davidyich/resona/releases)
