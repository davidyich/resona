# Using Resona 0.1.21

[Русский](GUIDE.ru.md) · [Installation](INSTALL.md) · [Установка](INSTALL.ru.md)

## Get started

Resona starts in Russian on a Russian-language system and in English elsewhere. By default, the theme follows the system, the accent is blue and transparency is off. Change the theme, accent, transparency or language under **Settings → Appearance**. Speech language is a separate setting. **Translucency** also applies to the compact recorder, dictation indicator and pop-ups. Background blur depends on system support and transparency settings. On Mac, the Dock icon follows the selected theme.

First-run setup covers access, separate hold and hands-free dictation shortcuts, and speech models. Configure both shortcuts before finishing setup or later in **Settings → System**. Sync is optional and is configured later in **Settings → Data → GitHub sync**.

In Windows setup, keep **System default** or choose a specific microphone before testing audio. Updates and installing over the app preserve setup. The Windows uninstaller and **Remove Resona and models** on Mac reset setup for the next install. Moving just the app to the Trash can leave setup data in place.

On Windows, **Settings → System → Check audio** checks the microphone and system audio without saving a recording. If both work, leave Windows settings as they are. If the microphone is unavailable, enable microphone access for desktop apps through the offered system-settings link. This is a shared Windows setting; Resona may not have a separate entry. System audio uses WASAPI and needs no screen-recording permission. If it is silent, play music; if the source cannot open, check the Windows output device in Sound settings. Windows may prevent dictation from inserting text into an app running with higher privileges.

On a Mac, allow the microphone, device control for dictation insertion, and Screen & System Audio Recording for meeting audio. Resona saves audio, not screen images. **Settings → System** opens the relevant system settings and provides checks. After changing access, restart Resona if macOS asks you to. If you use Fn for dictation, set the Fn or Globe key action to **Do Nothing** in macOS Keyboard settings. Switch off **Dictation in any app** to hide both dictation shortcuts.

In macOS 27.0–27.2, the dictation permission is called **Device Control and Data Access**. Earlier versions call it **Accessibility**. In **Settings → System**, the **Dictation in any app** switch takes effect immediately. **Working** means the shortcut listener is active.

Use the copy in **Applications** and eject the installer disk. Using the same signing identity across updates helps macOS recognize the app and retain its permissions. When you switch from an ad hoc build or another signature, macOS may keep the switch on for the older app signature. If the switch is on but Resona still lacks access, click **Already enabled in macOS?** beside the affected permission, then **Reset and request**. Resona checks again and resets only its own permission for that section if access is still denied. Allow the copy in Applications, then return to Resona for an automatic check. Restart if macOS asks.

Choose speech models and confirm the download size with **Download**. You can skip model setup, cancel a download, or return to **Settings → Voice**. Local models need no API key. Model downloads show progress and speed, and Resona checks their size and SHA-256. The **Check** button beside a model tests a built-in synthetic phrase. Checking OpenAI API sends that test phrase to OpenAI.

## Record a meeting or note

Choose **Meeting** or **Note** at the bottom of the sidebar and press **Record**. For a meeting, open the audio-source control to choose **Entire computer** or specific apps. Select **System default**, choose a specific microphone, or select **Do not use microphone** for meetings. App audio is mixed into one track, with your microphone on a separate track. For a voice note, use the microphone control to choose your input. The microphone choice is shared by recording and dictation. In **Settings → Voice → Recording modes → Voice notes**, turn off the switch to record meetings only. The compact recorder shrinks when the mode selector disappears. Existing notes are kept.

When you start recording, the sidebar panel or compact window expands and the app icon changes. On Windows, the taskbar icon turns red during recording in either view. Type a title and press Enter to move to the notes field. You can switch between windows. Resona saves the title and notes as you type. Notes can contain up to 12,000 characters.

Drag a file onto the panel, paste a file or screenshot, or click **Attach** at the bottom right. Click **+N** to see all attachments. Press Esc or click the × at the top right to return to your notes. Each recording can hold up to 20 files of 32 MB each. Hover over a thumbnail and click its × to remove that attachment. Once you stop, open **Objects** in the recording. Your files and the HTTP and HTTPS links in your notes appear there automatically, even with object extraction disabled. Images appear as thumbnails. Open a file card to save a copy.

