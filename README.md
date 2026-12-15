# Resona

[Русский](README.ru.md) · [Installation](INSTALL.md) · [User guide](GUIDE.md)

Record meetings without a bot, save voice notes and dictate into other apps. Resona stores recordings on your computer and can transcribe speech locally.

## Download

[<img src="assets/download-macos.png" alt="Download for macOS, Apple silicon" width="230" height="52">](https://github.com/davidyich/resona/releases/download/v0.1.21/Resona-0.1.21-mac-arm64.dmg)
[<img src="assets/download-windows.png" alt="Download for Windows x64" width="230" height="52">](https://github.com/davidyich/resona/releases/download/v0.1.21/Resona-Setup-0.1.21-win-x64.exe)

**Version 0.1.21** — macOS 13 or later on Apple silicon, or Windows 11 x64. Windows local recognition also requires the [Microsoft Visual C++ Redistributable x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170).

[macOS ZIP](https://github.com/davidyich/resona/releases/download/v0.1.21/Resona-0.1.21-mac-arm64.zip) · [Windows portable ZIP](https://github.com/davidyich/resona/releases/download/v0.1.21/Resona-0.1.21-win-x64.zip) · [SHA-256 checksums](https://github.com/davidyich/resona/releases/download/v0.1.21/SHA256SUMS.txt) · [Release notes](https://github.com/davidyich/resona/releases/tag/v0.1.21) · [All releases](https://github.com/davidyich/resona/releases)

The Mac app is self-signed and has not been notarized by Apple. [How to open Resona with Gatekeeper](INSTALL.md#gatekeeper). [Windows packages](INSTALL.md#windows-x64) are unsigned.

## What you can do

- Record your microphone and system audio for meetings, or make a voice note. Import audio and video files for transcription.
- Transcribe on your computer with local speech models, edit transcripts and search your library. Models are downloaded only after confirmation.
- Dictate into other apps with configurable hold and hands-free shortcuts. Keep a custom dictionary for names and terms, and optionally use AI to clean up dictation.
- Review suggested tasks and objects in a meeting, move cards across the task board and open daily or weekly summaries from the calendar or your recordings.

## Get started

1. Install Resona and allow microphone access for your voice and system audio access for other participants. The audio check is optional.
2. Choose a speech model and confirm its download, or skip this step and configure it later in **Settings → Voice**.
3. Choose **Meeting** or **Note** and click **Record**. You can also drop a file onto the window to import it.

On Windows, hold **Ctrl+Win** to dictate or press **Alt+D** to start and stop hands-free. On Mac, hold **Fn**, or press **Fn+Space** to start hands-free and **Fn** to finish. Both shortcuts can be changed in **Settings → System**. See the [user guide](GUIDE.md) for more.

## Privacy and sync

New libraries start without encryption. Anyone who can read the library folder can access your recordings, settings and saved credentials. Use **Settings → Data → Encrypt** to protect existing and new data. Save the generated password in a password manager. Protected libraries from 0.1.16 keep their protection.

Local speech recognition processes audio on your computer. If you choose OpenAI transcription, audio chunks are sent to OpenAI. Optional AI dictation cleanup, analysis, chat and summaries send relevant text to your selected provider.

[GitHub sync](sync/README.md) is optional. Connect a private repository under **Settings → Data → GitHub**. New connections sync every two minutes by default. You can change the interval, turn it off or include audio. Git and GitHub CLI are optional.

## More

[Installation](INSTALL.md) · [User guide](GUIDE.md) · [Build from source](BUILD.md) · [Signing](docs/signing.md)

Resona is available under the [MIT License](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md) for the licenses of dependencies, fonts and models.
