# Install Resona 0.3.8

[Русский](INSTALL.ru.md) · [Guide](GUIDE.md) · [Руководство](GUIDE.ru.md)

Resona runs on Windows 11 x64 and Apple Silicon Macs with macOS 13 or later. Recordings and local speech models stay on your computer unless you enable a cloud feature or sync. Sync supports a private GitHub repository or [your own Cloudflare server](sync/cloudflare-worker/README.md).

## Contents

- [Moving from Electron](#moving-from-electron)
- [Download and build origin](#download-and-build-origin)
- [Windows x64](#windows-x64)
- [Apple Silicon Mac](#apple-silicon-mac)
  - [Gatekeeper](#gatekeeper)
  - [Permissions and dictation](#permissions-and-dictation)
- [First launch](#first-launch)
- [Speech models](#speech-models)
- [Optional GitHub sync](#optional-github-sync)
- [Updates](#updates)
- [Remove models or uninstall](#remove-models-or-uninstall)
- [If something does not work](#if-something-does-not-work)

## Moving from Electron

Finish recording, processing and syncing. If your version has **Check for updates**, use it and choose **Download**. For earlier builds without an updater, download the package below. Quit the old app before you start the new one.

- **Windows installer**. On Windows, setup verifies and replaces the previous app and updates the Start menu and desktop shortcuts. If you have two libraries, your current one stays active and the other stays in its folder. Setup does not merge recordings. If opening takes too long, choose **Restart Resona** in the app window.
- **Portable Windows copy**. Choose **Open ZIP**, extract the entire archive to a new folder and run **resona.exe**.
- **Mac**. Choose **Open disk image**, drag Resona to Applications, confirm replacement and reopen the app.

You can also [download 0.3.8 directly](https://github.com/davidyich/resona/releases/tag/rust-v0.3.8).

Resona opens your previous library automatically, including folders you chose yourself. If you already use the Rust app, your current library stays active. If the drive is offline, reconnect it and retry. To import a separate copy, choose **Settings → Data → Manage… → Import…**. Check the source folder and choose **Create copy**.

If the import finds your previous profile on this computer, it transfers your preferences, verified speech models, AI keys and archive connection along with the library. Automatic sync resumes after restart if previously enabled. You’ll need disk space for the copies of the models. Compatible files won’t download again.

Encrypted libraries stay encrypted. On Mac, allow Keychain access. On Windows, use the same user account. If you saved a library password, you can use it when the device key is unavailable. The earliest versions require the original device key.

If you already imported your library, choose **Settings and models only**. Resona restores recording and dictation preferences and adds missing models and keys while keeping your new recordings and current archive connection.

In **Settings → Data**, choose **Manage…** to import a library or switch to an earlier one. **Hide** removes a folder from the list on this computer and keeps its files on disk. Choose **Show hidden → Restore** to bring it back. A new full import creates another copy. On Mac, you can also see import dates. Allow Keychain access if prompted.

Choose **Another folder…** to import a different library. For a standalone folder, enter the password if the library is encrypted, re-enter your service keys and set up sync and schedules manually.

The original stays in its folder. You can reopen your previous library under **Settings → Data → Manage…**. Keep sync off in the old app while using the copy.

## Download and build origin

Open the public [Resona releases](https://github.com/davidyich/resona/releases) page and expand **Assets** for version **0.3.8**. Downloading, installing, and checking for updates do not require a GitHub account, a token, Git, or GitHub CLI. Use the **Source code** archives to build the application yourself.

Choose the package for your computer.

| Computer                      | Package                           |
| ----------------------------- | --------------------------------- |
| Windows x64, installer        | `Resona-Setup-0.3.8-win-x64.exe` |
| Windows x64, portable copy    | `Resona-0.3.8-win-x64.zip`       |
| Apple Silicon Mac, disk image | `Resona-0.3.8-mac-arm64.dmg`     |
| Apple Silicon Mac, archive    | `Resona-0.3.8-mac-arm64.zip`     |

Compare the SHA-256 of your download with [SHA256SUMS.txt](https://github.com/davidyich/resona/releases/download/rust-v0.3.8/SHA256SUMS.txt). Use `Get-FileHash` in PowerShell or `shasum -a 256` in Terminal on Mac.

Resona is not yet signed by a trusted publisher. Windows may show an unknown-publisher notice. Mac builds use a local signature and are not notarized by Apple. Follow the platform steps below for the package you downloaded from the release page.

## Windows x64

1. Use **Windows 11 x64**. Install [Microsoft Visual C++ Redistributable x64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170) if it is not already installed. Local speech recognition needs this runtime.
2. Open the **EXE installer** and follow its instructions. If SmartScreen offers **More info → Run anyway**, confirm only for the package you downloaded from the Resona release page.
3. For a **portable copy**, extract the entire ZIP into a new folder. Open **resona.exe** there. Keep the bin and speech folders beside it.
4. For dictation, select **Dictation only** and test your microphone. For meetings, select **Dictation and meetings**. Play some audio and speak to test both sources.
5. If the microphone is unavailable, use **Microphone access** in Resona or open **Windows Settings → Privacy & security → Microphone**. Enable microphone access and **Let desktop apps access your microphone**. Windows shares this permission across desktop apps; Resona may not have a separate switch or list entry. System audio uses **WASAPI** and needs no screen-recording permission. If the test detects silence, play music or a video; if the system source is unavailable, check the selected Windows output device in **Sound settings**. To test an individual app, select it on the recording bar and make a short recording.

By default, hold **Ctrl + Win** to dictate and release either required modifier to finish. For hands-free dictation, press and release **Alt + D**, then press it again to stop. Configure both shortcuts separately on the first-run access screen or later in **Settings → System**. Shortcuts cannot overlap with each other or meeting actions. Browsers normally use Alt + D for the address bar; choose another hands-free shortcut if needed. Older Windows defaults, Alt + D and F8, migrate to this pair; other saved shortcuts are preserved. A shortcut explicitly selected in the new two-shortcut setup is kept on later starts.

Windows can restrict text insertion into applications running as administrator. If dictation finishes but text does not appear, open **Dictations** and copy the result.

## Apple Silicon Mac

Use a Mac with an **M-series processor** and **macOS 13 or later**. Open the **DMG**, drag **Resona.app** onto **Applications**, eject the image, and open Resona from Applications. A ZIP archive is also available. If you started a copy from Downloads, use **Move** when Resona offers to move it to Applications.

### Gatekeeper

If you see **“Resona” Was Not Opened** and Apple couldn’t verify the app was free of malware, that’s Gatekeeper checking the download. This build uses a local signing certificate and hasn’t been notarized by Apple. Before continuing, check that you downloaded it from the [official releases page](https://github.com/davidyich/resona/releases) and compare its SHA-256 with `SHA256SUMS.txt` for the same version. If you don’t trust the source, the checksums differ or macOS says the app is damaged or will harm your Mac, don’t open it.

1. Click **Done** in the warning. The app stays in Applications.
2. Open **System Settings → Privacy & Security**. Scroll down to **Security** and find the message about **Resona** being blocked.
3. Click **Open Anyway**. Some versions show **Open** first. Use Touch ID or your Mac password if prompted.
4. In the next dialog, check that the app is **Resona** and click **Open**. If macOS also asks whether to open an app downloaded from the internet, confirm that prompt for **Resona** too. The first step allows an exception for this copy. The next confirms the launch.

The button in System Settings [appears for about an hour](https://support.apple.com/en-us/guide/mac-help/mchleab3a043/mac). If it’s missing, try opening Resona from Applications again and go straight back to settings. On a managed Mac, you may need help from your administrator. macOS remembers [the exception for this app](https://support.apple.com/en-us/102445). You can leave Gatekeeper enabled and don’t need to install a certificate.

### Permissions and dictation

1. Allow **Microphone** to record your voice. Meeting audio from other participants needs separate **Screen & System Audio Recording** access. Older macOS versions call it **Screen Recording**.
2. To dictate in Resona only, choose **Set up later** on the text insertion step. In macOS 27.3 and later, **System & App Protection Override** is for global shortcuts and automatic insertion. [How to limit or revoke access and dictate without it](GUIDE.md#permission-to-control-your-mac).
3. If you choose automatic insertion, macOS may also ask for **Input Monitoring** to detect shortcuts. Return to Resona for an automatic check. In **Settings → System**, **Working** means Resona is listening for the shortcut.
4. If you use Fn, open macOS **Keyboard** settings and set **Press fn key to** or the Globe-key action to **Do Nothing**. By default, hold **Fn** while speaking and release it to finish dictation. For hands-free dictation, press **Fn + Space**, release both keys, and press **Fn** again to finish. Pressing **Fn + Space** again also stops hands-free dictation. Configure hold and hands-free shortcuts separately in **Settings → System**.

If access appears to be on after an update but Resona can’t use it, check that you opened the copy in Applications and ejected the installer disk. macOS may remember a grant for an older signature. In the setup guide, go to the affected permission, choose **Reset permission…** and confirm with **Reset and request**. Resona checks again and resets only its own permission for that section if access is still denied. Restart the app if macOS asks.

## First launch

In **Settings → System → App behavior**, choose **Hide in tray** (Windows), **Hide in Menu Bar** (Mac), or **Quit the app** when closing the window. On Mac this choice also applies to ⌘Q. **Open Resona at login** is off by default. Your system may ask for permission when you turn it on.

Resona starts in Russian on a Russian-language system and in English elsewhere. By default, the theme follows the system, the accent is blue and transparency is off. Change the theme, accent, transparency or language under **Settings → Appearance**. Speech language is a separate setting. **Translucency** also applies to the compact recorder, dictation indicator and pop-ups. Background blur depends on system support and transparency settings. On Mac, the Dock icon follows the selected theme.

Choose a language in the upper-right corner. **Dictation only** takes you from the microphone check to a practice phrase. **Dictation and meetings** opens the full permissions and model setup. **Skip setup** opens the library without downloading models. You can return later in **Settings → System → Step-by-step setup**. GitHub sync is configured separately.

On Windows, choose a microphone or keep **System default**. Reinstalling the app keeps your profile.

In **Dictation and meetings**, follow the guide to test the microphone and system audio separately. You can skip the meeting audio check. Click **Record only** to keep audio without automatically transcribing meetings. To customize your hold and hands-free shortcuts, go to **Settings → System**.

A clean installation on Mac or Windows starts with an unencrypted local library. Resona uses ordinary JSON and FLAC files, without `master.key` or a request to the system keychain. Anyone who can read the library folder can read recordings, settings, saved API keys, GitHub token and archive password, sync state and audio.

To protect the library, open **Settings → Data → Library protection → On this device**. Resona uses your existing Resona password or generates one, then encrypts existing and new data, including recordings, settings and entered API keys, GitHub token and archive password, sync state and audio. It protects the password with Mac Keychain or Windows DPAPI. If needed, macOS asks for your account password. Resona never sees it. Your library normally opens automatically. Allow enough free disk space for another copy of the library during the change. Resona protects its generated Markdown files automatically. Files you added yourself remain unchanged.

After encryption is enabled, use **Copy password** in **Settings → Data** and save it in a password manager. The button remains available in settings. The clipboard copy is cleared after one minute if it has not changed. If system protection is unavailable, for example on a new device, choose **Use saved password** on the lock screen and paste the saved password. Then open **Settings → Data → Save on device**. If you lose both the saved password and access to system protection, Resona cannot recover your data.

Enable local encryption under **Library protection → On this device**, and archive encryption under **GitHub sync**. These settings are independent and use one **Resona password**. When connecting to an existing encrypted archive, paste the password from your first device. After successful verification and sync it also unlocks the protected library on this computer. The old local recovery key still works for the original library. Keep it with older backups. Disabling local encryption leaves a connected archive protected.

In **Settings → Data → Library folder**, choose **Open** to open the folder. To move it, choose **Manage… → Change folder…**. New standard installations use `Documents/Resona`.

On Windows, Resona uses the system Documents folder, even if you moved it. If `Resona` already contains files, including the original library, Resona uses a free name such as `Resona (2)`. When you open an earlier import stored in AppData, Resona copies it with your latest edits, checks the files and switches to the verified copy. The old files stay in place. If copying fails, the current folder stays active. Check permissions and free space, then restart Resona. Folders you chose yourself stay where they are.

To move a library manually, choose an empty folder. If it is not empty, Resona creates a `Resona` subfolder. Confirm with **Move**. Resona checks and moves its source files, leaving unrelated files in place. In an unencrypted library, recordings use ordinary JSON and FLAC files, with notes and text also in a separate `<uuid>/transcript.txt`. When encryption is enabled, ordinary access to the files outside Resona is unavailable. Documents may be synced by iCloud or OneDrive. Uninstalling the app keeps the library; its path and encryption key are stored separately from `installation.json`.

## Speech models

The guide offers a model for your selected task. Click **Change** to see other options. **Download** shows the amount to download. The × button cancels the transfer and removes the partial file.

Resona reuses installed models. If you choose GigaAM v4 for both dictation and meetings, Resona downloads it once. Windows users with NVIDIA can optionally download CUDA support in **Settings → Voice**.

You can manage these options later in **Settings → Voice**.

| Feature                       | Model               | Approximate download |
| ----------------------------- | ------------------- | -------------------- |
| Russian and English meetings and dictation | GigaAM v4 Q8 | 255 MB |
| Multilingual meetings | Whisper Turbo Q5 | 620 MB |
| Multilingual meetings | Whisper Small Q8 | 270 MB |
| Multilingual meetings | Whisper Large v3 Q8 | 1.67 GB |
| Multilingual dictation | Parakeet Ultra Q8 | 740 MB |
| Russian, English and Ukrainian dictation on CPU | Telegram TinyASR INT4 with Silero VAD and TinyLID | 39 MB |
| Skip silence                  | Silero VAD          | 1.24 MB              |
| Detect speaker changes        | Sortformer          | 139 MB               |

Choose a microphone in **Settings → Voice**. For Russian speech with English words, start with automatic language detection. **Test** beside a model runs a built-in synthetic sample and shows the recognized text. Local models do not need API keys. The OpenAI API test sends its sample to OpenAI.

You can record without a speech model and transcribe the recording later. Removing a model through its trash button requires confirmation and leaves recordings and transcripts intact. For cloud transcription, select **OpenAI API**, enter an API key, and save. AI analysis and chat have their own options in **Settings → Analysis**. See the [Guide](GUIDE.md) for recording, dictation, search, and AI features.

In **Settings → Analysis → Dictation cleanup**, enable **Polish dictation with AI** to correct punctuation and small recognition errors. Cleanup is off by default. Choose a provider and a fast model, enter your API key and click **Test** to measure response time on a sample phrase. Save the settings to use it for dictation.

Use **Dictation prompt** to customize corrections. The provider receives the prompt and the dictated text. The original stays in **Dictations**. Resona waits up to one second and inserts the uncorrected text if the response is slow, fails or does not pass validation. Dictations longer than 2,000 characters or 300 words skip cleanup. Provider charges apply.

## Optional GitHub sync

Resona works without sync. To connect it later, open **Settings → Data → GitHub sync**. You do not need to install Git or GitHub CLI. Sync uses a token for your private archive, separate from the public download and update channel.

1. Create **one separate private repository** for your Resona archive. The help button beside Repository opens GitHub's repository-creation page. Select **Private** and leave the repository empty for a new archive.
2. Create a **fine-grained personal access token**. Under **Repository access**, choose **Only select repositories** and select only this private archive. Under **Repository permissions**, set **Contents → Read and write**. **Metadata → Read-only** is added automatically. Leave other permissions off. Copy the generated token into Resona's **Token** field.
3. Under **GitHub sync**, choose **New archive** for an empty repository. Enter its URL or `owner/repo` and paste the token. **Encrypt archive** is on by default. If your library is encrypted, a new encrypted archive automatically uses its password. Otherwise click **Create password**, then **Copy password**. Save the password in your password manager. Resona clears an unchanged clipboard after one minute.
4. **Auto-sync** defaults to every two minutes for a new connection. Select 5 or 10 minutes, daily or off if you prefer. Choose **Include audio** separately. **Test connection** checks access without uploading recordings. Select **Create archive** to save the connection and transfer the archive.
5. On another computer, choose **Existing archive** under **GitHub sync**. Enter the same repository and a token for it. Match **Encrypted archive** to the first device. For an encrypted archive, paste the Resona password from your first device. If it matches your protected local library, you can explicitly select **Use this library’s password**. Select **Connect archive**. If the archive includes audio, enable **Include audio** there too.

GitHub sync carries section visibility and order, appearance, model choices, prompts for analysis, summaries and dictation, object types, task statuses and the dictionary. Download model files and enter API keys on each device. Keys, the GitHub token and archive password stay local. An empty provider field says **Paste your API key here**. If you turn off archive encryption before the first sync, anyone with access to the repository can read the stored recordings. Disconnecting removes the connection and token from this device while keeping recordings on the computer and in GitHub.

## Updates

From 0.3.5, Resona checks the public `rust-v` channel at launch. Click **Update** in the sidebar to review a newer version, or click the version number to check manually. The [user guide](GUIDE.md#update-resona) explains the daily installation count and how to opt out.

Updates require no account or GitHub token.

The update window shows changes in the interface language. Select **Download**. Resona verifies the size and SHA-256 twice, on download and before opening. Save your changes and wait for recording, processing and sync to finish.

Resona caches update installers in the user profile. If you close an installer, the next update check validates the cached package and opens it without downloading again. After the updated version starts, Resona removes its own cache; older downloads saved by the user are left untouched.

- On **Mac**, the update from Electron or 0.3.0 requires one manual replacement. Click **Open disk image**, drag Resona to Applications, confirm replacement and reopen the app. From 0.3.1, **Update and restart** can install later releases signed by the same publisher. Keep Resona in Applications or your user’s Applications folder. Both the app and the folder must be writable. macOS may ask for confirmation. If the restart option is unavailable, use **Open disk image**.
- On **Windows**, click **Update and restart** (**Run installer** in 0.3.0). Windows may ask for confirmation. The installed app closes, updates in the same folder and reopens. For a portable copy, choose **Open ZIP**, extract the archive to a new folder, quit the old copy and run **resona.exe** from the new folder.

You can also download the new package directly from Releases. Your library and local models are stored separately from the application and remain available after replacement.

## Remove models or uninstall

In **Settings → Data → Delete data**, **Remove all** moves downloaded models to the trash. Recordings, transcripts and settings stay. Finish recording, processing, downloads and sync first. Models can be downloaded again.

To remove downloaded models, use **Remove all** in Data settings first. On Windows, uninstall **Resona** under **Settings → Apps → Installed apps**, or delete the extracted folder for a portable copy. Uninstalling leaves your models, library and settings in place.

On Mac, **Settings → Data → Delete data → Remove Resona and models** is available for the installed `/Applications/Resona.app`. After confirmation, it moves the app and downloaded models to the trash and closes Resona. The library stays. Moving Resona.app to the trash in Finder while Resona is closed removes only the application; models remain in the user profile. To remove them too, use Resona's action before deleting the app. Empty the trash to reclaim disk space.

To reset the app, open **Settings → Data → Delete data → Erase all data** and enter the exact phrase **Erase my data**. This erases the library, settings, keys, models and update cache, then returns Resona to first-run setup. The remote GitHub archive, original imported files and unrelated files remain.

## If something does not work

- For missing microphone or system audio, open **Settings → System**, check permissions, and repeat the audio test while sound is playing.
- For dictation, check the selected model and shortcut in **Settings → Voice** and **Settings → System**. **Dictations → Dictate** tests recognition without relying on the global shortcut.
- If a model download fails, retry it from **Settings → Voice**. The unfinished download is removed; completed models remain installed.
- For a sync error, open **Settings → Data → GitHub sync**, check the repository, token, and archive password, then select **Test connection**.

Continue with the [Guide](GUIDE.md) or [Руководство](GUIDE.ru.md) for everyday use.