The **Note** tab shows your notes separately from the summary. The title, notes and explicit spoken requests about the analysis supplement the base analysis. For example, ask to highlight risks and still get your usual summary. Resona excludes file contents and linked page contents from the request. Long recordings may require an extra request to combine partial summaries.

Click a saved recording title to rename it. Press Enter to save or Escape to cancel. Transcribe, AI analysis and Delete are next to the date. AI can replace the default title and keeps any title you entered yourself.

**Pause** stops both tracks until **Resume**. **Stop and save** saves the recording and starts transcription if automatic transcription is enabled. Hover over the recording controls to see their keyboard shortcuts. Assign meeting start, pause and stop shortcuts in **Settings → System**.

To cancel a recording, click the × at the top and confirm with **Discard**. Resona removes the audio, notes and attached copies without transcription or analysis. Your original files stay in place. **Keep** returns to the recording. Stopping or discarding restores the panel to its previous size.

On Windows, drag the space between the title and the buttons at the top right to move the library window. Use the arrows at the top right to switch to the compact panel. A small progress indicator appears above the panel, or below it if there is not enough room. To stop transcription or analysis, hover over the indicator here or in the library status bar and click the square. Your audio, notes and any previous transcript stay intact. Drag the panel by its grip, or by the top row while recording. Use the pin to keep it on top and the arrows to return to the library. Recording continues while the library is hidden. Clicking the menu-bar or tray icon hides or restores the current window. Its context menu provides recording controls and **Quit Resona**, which exits the app. In **Settings → System → App behavior**, choose **Hide in tray** (Windows), **Hide in Menu Bar** (Mac), or **Quit the app** when closing the window. On Mac this choice also applies to ⌘Q. **Open Resona at login** is off by default. Your system may ask for permission when you turn it on.

## Import and transcribe

In **Settings → Voice**, download multiple models and choose separate defaults for meetings and dictation. Try GigaAM v4 for long Russian meetings and Whisper Turbo for English. Whisper Large v3 supports multilingual recordings. Whisper Small uses less storage. GigaAM v3 is for Russian only.

**Local models** lists installed models first. To install a model from the **Dictation** or **Meetings and notes** list, select it, check the download size and click **Download**. Once the download finishes, the model is selected. Click **Save** to make it the default. If you cancel the download or it fails, your previous selection stays in place.

Open a model picker to see accuracy and speed for the selected speech language. Auto-detect uses the interface language for these scores. Lower word error rates on the 100 FLEURS clips are better. Speed ranges from 1 to 5 based on Apple M5 measurements. Your recordings and device can give different results. [How we measured accuracy and speed](docs/speech-benchmarks.md).

Drop files into the window or press **Import** in **All recordings**. Files imported while the **Notes** filter is selected become voice notes. Otherwise they become meetings. Recording filters appear according to the types present; **All** appears when there is more than one type. Search appears after the first recording. Supported files include WAV, MP3, WebM, M4A, AAC, FLAC, AIFF, Telegram OGG or Opus voice messages, and videos with audio. Resona extracts the first audio track from a video.

Select several files at once or add more during an import. Resona processes them in order. The queue shows the current file, its position and transcription progress. If automatic transcription is off, press **Transcribe** in the queue after import. The **Imported** label in the list distinguishes these files from recordings made in Resona. Click the error icon to see the issue for each file. If the audio was saved, **Retry** transcribes it without importing a second copy.

**Stop** cancels the current operation and removes pending files from the queue. Original files and recordings already imported are kept. Restart cancelled transcription from the recording details. If file reading was cancelled before import finished, add that file again.

Open a recording and press **Transcribe**. With multiple models installed, use the arrow next to the button to choose a model for one recording or queue. This leaves your default unchanged. Transcribing again requires confirmation and only replaces the current text after a successful run.

Click a timestamp to play from that point. You can select a track and adjust playback speed. Edit the text directly in the paragraph. Esc cancels the current field edit. Use **Save**, ⌘Enter on Mac or Ctrl+Enter on Windows to save changes. Timestamps are preserved. You can also edit notes, copy text and run AI analysis here.

Open a recording and choose **Note → Edit with AI → Add a block**. Ask for the main points or a sequence of actions. Review the result, press **Append to note**, then **Save**. The original draft stays intact. **Edit text** lets you revise the whole note. Both modes send the instructions, current draft, recording notes and transcript of this recording to your configured AI provider.

## Dictate into another app

