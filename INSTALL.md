# Install Resona 0.1.19

[Русский](INSTALL.ru.md) · [Guide](GUIDE.md) · [Руководство](GUIDE.ru.md)

Resona runs on Windows 11 x64 and Apple Silicon Macs with macOS 13 or later. Recordings and local speech models stay on your computer unless you enable a cloud feature or GitHub sync.

## Contents

- [Download and build origin](#download-and-build-origin)
- [Windows x64](#windows-x64)
- [Apple Silicon Mac](#apple-silicon-mac)
  - [Gatekeeper](#gatekeeper)
- [First launch](#first-launch)
- [Speech models](#speech-models)
- [Optional GitHub sync](#optional-github-sync)
- [Updates](#updates)
- [Remove models or uninstall](#remove-models-or-uninstall)
- [If something does not work](#if-something-does-not-work)

## Download and build origin

Open the public [Resona releases](https://github.com/davidyich/resona/releases) page and expand **Assets** for version **0.1.19**. Downloading, installing, and checking for updates do not require a GitHub account, a token, Git, or GitHub CLI. Use the **Source code** archives to build the application yourself.

Choose the package for your computer.

| Computer                      | Package                           |
| ----------------------------- | --------------------------------- |
| Windows x64, installer        | `Resona-Setup-0.1.19-win-x64.exe` |
| Windows x64, portable copy    | `Resona-0.1.19-win-x64.zip`       |
| Apple Silicon Mac, disk image | `Resona-0.1.19-mac-arm64.dmg`     |
| Apple Silicon Mac, archive    | `Resona-0.1.19-mac-arm64.zip`     |

Use the release's [GitHub attestations](https://github.com/davidyich/resona/attestations) to check the build origin of a package. They identify the workflow that built the package. Publisher certificates are separate.

Resona is not yet signed by a trusted publisher. Windows may show an unknown-publisher notice. Mac builds use a local signature and are not notarized by Apple. Follow the platform steps below for the package you downloaded from the release page.

## Windows x64

1. Use **Windows 11 x64**. Install [Microsoft Visual C++ Redistributable x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) if it is not already installed. Local speech recognition needs this runtime.
2. Open the **EXE installer** and follow its instructions. If SmartScreen offers **More info → Run anyway**, confirm only for the package you downloaded from the Resona release page.
3. For a **portable copy**, use **Extract all** in File Explorer, then open **Resona → Resona.exe**. Keep the resources folder and DLL files beside the application. Do not run it directly from the ZIP archive.
4. Open Resona and optionally use **Settings → Shortcuts & access → Check audio**. Play some audio and speak. If both sources work, no Windows settings need changing.
5. If the microphone is unavailable, use **Microphone access** in Resona or open **Windows Settings → Privacy & security → Microphone**. Enable microphone access and **Let desktop apps access your microphone**. Windows shares this permission across desktop apps; Resona may not have a separate switch or list entry. System audio uses **WASAPI** and needs no screen-recording permission. If the test detects silence, play music or a video; if the system source is unavailable, check the selected Windows output device in **Sound settings**. To test an individual app, select it on the recording bar and make a short recording.

By default, hold **Ctrl + Win** to dictate and release either required modifier to finish. For hands-free dictation, press and release **Alt + D**, then press it again to stop. Configure both shortcuts separately on the first-run access screen or later in **Settings → Shortcuts & access**. Shortcuts cannot overlap with each other or meeting actions. Browsers normally use Alt + D for the address bar; choose another hands-free shortcut if needed. Older Windows defaults, Alt + D and F8, migrate to this pair; other saved shortcuts are preserved. A shortcut explicitly selected in the new two-shortcut setup is kept on later starts.

Windows can restrict text insertion into applications running as administrator. If dictation finishes but text does not appear, open **Dictations** and copy the result.

## Apple Silicon Mac

Use a Mac with an **M-series processor** and **macOS 13 or later**. Open the **DMG**, drag **Resona.app** onto **Applications**, eject the image, and open Resona from Applications. A ZIP archive is also available. If you started a copy from Downloads, use **Move** when Resona offers to move it to Applications.

### Gatekeeper

If Resona opens, continue to permissions below. Version 0.1.19 uses a persistent self-signed certificate. Apple has not notarized the app, so macOS may say it cannot verify Resona when you first open it.

1. Make sure the package came from the [0.1.19 release](https://github.com/davidyich/resona/releases/tag/v0.1.19). In the warning that Apple cannot verify the app, click **Done**.
2. Open **Apple menu → System Settings → Privacy & Security**. Scroll down to **Security** and find the message about **Resona** being blocked.
3. Click **Open Anyway**. Use Touch ID or your Mac password if prompted. When the warning appears again, click **Open**.
4. If the button is missing, try opening **Resona** from **Applications** again and return to this settings pane right away.

The exception applies only to Resona. You can leave Gatekeeper enabled and do not need to install a certificate. If macOS says the app is damaged or will harm your computer, stop and see [Apple’s instructions](https://support.apple.com/en-us/102445).

### Permissions and dictation

1. On the first-run screen or in **Settings → Shortcuts & access**, grant **Microphone** access for your voice, device control for dictation and text insertion, and **Screen & System Audio Recording** for other participants' audio. Older macOS versions may call the last setting **Screen Recording**. Resona records audio, not video. Grant **Input Monitoring** if the access guide asks for it.
2. Return to Resona and check the status. Restart the application if macOS asks you to do so.
3. In macOS **Keyboard** settings, set **Press fn key to** or the Globe-key action to **Do Nothing**. By default, hold **Fn** while speaking and release it to finish dictation. For hands-free dictation, press **Fn + Space**, release both keys, and press **Fn** again to finish. Pressing **Fn + Space** again also stops hands-free dictation. Configure hold and hands-free shortcuts separately during setup or in **Settings → Shortcuts & access**.

In macOS 27.0–27.2, the dictation permission is called **Device Control and Data Access**. Earlier versions call it **Accessibility**. In **Settings → Shortcuts & access**, the **Dictation in any app** switch takes effect immediately. **Working** means the shortcut listener is active.

Use the copy in **Applications** and eject the installer disk. Using the same signing identity across updates helps macOS recognize the app and retain its permissions. When you switch from an ad hoc build or another signature, macOS may keep the switch on for the older app signature. If the switch is on but Resona still lacks access, click **Already enabled in macOS?** beside the affected permission, then **Reset and request**. Resona checks again and resets only its own permission for that section if access is still denied. Allow the copy in Applications, then return to Resona for an automatic check. Restart if macOS asks.

## First launch

Resona starts in Russian on a Russian-language system and in English elsewhere. By default, the theme follows the system, the accent is blue and transparency is off. Change the theme, accent, transparency or language under **Settings → Appearance**. Speech language is a separate setting. **Translucency** also applies to the compact recorder, dictation indicator and pop-ups. Background blur depends on system support and transparency settings. On Mac, the Dock icon follows the selected theme.

Choose a language in the upper-right corner and select **Set up**. **Skip setup** opens the library without downloading models. You can complete permissions and model setup later in Settings. GitHub sync is not part of the first-run flow.

In Windows setup, keep **System default** or choose a specific microphone before testing audio. Updates and installing over the app preserve setup. The Windows uninstaller and **Remove Resona and models** on Mac reset setup for the next install. Moving just the app to the Trash can leave setup data in place.

On the access screen, configure hold and hands-free dictation shortcuts separately before continuing. The audio test is optional. Play some audio, select **Check audio**, and speak for a few seconds. The test checks the microphone and system source without saving audio. **Allowed** confirms a system permission, **Silent** means data is arriving without a noticeable signal, and **Audio detected** confirms a signal. It does not distinguish speech from noise. The dictation status confirms that the keyboard listener is working.

A clean installation on Mac or Windows starts with an unencrypted local library. Resona uses ordinary JSON and FLAC files, without `master.key` or a request to the system keychain. Anyone who can read the library folder can read recordings, settings, saved API keys, GitHub token and archive password, sync state and audio.

To protect the library, open **Settings → Data → Encryption → Encrypt**. Resona generates a random encryption password and encrypts existing and new data, including recordings, settings and entered API keys, GitHub token and archive password, sync state and audio. It protects the password with Mac Keychain or Windows DPAPI. If needed, macOS asks for your account password. Resona never sees it. Your library normally opens automatically. Allow enough free disk space for another copy of the library during the change. Resona protects its generated Markdown files automatically. Files you added yourself remain unchanged.

After encryption is enabled, use **Copy password** in **Settings → Data** and save it in a password manager. The button remains available in settings. The clipboard copy is cleared after one minute if it has not changed. If system protection is unavailable, for example on a new device, choose **Use saved password** on the lock screen and paste the saved password. Then open **Settings → Data → Save on device**. If you lose both the saved password and access to system protection, Resona cannot recover your data.

Turning off local encryption decrypts the library and removes its local key. If an encrypted GitHub archive is connected, its password remains available on this device. A new encrypted archive and a protected library use the same generated password. Each protection can be enabled separately. Keep the original password of an older archive. Protected libraries from 0.1.16 stay protected. Resona 0.1.16 cannot read an unencrypted 0.1.17 library.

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
| Detect speaker changes        | Sortformer          | 139 MB               |

Choose a microphone in **Settings → Voice**. For Russian speech with English words, start with automatic language detection. **Test** beside a model runs a built-in synthetic sample and shows the recognized text. Local models do not need API keys. The OpenAI API test sends its sample to OpenAI.

You can record without a speech model and transcribe the recording later. Removing a model through its trash button requires confirmation and leaves recordings and transcripts intact. For cloud transcription, select **OpenAI API**, enter an API key, and save. AI analysis and chat have their own options in **Settings → AI**. See the [Guide](GUIDE.md) for recording, dictation, search, and AI features.

In **Settings → AI → Dictation cleanup**, enable **Polish dictation with AI** to correct punctuation and small recognition errors. Cleanup is off by default. Choose a provider and a fast model, enter your API key and click **Test** to measure response time on a sample phrase. Save the settings to use it for dictation.

Only the dictated text goes to the provider. The original stays in **Dictations**. Resona waits up to one second and inserts the uncorrected text if the response is slow, fails or does not pass validation. Dictations longer than 2,000 characters or 300 words skip cleanup. Provider charges apply.

## Optional GitHub sync

Resona works without sync. To connect it later, open **Settings → Data → GitHub sync**. You do not need to install Git or GitHub CLI. Sync uses a token for your private archive, separate from the public download and update channel.

1. Create **one separate private repository** for your Resona archive. The help button beside Repository opens GitHub's repository-creation page. Select **Private** and leave the repository empty for a new archive.
2. Create a **fine-grained personal access token**. Under **Repository access**, choose **Only select repositories** and select only this private archive. Under **Repository permissions**, set **Contents → Read and write**. **Metadata → Read-only** is added automatically. Leave other permissions off. Copy the generated token into Resona's **Token** field.
3. Choose **New archive** for an empty repository. Enter its URL or `owner/repo` and paste the token. In **Encryption**, protection for **GitHub archive** is on by default. If your library is encrypted, a new encrypted archive automatically uses its password. Otherwise click **Create password**, then **Copy archive password**. Save the password in your password manager. Resona clears an unchanged clipboard after one minute.
4. **Auto-sync** defaults to every two minutes for a new connection. Select 5 or 10 minutes, daily or off if you prefer. Choose **Include audio** separately. **Test connection** checks access without uploading recordings. Select **Connect and sync** to save the connection and transfer the archive.
5. On another computer, open the same settings, choose **Existing archive**, and enter the same repository, a token for it, and the same encryption key. If the archive includes audio, enable **Include audio** there too.

Speech models and provider API keys are set up separately on each computer. If you turn off archive encryption before the first sync, anyone with access to the repository can read the stored recordings. Disconnecting removes the archive token and key from this device while keeping recordings on the computer and in GitHub.

## Updates

Click **?** in the bottom right and select **Check for updates**, or use **Check for updates** from the Resona tray or menu-bar icon. Resona checks the public [release channel](https://github.com/davidyich/resona/releases), including prereleases, only when you request it. No token or GitHub CLI is needed.

The update window shows changes in the interface language. Select **Download**. Resona verifies the size and SHA-256 twice, on download and before opening. Save your changes and wait for recording, processing and sync to finish.

- On a Mac, **Update and restart** requires two notarized versions from the same Developer ID publisher and write access to the app and its folder. Resona verifies the new signature and version before handing off to the native updater. For builds without a notarized Developer ID signature, including ad hoc and self-signed builds, select **Open disk image**, drag Resona to Applications, confirm replacement, eject the image and reopen Resona from Applications.
- On **Windows**, select **Run installer** and follow the instructions. For a portable copy, select **Open archive**, extract the complete folder into a new location, and open Resona.exe.

You can also download the new package directly from Releases. Your library and local models are stored separately from the application and remain available after replacement.

## Remove models or uninstall

In **Settings → Voice → Model storage**, **Remove all** moves downloaded models to the trash. Recordings, transcripts and settings stay. Finish recording, processing, downloads and sync first. Models can be downloaded again.

For a Windows EXE installation, uninstall Resona through **Windows Settings → Apps → Installed apps**. The uninstaller removes the current user's downloaded models and keeps the library and settings. Updating or replacing the application preserves models. For a portable ZIP copy, use **Remove all** before deleting the extracted app folder.

On Mac, **Settings → Voice → Remove Resona and models** is available for the installed `/Applications/Resona.app`. After confirmation, it moves the app and downloaded models to the trash and closes Resona. The library stays. Moving Resona.app to the trash in Finder while Resona is closed removes only the application; models remain in the user profile. To remove them too, use Resona's action before deleting the app. Empty the trash to reclaim disk space.

## If something does not work

- For missing microphone or system audio, open **Settings → Shortcuts & access**, check permissions, and repeat the audio test while sound is playing.
- For dictation, check the selected model and shortcut in **Settings → Voice** and **Settings → Shortcuts & access**. **Dictations → Dictate here** tests recognition without relying on the global shortcut.
- If a model download fails, retry it from **Settings → Voice**. The unfinished download is removed; completed models remain installed.
- For a sync error, open **Settings → Data → GitHub sync**, check the repository, token, and archive password, then select **Test connection**.

Continue with the [Guide](GUIDE.md) or [Руководство](GUIDE.ru.md) for everyday use.
