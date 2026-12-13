# Resona

[Русский](README.ru.md) · [Download for Mac and Windows](https://github.com/davidyich/resona/releases) · [Installation](INSTALL.md) · [User guide](GUIDE.md)

Record meetings without a bot, save voice notes and dictate into other apps. Resona stores recordings in an encrypted library on your computer. It runs on Apple silicon Macs and Windows 11 x64.

## First recording

1. Allow microphone access for your voice and system audio for other participants. You can skip the sound check.
2. Choose a speech model. Resona downloads it only after confirmation. You can also do this later in **Settings → Voice**.
3. Choose **Meeting** or **Note** in the sidebar and click **Record**. You can name a meeting as you record. To transcribe a file, drop it onto the window.

On Windows, hold **Ctrl+Win** to dictate and release to finish, or press **Alt+D** to start hands-free and again to stop. On Mac, hold **Fn**, or press **Fn+Space** for hands-free dictation and **Fn** to finish. Configure the hold and hands-free shortcuts separately during setup or under **Settings → Access**. Click a dictation to copy the text.

**Settings → Voice → Model storage** can remove all downloaded models while keeping recordings and transcripts. Windows uninstallation removes models; updates keep them. On Mac, use **Remove Resona and models** there to move both to the trash. Moving only Resona.app to the trash in Finder leaves the models on disk.

## What leaves your device

Local recognition runs on your computer. If you select OpenAI transcription, it receives audio chunks. Optional AI analysis and chat send text to your chosen provider.

[GitHub sync](sync/README.md) is off by default. To share recordings between devices, connect a separate **private** repository in **Settings → Sync**. Audio transfer and automatic sync are separate options. No GitHub software is required for sync or updates.

[Release notes](https://github.com/davidyich/resona/releases) · [Build from source](BUILD.md) · [Signing](docs/signing.md) · [Proprietary license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