On Windows, put the cursor in a text field, hold **Ctrl+Win**, speak and release either required modifier to finish. For hands-free dictation, press **Alt+D**, release the keys, speak and press **Alt+D** again to stop. Hold and hands-free shortcuts are independent and configurable in **Settings → System**. Older Windows defaults, Alt+D and F8, migrate to this pair; other saved shortcuts stay. Choices made in the new two-shortcut setup survive later starts.

On a Mac, hold **Fn**, speak, then release it to finish. For hands-free dictation, press **Fn+Space** and release both keys. Press **Fn** or **Fn+Space** again to stop. Configure hold and hands-free separately in **Settings → System**. The same shortcut cannot be assigned to both modes or to a meeting action.

The panel at the bottom of the screen shows microphone activity and recognition progress. After stopping, Resona inserts the result into the focused text field when possible. If focus changed or insertion failed, the text is kept in **Dictations**. Click the text to copy it, or use the playback control to listen when audio is available. **Dictate here** lets you check the microphone and model without a global shortcut. If the model detects no speech, the panel shows **No speech detected**.

In **Settings → Analysis → Dictation cleanup**, enable **Polish dictation with AI** to correct punctuation and small recognition errors. Cleanup is off by default. Choose a provider and a fast model, enter your API key and click **Test** to measure response time on a sample phrase. Save the settings to use it for dictation.

Use **Dictation prompt** to customize corrections. The provider receives the prompt and the dictated text. The original stays in **Dictations**. Resona waits up to one second and inserts the uncorrected text if the response is slow, fails or does not pass validation. Dictations longer than 2,000 characters or 300 words skip cleanup. Provider charges apply.

## Teach Resona your vocabulary

Open **Dictionary** in the sidebar. Show, hide or reorder it in **Settings → Sections**. Enter the desired spelling, such as GitHub, and recognition variants separated by commas. You can paste several lines.

Review the variants and press **Add**. Changes are saved immediately. The pencil opens an existing entry for editing while preserving a draft for a new word. Vocabulary rules apply to new transcription and retranscription on that device.

## Search and chat

Click the floating bar to expand it. Long queries wrap automatically. **Shift+Enter** adds a line. **Enter** opens the first search result or sends your question to the assistant. **Esc** collapses the bar.

Press **⌘K** on a Mac or **Ctrl+K** on Windows. Search finds words in titles, notes, transcripts and objects without an API key. **Settings → Sections** lets you hide sections and reorder the sidebar by dragging the grips. Hidden Dictations are excluded from search and chat; the dictation shortcut still works. Search also finds objects by alias.

To use chat, enable it in **Settings → Analysis**, choose a provider and model, save an API key, then switch from search to **Assistant**. Mention a project, person or distinctive phrase to help find relevant recordings. The assistant shows sources below its answer, which you can open. Chat stays in memory until you clear it or quit. Dismiss the model hint once to keep it hidden. Sending a question still opens the conversation.

The chat provider receives your question, up to six recent messages of up to 1,000 characters, and up to eight matching excerpts of up to 800 characters with their titles. It does not receive your entire library for each question.

With the relevant sections enabled, ask the assistant to create a task, project or term. **Review and add** opens an editable draft. Nothing is added until you confirm it.

## Plan in the calendar

Calendar opens near the current time. Switch between day and week views. The date arrows move through periods; click the date to choose another day. A recording with an audio icon opens the meeting. In week view, choose the date above a column for that day's summary. A local summary collects key phrases, notes and tasks. A provider key enables an AI summary. Summaries are saved as notes.

Press **Event** to plan a meeting. Events do not start recording automatically. For a series, choose its frequency, interval, and end date or number of occurrences. You can select several dates in a month or combinations such as the last Monday and Friday of every second month. A date missing from a month is skipped. Edit one occurrence or the whole series. Calendar events stay on the device.

## Schedule meeting summaries

Open **Settings → Analysis → Meeting summaries**. For each daily or weekly schedule, choose a local time, weekday if applicable, provider, model, reasoning level and optional prompt. Save the provider key in **Settings → Analysis**. Recording analysis and the assistant have independent reasoning settings. Manual calendar summaries use the analysis model and reasoning level. If a model has no supported reasoning control, it uses its default.

