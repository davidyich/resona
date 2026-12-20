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
  <a href="https://github.com/davidyich/resona/releases/download/v0.2.5/Resona-0.2.5-mac-arm64.dmg"><img src="assets/download-macos.png" width="230" alt="Download for macOS on Apple silicon"></a>
  &nbsp;
  <a href="https://github.com/davidyich/resona/releases/download/v0.2.5/Resona-Setup-0.2.5-win-x64.exe"><img src="assets/download-windows.png" width="230" alt="Download for Windows x64"></a>
</p>
<p align="center">
  <a href="https://github.com/davidyich/resona/releases/tag/v0.2.5"><b>Resona 0.2.5</b></a> ·
  <a href="https://github.com/davidyich/resona/releases/download/v0.2.5/Resona-0.2.5-mac-arm64.zip">macOS ZIP</a> ·
  <a href="https://github.com/davidyich/resona/releases/download/v0.2.5/Resona-0.2.5-win-x64.zip">Portable Windows ZIP</a> ·
  <a href="https://github.com/davidyich/resona/releases/download/v0.2.5/SHA256SUMS.txt">SHA-256</a>
</p>
<p align="center">
  <a href="INSTALL.md">Install or update</a> ·
  <a href="GUIDE.md">User guide</a> ·
  <a href="releases/v0.2.5.md#english">Release notes</a> ·
  <a href="#documentation">All documentation</a>
</p>

**macOS 13+ on Apple silicon** · The app is self-signed and hasn’t been notarized by Apple. [Opening Resona for the first time](INSTALL.md#gatekeeper).

**Windows 11 x64** · The packages are unsigned. Local transcription requires the [Visual C++ runtime](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170).

![The Summer exhibition project and its people, tasks and related projects in the object graph](assets/graph-en.png)

<!-- latest-release -->
## Latest changes · 0.2.5

- **Drag a line between two cards** to link them. Drop it on an empty spot to create a linked object. To remove a link, select the line and press Delete.
- **Type @** in a meeting note to link to a person, project or another note. In an object’s description, mentioning another object links both cards. Remove the link from either card and the name stays in the text.
- Edit **notes and Markdown files** with the formatting in view. Move blocks, insert tables and take notes while recording.

[All changes and downloads](https://github.com/davidyich/resona/releases/latest)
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

Recognition time and word error rate (WER) on an Apple M5 with Metal. Each sample contains 100 clips of read speech. Lower WER means fewer errors.

| Model | English · 16 min 34 s | Russian · 20 min 8 s |
| --- | ---: | ---: |
| GigaAM v4 | 9.02 s · 5.74% | 10.41 s · 3.68% |
| Whisper Large v3 Turbo | 90.38 s · 5.42% | 109.63 s · 3.78% |
| Whisper Large v3 | 194.26 s · 5.19% | 238.54 s · 3.58% |

These times exclude conversion, model loading and speaker separation. Meeting audio and different hardware will give different results. [All six models and methodology](docs/speech-benchmarks.md).

## Roadmap

We plan to make it easier to work with linked objects, improve library sync and rewrite Resona in Rust. This release runs on Electron.

## Documentation

| Topic | English | Русский |
| --- | --- | --- |
| Install and update | [English](INSTALL.md) | [Русский](INSTALL.ru.md) |
| User guide | [English](GUIDE.md) | [Русский](GUIDE.ru.md) |
| GitHub sync | [English](sync/README.md) | [Русский](sync/README.ru.md) |
| Cloudflare Worker and R2 | [English](sync/cloudflare-worker/README.md) | [Русский](sync/cloudflare-worker/README.ru.md) |
| Speech benchmarks | [English](docs/speech-benchmarks.md) | [Русский](docs/speech-benchmarks.ru.md) |
| Build from source | [English](BUILD.md) | [Русский](BUILD.ru.md) |
| Package signing | [English](docs/signing.md) | [Русский](docs/signing.ru.md) |
| Local macOS signing | [English](docs/local-signing.md) | [Русский](docs/local-signing.ru.md) |
| Windows signing | [English](docs/windows-signing.md) | [Русский](docs/windows-signing.ru.md) |
| Audio engine | [English](native/audio/README.md) | [Русский](native/audio/README.ru.md) |
| Audio capture | [English](native/capture/README.md) | [Русский](native/capture/README.ru.md) |
| Third-party notices | [English](THIRD_PARTY_NOTICES.md) | [Русский](THIRD_PARTY_NOTICES.ru.md) |
| Release notes · 0.2.5 | [English](releases/v0.2.5.md#english) | [Русский](releases/v0.2.5.md#русский) |

Resona is available under the [MIT License](LICENSE). · [All releases](https://github.com/davidyich/resona/releases)
