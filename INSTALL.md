# Install Resona 0.1.16

[Русский](INSTALL.ru.md) · [Guide](GUIDE.md) · [Руководство](GUIDE.ru.md)

Resona runs on Windows 11 x64 and Apple Silicon Macs with macOS 13 or later. Recordings and local speech models stay on your computer unless you enable a cloud feature or GitHub sync.

## Contents

- [Download and build origin](#download-and-build-origin)
- [Windows x64](#windows-x64)
- [Apple Silicon Mac](#apple-silicon-mac)
- [First launch](#first-launch)
- [Speech models](#speech-models)
- [Optional GitHub sync](#optional-github-sync)
- [Updates](#updates)
- [Remove models or uninstall](#remove-models-or-uninstall)
- [If something does not work](#if-something-does-not-work)

## Download and build origin

Open the public [Resona releases](https://github.com/davidyich/resona/releases) page and expand **Assets** for version **0.1.16**. Downloading, installing, and checking for updates do not require a GitHub account, a token, Git, or GitHub CLI. Use the **Source code** archives to build the application yourself.

Choose the package for your computer.

| Computer                      | Package                           |
| ----------------------------- | --------------------------------- |
| Windows x64, installer        | `Resona-Setup-0.1.16-win-x64.exe` |
| Windows x64, portable copy    | `Resona-0.1.16-win-x64.zip`       |
| Apple Silicon Mac, disk image | `Resona-0.1.16-mac-arm64.dmg`     |
| Apple Silicon Mac, archive    | `Resona-0.1.16-mac-arm64.zip`     |

Use the release's [GitHub attestations](https://github.com/davidyich/resona/attestations) to check the build origin of a package. They identify the workflow that built the package. Publisher certificates are separate.

Resona is not yet signed by a trusted publisher. Windows may show an unknown-publisher notice. Mac builds use a local ad hoc signature and are not notarized by Apple. Follow the platform steps below for the package you downloaded from the release page.

## Windows x64

1. Use **Windows 11 x64**. Install [Microsoft Visual C++ Redistributable x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) if it is not already installed. Local speech recognition needs this runtime.
2. Open the **EXE installer** and follow its instructions. If SmartScreen offers **More info → Run anyway**, confirm only for the package you downloaded from the Resona release page.
3. For a **portable copy**, use **Extract all** in File Explorer, then open **Resona → Resona.exe**. Keep the resources folder and DLL files beside the application. Do not run it directly from the ZIP archive.
4. Open Resona and optionally use **Settings → Access → Check audio**. Play some audio and speak. If both sources work, no Windows settings need changing.
5. If the microphone is unavailable, use **Microphone access** in Resona or open **Windows Settings → Privacy & security → Microphone**. Enable microphone access and **Let desktop apps access your microphone**. Windows shares this permission across desktop apps; Resona may not have a separate switch or list entry. System audio uses **WASAPI** and needs no screen-recording permission. If the test detects silence, play music or a video; if the system source is unavailable, check the selected Windows output device in **Sound settings**. To test an individual app, select it on the recording bar and make a short recording.

By default, hold **Ctrl + Win** to dictate and release either required modifier to finish. For hands-free dictation, press and release **Alt + D**, then press it again to stop. Configure both shortcuts separately on the first-run access screen or later in **Settings → Access**. Shortcuts cannot overlap with each other or meeting actions. Browsers normally use Alt + D for the address bar; choose another hands-free shortcut if needed. Older Windows defaults, Alt + D and F8, migrate to this pair; other saved shortcuts are preserved. A shortcut explicitly selected in the new two-shortcut setup is kept on later starts.

Windows can restrict text insertion into applications running as administrator. If dictation finishes but text does not appear, open **Dictations** and copy the result.

## Apple Silicon Mac

1. Use a Mac with an **M-series processor** and **macOS 13 or later**. Open the **DMG**, drag **Resona.app** onto **Applications**, eject the image, and open Resona from Applications. A ZIP archive is also available. If you started a copy from Downloads, use **Move** when Resona offers to move it to Applications.
2. If macOS blocks the first launch, try opening Resona once, then open **System Settings → Privacy & Security** and use **Open Anyway** for this copy. The package is not yet notarized by Apple.
3. On the first-run screen or in **Settings → Access**, grant **Microphone** access for your voice, **Accessibility** for dictation and text insertion, and **Screen & System Audio Recording** for other participants' audio. Older macOS versions may call the last setting **Screen Recording**. Resona records audio, not video. Grant **Input Monitoring** if the access guide asks for it.
4. Return to Resona and check the status. Restart the application if macOS asks you to do so.
5. In macOS **Keyboard** settings, set **Press fn key to** or the Globe-key action to **Do Nothing**. By default, hold **Fn** while speaking and release it to finish dictation. For hands-free dictation, press **Fn + Space**, release both keys, and press **Fn** again to finish. Pressing **Fn + Space** again also stops hands-free dictation. Configure hold and hands-free shortcuts separately during setup or in **Settings → Access**.

If a permission is enabled in macOS but Resona cannot use it, open **Settings → Access → Access help** and choose the affected permission. Use **Already enabled but still unavailable → Reset and request**. This resets only Resona's permission for that category. Grant access to the copy in Applications, add it with **+** if that option is available, and restart through the guide if needed.

## First launch

Resona starts in Russian on a Russian-language system and in English elsewhere. The default appearance uses a high-contrast palette, a blue accent and no transparency. Change the theme, accent, transparency or language under **Settings → Appearance**. Speech language is a separate setting.

Choose a language in the upper-right corner and select **Set up**. **Skip setup** opens the library without downloading models. You can complete permissions and model setup later in Settings. GitHub sync is not part of the first-run flow.

On the access screen, configure hold and hands-free dictation shortcuts separately before continuing. The audio test is optional. Play some audio, select **Check audio**, and speak for a few seconds. The test checks the microphone and system source without saving audio. **Allowed** confirms a system permission, **Silent** means data is arriving without a noticeable signal, and **Audio detected** confirms a signal. It does not distinguish speech from noise. The dictation status confirms that the keyboard listener is working.

On a Mac, opening the library may trigger a Keychain prompt. Resona uses system protection for the key that encrypts your local library. macOS checks the password. If you declined access, you can still check permissions and audio. Select **Open library** to request access again. Recording and dictation become available after the library opens.

## Speech models

On **Speech models**, choose the features and dictation model you want, then select **Download** or **Skip**. The download control shows progress and transfer speed; its **×** button cancels the current download. Models download one at a time. Canceling removes the unfinished file and keeps models that have already finished.

Models already installed by Resona are not downloaded again. **Already on disk** means the file is available; it does not enable automatic transcription by itself. Automatic transcription of meetings and notes starts off in a new library. Turn it on and confirm your choice if you want Resona to use Whisper automatically.

You can manage these options later in **Settings → Voice**.

| Feature                       | Model               | Approximate download |
| ----------------------------- | ------------------- | -------------------- |
| Meetings and voice notes      | Whisper Large v3 Q8 | 1.67 GB              |
| Multilingual dictation        | Parakeet Ultra      | 740 MB               |
| Russian and English dictation | GigaAM v4           | 255 MB               |
| Russian dictation             | GigaAM v3           | 274 MB               |
| Skip silence                  | Silero VAD          | 1.24 MB              |
| Separate speakers             | Sortformer          | 139 MB               |

Choose a microphone in **Settings → Voice**. For Russian speech with English words, start with automatic language detection. **Test** beside a model runs a built-in synthetic sample and shows the recognized text. Local models do not need API keys. The OpenAI API test sends its sample to OpenAI.

You can record without a speech model and transcribe the recording later. Removing a model through its trash button requires confirmation and leaves recordings and transcripts intact. For cloud transcription, select **OpenAI API**, enter an API key, and save. AI analysis and chat have their own options in **Settings → AI**. See the [Guide](GUIDE.md) for recording, dictation, search, and AI features.

## Optional GitHub sync

Resona works without sync. To connect it later, open **Settings → Sync → GitHub**. You do not need to install Git or GitHub CLI. Sync uses a token for your private archive, separate from the public download and update channel.

1. Create **one separate private repository** for your Resona archive. The help button beside Repository opens GitHub's repository-creation page. Select **Private** and leave the repository empty for a new archive.
2. Create a **fine-grained personal access token**. Under **Repository access**, choose **Only select repositories** and select only this private archive. Under **Repository permissions**, set **Contents → Read and write**. **Metadata → Read-only** is added automatically. Leave other permissions off. Copy the generated token into Resona's **Token** field.
3. For an empty repository, choose **New archive**. Enter the repository URL or `owner/repo`. Keep **Archive encryption** enabled. Resona generates a key; use **Copy key** and save it in your password manager. The key stays outside GitHub and is needed on your other computers.
4. Choose whether to **Include audio** and enable **Auto-sync every 2 minutes**. **Test connection** checks access without uploading recordings. Select **Connect and sync** to save the connection and transfer the archive.
5. On another computer, open the same settings, choose **Existing archive**, and enter the same repository, a token for it, and the same encryption key. If the archive includes audio, enable **Include audio** there too.

Speech models and provider API keys are set up separately on each computer. If you turn off archive encryption before the first sync, anyone with access to the repository can read the stored recordings. Disconnecting removes the archive token and key from this device while keeping recordings on the computer and in GitHub.

## Updates

Click **?** in the bottom right and select **Check for updates**, or use **Check for updates** from the Resona tray or menu-bar icon. Resona checks the public [release channel](https://github.com/davidyich/resona/releases), including prereleases, only when you request it. No token or GitHub CLI is needed.

Select **Download**. Resona checks the package size and SHA-256 against the GitHub release information, then checks the downloaded file again before opening it. Finish any recording and wait for processing to complete. Resona closes when it opens the update package.

- On a **Mac**, select **Open disk image**, drag Resona to Applications, and confirm replacement.
- On **Windows**, select **Run installer** and follow the instructions. For a portable copy, select **Open archive**, extract the complete folder into a new location, and open Resona.exe.

You can also download the new package directly from Releases. Your library and local models are stored separately from the application and remain available after replacement.

## Remove models or uninstall

In **Settings → Voice → Model storage**, **Remove all** moves downloaded models to the trash. Recordings, transcripts and settings stay. Finish recording, processing, downloads and sync first. Models can be downloaded again.

For a Windows EXE installation, uninstall Resona through **Windows Settings → Apps → Installed apps**. The uninstaller removes the current user's downloaded models and keeps the library and settings. Updating or replacing the application preserves models. For a portable ZIP copy, use **Remove all** before deleting the extracted app folder.

On Mac, **Settings → Voice → Remove Resona and models** is available for the installed `/Applications/Resona.app`. After confirmation, it moves the app and downloaded models to the trash and closes Resona. The library stays. Moving Resona.app to the trash in Finder while Resona is closed removes only the application; models remain in the user profile. To remove them too, use Resona's action before deleting the app. Empty the trash to reclaim disk space.

## If something does not work

- For missing microphone or system audio, open **Settings → Access**, check permissions, and repeat the audio test while sound is playing.
- For dictation, check the selected model and shortcut in **Settings → Voice** and **Settings → Access**. **Dictations → Dictate here** tests recognition without relying on the global shortcut.
- If a model download fails, retry it from **Settings → Voice**. The unfinished download is removed; completed models remain installed.
- For a sync error, open **Settings → Sync → GitHub**, check the repository, token, and archive key, then select **Test connection**.

Continue with the [Guide](GUIDE.md) or [Руководство](GUIDE.ru.md) for everyday use.