Each schedule is off by default and applies to this device. Enable it on one computer per synced library. Resona sends meeting notes or transcripts for the current day or the last seven calendar days through the scheduled time. It skips dictations, voice notes and empty periods. Find the same summary in **All recordings → Summaries** and on the last day of the period in Calendar. New summaries link to the meetings they include. After a missed run, the next launch processes the latest due period.

## Work with tasks and objects

In **Tasks**, click **Add** or open a card to edit it. If you enter only a description or tag, the task is saved as **New task**. Click the checkbox to move from **To do** to **In progress**, then **Done**. Click again to reopen. In **Board**, drag cards between columns. Existing custom stages remain available.

Set a description, date, duration, priority, assignee and tags. Separate tags with commas or Enter. Filter by status, tag or project. Tasks are available in their own section.

Enable **Objects** in **Settings → Sections**. In **Objects**, click **Types** or open **Settings → Sections → Object types**. Click **New type**, enter a name, choose a color and search for an icon in English or Russian. Types created here stay available even when empty. Click a type to edit it. Colors and icons apply to this library on this device.

To merge types, click the merge icon on the source row, select a destination and review the object and suggestion counts. Confirm to move them with all occurrences, sources and links intact. A custom source type disappears. A built-in type stays available. Tasks, files and web links have dedicated fields and cannot be merged.

Add alternate names or abbreviations in **Aliases**, separated by commas. In **Projects and relations**, find an existing object or type a new name and choose its type in the results. New relations stay in the draft until you save. Expand **Source** to see where an object came from.

In **Objects**, filter by type. **Timeline** lists individual occurrences. **Graph** shows matching objects and their links. Use the search bar at the bottom to search across sections. Drag empty space to pan. Use the hand tool to drag from a node. Ctrl or ⌘ plus the wheel zooms around the pointer. The floating controls fit the whole graph or restore 100%.

Click a row, name or graph node to view and edit the object. Follow a link to another object or click a source or quotation to open the recording. Save changes before navigating. Use **Back** and **Forward**, the mouse's extra navigation buttons, **⌘[ / ⌘]** on a Mac, or **Alt+Left / Alt+Right** on Windows to move through object history. After following a timestamp into a transcript, use Back to return to the object or the recording’s Objects tab.

To delete an object or task, click its trash icon. Check the title and source in the bar that replaces search or chat, then choose **Delete**. Choose **Cancel** or press **Esc** to keep it. Deleting one occurrence leaves the recording and other occurrences intact.

## Review AI results

In **Settings → Analysis → Tasks and objects**, choose **Do not extract**, **Review first**, or **Automatic**. Review is the default. Start **AI analysis** from a recording, or enable automatic analysis after transcription. Automatic analysis is initially off and does not process dictations.

In review mode, open **Objects** in the meeting or **Tasks** if only tasks are enabled. The count shows how many suggestions await review. Filter by type, click rows, drag across them, Shift-click a range, or select all visible rows. **Add** creates only the selected items. **Reject** asks for confirmation and removes only those selected. Leave any others for later. The **Suggestions** button in the recording list opens this tab directly. Saved items appear above the remaining suggestions.

Analysis produces a summary and extracts explicit assignments, people, projects and specialist terms from enabled sections. It does not turn every idea into a task. A quoted urgent instruction or near deadline can give a task **Elevated** priority; you can change the priority yourself. If both Tasks and Objects are hidden, analysis produces only the summary. Hiding a section does not delete its data.

Each extracted object needs an exact quotation from an utterance or your recording notes. Quotations from notes have no timestamp or speaker. Type and title matching across the current library reduces repeated objects, but paraphrases can still produce duplicates. Add a surname or other detail to distinguish people with the same name. Reanalysis preserves existing identifiers, links and manual edits to the summary.

Long transcripts are sent in chunks of roughly 24,000 characters. When objects are enabled, analysis also receives up to 100 custom type names, up to 60 relevant object titles from visible sections, and the recording date. In **Settings → Analysis**, use **Base analysis prompt** to choose what to focus on when analyzing a recording. **Summary prompt** controls the content and format of the summary. Each field has a **Restore default** button. **Check** sends a short provider test without your recordings. Available providers include OpenAI, OpenRouter, DeepSeek and Polza AI.

## Long recordings and recovery

Resona saves 30-second FLAC segments while recording; they are encrypted when local encryption is enabled. A user pause is removed from the audio timeline; the calendar keeps the session's actual start and end times.

If all active sources stay quiet for a while, Resona asks whether to continue. **Continue** resets the timer; **Stop** saves the meeting. Recording continues if you do not answer. Choose 2, 5, 10 or 15 minutes, or turn the reminder off. The default is 5 minutes. Resona prevents automatic sleep during recording, but closing a laptop lid, a disconnected device or a full disk can still interrupt it.

Meetings and voice notes are transcribed after recording stops. During long dictation, saved segments are processed locally and the final text is inserted after stopping. If recognition crashes, Resona retries the last segment once on the CPU. You can restart transcription from the recording details.

Resona processes overlapping audio segments and looks for pauses at their boundaries. Silero VAD skips silence. The silence reminder works without it. Microphone and system tracks are recognized separately. Optional Sortformer estimates changes of voice in system audio and imports. Resona compares overlapping speech to keep a single turn together across segments. The transcript labels the source and does not assign participant numbers. Speaker playback can also leak into the microphone track.

## Remove downloaded models or the app

Open **Settings → Data → Delete data → Remove all** to move every downloaded model to the trash. Recordings, transcripts and settings remain. Finish recording, processing, downloads and sync first. You can download models again.

The Windows EXE uninstaller removes the current user's models while retaining the library and settings; updates preserve models. For a portable ZIP copy, remove models inside Resona before deleting the app folder. On Mac, **Settings → Data → Delete data → Remove Resona and models** moves the installed `/Applications/Resona.app` and its models to the trash after confirmation, then closes the app. The library remains. Dragging only Resona.app to the trash in Finder while the app is closed leaves the models on disk. Empty the trash to reclaim space.

To reset the app, open **Settings → Data → Delete data → Erase all data** and enter the exact phrase **Erase my data**. This erases the library, settings, keys, models and update cache, then returns Resona to first-run setup. The remote GitHub archive, original imported files and unrelated files remain.

## Keep data local or connect GitHub

In **Settings → Data → Library folder**, use **Open** to open the folder or **Change…** to move it. New standard installations use `Documents/Resona`; existing installations keep their path until you explicitly move them. Choose an empty folder; if it is not empty, Resona creates a `Resona` subfolder. Confirm with **Move**. Resona checks and moves its source files, leaving unrelated files in place. In an unencrypted library, recordings use ordinary JSON and FLAC files, with notes and text also in a separate `<uuid>/transcript.txt`. When encryption is enabled, ordinary access to the files outside Resona is unavailable. Documents may be synced by iCloud or OneDrive. Uninstalling the app keeps the library; its path and encryption key are stored separately from `installation.json`.

A clean installation on Mac or Windows starts with an unencrypted local library. Resona uses ordinary JSON and FLAC files, without `master.key` or a request to the system keychain. Anyone who can read the library folder can read recordings, settings, saved API keys, GitHub token and archive password, sync state and audio.

Attached copies and thumbnails stay on the device where you added them. Library encryption covers them. GitHub sync includes the notes, links and file details, including filenames. File contents stay local even when audio sync is on.

To protect the library, open **Settings → Data → Encryption → Encrypt**. Resona generates a random encryption password and encrypts existing and new data, including recordings, settings and entered API keys, GitHub token and archive password, sync state and audio. It protects the password with Mac Keychain or Windows DPAPI. If needed, macOS asks for your account password. Resona never sees it. Your library normally opens automatically. Allow enough free disk space for another copy of the library during the change. Resona protects its generated Markdown files automatically. Files you added yourself remain unchanged.

After encryption is enabled, use **Copy password** in **Settings → Data** and save it in a password manager. The button remains available in settings. The clipboard copy is cleared after one minute if it has not changed. If system protection is unavailable, for example on a new device, choose **Use saved password** on the lock screen and paste the saved password. Then open **Settings → Data → Save on device**. If you lose both the saved password and access to system protection, Resona cannot recover your data.

Turning off local encryption decrypts the library and removes its local key. If an encrypted GitHub archive is connected, its password remains available on this device. A new encrypted archive and a protected library use the same generated password. Each protection can be enabled separately. Keep the original password of an older archive. Protected libraries from 0.1.16 stay protected. Resona 0.1.16 cannot read an unencrypted 0.1.17 library.

New unencrypted libraries keep saved objects and tasks in Markdown under **Objects**, grouped by type. The files include aliases, links and descriptions. Edit items in Resona. The app regenerates its files and preserves the previous choice for existing libraries. Encrypting the library protects the generated files and their names. Other files you put in those folders remain untouched.

Sync is not part of first-run setup. To connect it later, open **Settings → Data → GitHub sync**. Use one separate private repository for your recording archive. This archive is separate from the public Resona download channel.

1. Create an empty private repository on GitHub.
2. Create a fine-grained personal access token. Under **Repository access**, choose **Only select repositories** and select only your private archive. Give **Contents → Read and write** permission. **Metadata** is added automatically; other permissions are not needed.
3. Choose **New archive** for an empty repository. Enter its URL or `owner/repo` and paste the token. In **Encryption**, protection for **GitHub archive** is on by default. If your library is encrypted, a new encrypted archive automatically uses its password. Otherwise click **Create password**, then **Copy archive password**. Save the password in your password manager. Resona clears an unchanged clipboard after one minute.
4. **Auto-sync** defaults to every two minutes for a new connection. Select 5 or 10 minutes, daily or off if you prefer. Choose **Include audio** separately. **Test connection** checks access without uploading recordings. Select **Connect and sync** to save the connection and transfer the archive.
5. On another computer, select **Existing archive** and enter the same repository, a token with access to it, and the archive password. Match the audio setting if you want to restore sound as well as text. The local library can already contain recordings: the first sync combines both libraries and keeps divergent versions separately. An empty local library receives the archive; an initialized empty archive receives local recordings. Models and provider keys are configured separately on each computer.

The question marks inside Repository and Token open the corresponding GitHub pages. Press **How to connect** for instructions on connecting another device or agent. The lock next to **On device** shows whether the local library is encrypted. Once you connect sync, **GitHub** takes its place and the lock shows whether the archive is encrypted. After sync, the bar also shows the time and, if space permits, the record counts. Automatic sync checks at launch and at the selected interval, waiting for recording and processing to finish.

Choose archive encryption before connecting. It cannot change while connected. Turning it off makes archive contents readable to anyone with repository access. **Disconnect** asks for confirmation, removes the local token and archive password, and leaves recordings on the computer and GitHub. Simultaneous edits can produce two versions of a recording; previous remote versions remain in Git history. See the [archive format and sync details](sync/README.md).

Removed objects and tasks are archived during sync. Removing an object from a recording keeps that recording and its audio; removing a standalone card keeps its deletion marker. Old versions from another device cannot return the removed occurrence to the active list, and concurrent object edits remain in the archive. Other occurrences with their own source recording or object ID stay active. All devices need a current version of Resona for this behavior. The archive uses the same encryption key; a local agent can read deleted snapshots with `node sync/read.mjs --repo ./library-clone --archived-objects`. There is no restore or purge control in the app.

Local speech models process audio on the device. OpenAI transcription sends audio segments to OpenAI. AI edits, analysis, chat and cloud summaries send the relevant text to the selected provider. Sync uploads text and metadata, plus audio only when you enable it. Provider API keys and the GitHub token stay on the device.

## Update Resona

Click the version in the sidebar, or click **?** in the bottom right and select **Check for updates**. You can also use the menu bar or tray icon. Releases are published at [Resona releases](https://github.com/davidyich/resona/releases). Downloads and update checks do not require a GitHub token or GitHub CLI.

The update window shows changes in the interface language. Select **Download**. Resona verifies the size and SHA-256 twice, on download and before opening. Save your changes and wait for recording, processing and sync to finish.

On Mac, check the version in the Finder path bar before dragging Resona to Applications. The first time you open Resona after an update, **What’s new** shows the release notes included with the app. You can read them offline.

Resona caches update installers in the user profile. If you close an installer, the next update check validates the cached package and opens it without downloading again. After the updated version starts, Resona removes its own cache; older downloads saved by the user are left untouched.

On a Mac, **Update and restart** requires two notarized versions from the same Developer ID publisher and write access to the app and its folder. Resona verifies the new signature and version before handing off to the native updater. For builds without a notarized Developer ID signature, including ad hoc and self-signed builds, select **Open disk image**, drag Resona to Applications, confirm replacement, eject the image and reopen Resona from Applications.

On Windows, choose **Run installer** and follow its steps. For a portable copy, choose **Open archive**, extract the complete folder into a new location and start Resona from there. Recordings and models are stored separately from the app. You can also download the appropriate package directly from the release page and follow [Installation](INSTALL.md).
