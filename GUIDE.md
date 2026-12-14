# Using Resona 0.1.17

[Русский](GUIDE.ru.md) · [Installation](INSTALL.md) · [Установка](INSTALL.ru.md)

## Get started

Resona starts in Russian on a Russian-language system and in English elsewhere. By default, the theme follows the system, the accent is blue and transparency is off. Change the theme, accent, transparency or language under **Settings → Appearance**. Speech language is a separate setting.

First-run setup covers access, separate hold and hands-free dictation shortcuts, and speech models. Configure both shortcuts before finishing setup or later in **Settings → Shortcuts & access**. Sync is optional and is configured later in **Settings → Sync → GitHub**.

In Windows setup, keep **System default** or choose a specific microphone before testing audio. Updates and installing over the app preserve setup. The Windows uninstaller and **Remove Resona and models** on Mac reset setup for the next install. Moving just the app to the Trash can leave setup data in place.

On Windows, **Settings → Shortcuts & access → Check audio** checks the microphone and system audio without saving a recording. If both work, leave Windows settings as they are. If the microphone is unavailable, enable microphone access for desktop apps through the offered system-settings link. This is a shared Windows setting; Resona may not have a separate entry. System audio uses WASAPI and needs no screen-recording permission. If it is silent, play music; if the source cannot open, check the Windows output device in Sound settings. Windows may prevent dictation from inserting text into an app running with higher privileges.

On a Mac, allow the microphone, Accessibility for dictation insertion, and Screen & System Audio Recording for meeting audio. Resona saves audio, not screen images. **Settings → Shortcuts & access** opens the relevant system settings and provides checks. After changing access, restart Resona if macOS asks you to. If you use Fn for dictation, set the Fn or Globe key action to **Do Nothing** in macOS Keyboard settings.

Choose speech models and confirm the download size with **Download**. You can skip model setup, cancel a download, or return to **Settings → Voice**. Local models need no API key. Model downloads show progress and speed, and Resona checks their size and SHA-256. The **Check** button beside a model tests a built-in synthetic phrase. Checking OpenAI API sends that test phrase to OpenAI.

## Record a meeting or note

Choose **Meeting** or **Note** at the bottom of the sidebar and press **Record**. For a meeting, open the audio-source control to choose **Entire computer** or specific apps. Select **System default**, choose a specific microphone, or select **Do not use microphone** for meetings. App audio is mixed into one track, with your microphone on a separate track. For a voice note, use the microphone control to choose your input. The microphone choice is shared by recording and dictation.

While a meeting is recording, type its name in the recording panel. Changes are saved as you type or leave the field. Click a recording title to rename it in place. Press Enter to save or Escape to cancel. Transcribe, AI analysis and Delete are next to the date. If a recording still has its default name, AI analysis can replace it with a short title based on the transcript. A title you entered yourself is kept.

**Pause** stops both tracks until **Resume**. **Stop** saves the recording and starts transcription if automatic transcription is enabled. Hover over the recording controls to see their keyboard shortcuts. Assign meeting start, pause and stop shortcuts in **Settings → Shortcuts & access**.

Use the arrows at the top right to switch to the compact panel. Drag it by its grip, use the pin to keep it on top, and use the arrows to return to the library. Recording continues while the library is hidden. Clicking the menu-bar or tray icon hides or restores the current window. Its context menu provides recording controls and **Quit**.

## Import and transcribe

Drop files into the window or press **Import** in **All recordings**. Files imported while the **Notes** filter is selected become voice notes. Otherwise they become meetings. Supported files include WAV, MP3, WebM, M4A, AAC, FLAC, AIFF, Telegram OGG or Opus voice messages, and videos with audio. Resona extracts the first audio track from a video.

Select several files at once or add more during an import. Resona processes them in order. The queue shows the current file, its position and transcription progress. If automatic transcription is off, press **Transcribe** in the queue after import.

**Stop** cancels the current operation and removes pending files from the queue. Original files and recordings already imported are kept. Restart cancelled transcription from the recording details. If file reading was cancelled before import finished, add that file again.

Open a recording and press **Transcribe** to process it individually. Resona notifies you when the transcript is ready. In the recording details, choose a track, adjust playback speed, or click an utterance to play from that point. You can edit the transcript and notes, copy their text, and run AI analysis from the same view. Adjacent utterances from the same source are grouped for reading. Click a time to jump to the group, or edit the original segments individually.

## Dictate into another app

On Windows, put the cursor in a text field, hold **Ctrl+Win**, speak and release either required modifier to finish. For hands-free dictation, press **Alt+D**, release the keys, speak and press **Alt+D** again to stop. Hold and hands-free shortcuts are independent and configurable in **Settings → Shortcuts & access**. Older Windows defaults, Alt+D and F8, migrate to this pair; other saved shortcuts stay. Choices made in the new two-shortcut setup survive later starts.

On a Mac, hold **Fn**, speak, then release it to finish. For hands-free dictation, press **Fn+Space** and release both keys. Press **Fn** or **Fn+Space** again to stop. Configure hold and hands-free separately in **Settings → Shortcuts & access**. The same shortcut cannot be assigned to both modes or to a meeting action.

The panel at the bottom of the screen shows microphone activity and recognition progress. After stopping, Resona inserts the result into the focused text field when possible. If focus changed or insertion failed, the text is kept in **Dictations**. Click the text to copy a paragraph, or use **View** to open its player and editor. **Dictate here** lets you check the microphone and model without a global shortcut. If the model detects no speech, the panel shows **No speech detected**.

In **Settings → AI → Dictation cleanup**, enable **Polish dictation with AI** to correct punctuation and small recognition errors. Cleanup is off by default. Choose a provider and a fast model, enter your API key and click **Test** to measure response time on a sample phrase. Save the settings to use it for dictation.

Only the dictated text goes to the provider. The original stays in **Dictations**. Resona waits up to one second and inserts the uncorrected text if the response is slow, fails or does not pass validation. Dictations longer than 2,000 characters or 300 words skip cleanup. Provider charges apply.

## Teach Resona your vocabulary

Open **Dictionary** in the sidebar. Show, hide or reorder it in **Settings → Sections**. Enter the desired spelling, such as GitHub, and recognition variants separated by commas. You can paste several lines. In **Voice sample**, press **Speak** to record up to three seconds; the local model fills in the recognized variant.

Review the variants and press **Add**. Changes are saved immediately. The pencil opens an existing entry for editing while preserving a draft for a new word. Vocabulary rules apply to new transcription and retranscription on that device.

## Search and chat

Press **⌘K** on a Mac or **Ctrl+K** on Windows. Search finds words in titles, notes, transcripts and objects without an API key. **Settings → Sections** lets you hide sections and reorder the sidebar by dragging the grips. Hidden Dictations are excluded from search and chat; the dictation shortcut still works. Search also finds objects by alias.

To use chat, enable it in **Settings → AI**, choose a provider and model, save an API key, then switch from search to **Assistant**. Mention a project, person or distinctive phrase to help find relevant recordings. The assistant shows sources below its answer, which you can open. Chat stays in memory until you clear it or quit. Dismiss the model hint once to keep it hidden. Sending a question still opens the conversation.

The chat provider receives your question, up to six recent messages of up to 1,000 characters, and up to eight matching excerpts of up to 800 characters with their titles. It does not receive your entire library for each question.

With the relevant sections enabled, ask the assistant to create a task, project or term. **Review and add** opens an editable draft. Nothing is added until you confirm it.

## Plan in the calendar

Calendar opens near the current time. Switch between day and week views. The date arrows move through periods; click the date to choose another day. A recording with an audio icon opens the meeting. In week view, choose the date above a column for that day's summary. A local summary collects key phrases, notes and tasks. A provider key enables an AI summary. Summaries are saved as notes.

Press **Event** to plan a meeting. Events do not start recording automatically. For a series, choose its frequency, interval, and end date or number of occurrences. You can select several dates in a month or combinations such as the last Monday and Friday of every second month. A date missing from a month is skipped. Edit one occurrence or the whole series. Calendar events stay on the device.

## Schedule meeting summaries

Open **Settings → AI → Meeting summaries**. For each daily or weekly schedule, choose a local time, weekday if applicable, provider, model, reasoning level and optional prompt. Save the provider key in **Settings → AI**. Recording analysis and the assistant have independent reasoning settings. Manual calendar summaries use the analysis model and reasoning level. If a model has no supported reasoning control, it uses its default.

Each schedule is off by default and applies to this device. Enable it on one computer per synced library. Resona sends meeting notes or transcripts for the current day or the last seven calendar days through the scheduled time. It skips dictations, voice notes and empty periods. Find the same summary in **All recordings → Summaries** and on the last day of the period in Calendar. New summaries link to the meetings they include. After a missed run, the next launch processes the latest due period.

## Work with tasks and objects

In **Tasks**, click **Add** or open a card to edit its title and status. Click the checkbox to move from **To do** to **In progress**, then **Done**. Click again to reopen. In **Board**, drag cards between columns. Use **Statuses** to add and reorder intermediate steps such as Review. Removing a step moves its tasks to **In progress**. Custom columns are configured on each device.

Set a description, date, duration, priority, assignee and tags. Separate tags with commas or Enter. Filter by status, tag or project. In Calendar, open **Unscheduled** and drag a task to a time slot.

Enable **Objects** in **Settings → Sections**. The available types include people, projects and terms. You can also create your own type. Type names are matched without regard to case or extra spaces. A custom type remains available while at least one object uses it. Existing facts remain accessible.

Add alternate names or abbreviations in **Aliases**, separated by commas. In **Projects and relations**, find an existing object or type a new name and choose its type in the results. New relations stay in the draft until you save. Expand **Source** to see where an object came from.

In **Objects**, filter by type. **Timeline** lists individual occurrences. **Graph** shows matching objects and their links. Use the search bar at the bottom to search across sections.

Click a row, name or graph node to view and edit the object. Follow a link to another object or click a source or quotation to open the recording. Save changes before navigating. Use **Back** and **Forward**, the mouse's extra navigation buttons, **⌘[ / ⌘]** on a Mac, or **Alt+Left / Alt+Right** on Windows to move through object history.

To delete an object or task, click its trash icon. Check the title and source in the bar that replaces search or chat, then choose **Delete**. Choose **Cancel** or press **Esc** to keep it. Deleting one occurrence leaves the recording and other occurrences intact.

## Review AI results

In **Settings → AI → Tasks and objects**, choose **Do not extract**, **Review first**, or **Automatic**. Review is the default. Start **AI analysis** from a recording, or enable automatic analysis after transcription. Automatic analysis is initially off and does not process dictations.

In review mode, open **Objects** in the meeting or **Tasks** if only tasks are enabled. The count shows how many suggestions await review. Filter by type, click rows, drag across them, Shift-click a range, or select all visible rows. **Add** creates only the selected items. **Reject** asks for confirmation and removes only those selected. Leave any others for later. The **Suggestions** button in the recording list opens this tab directly.

Analysis produces a summary and extracts explicit assignments, people, projects and specialist terms from enabled sections. It does not turn every idea into a task. A quoted urgent instruction or near deadline can give a task **Elevated** priority; you can change the priority yourself. If both Tasks and Objects are hidden, analysis produces only the summary. Hiding a section does not delete its data.

Each extracted object must point to an utterance and a matching quotation. Resona rejects evidence that does not match the transcript. Type and title matching across the current library reduces repeated objects, but paraphrases can still produce duplicates. Add a surname or other detail to distinguish people with the same name. Reanalysis preserves existing identifiers, links and manual edits to the summary.

Long transcripts are sent in chunks of roughly 24,000 characters. When objects are enabled, analysis also receives up to 100 custom type names, up to 60 relevant object titles from visible sections, and the recording date. You can edit the summary prompt in AI settings; extraction instructions are applied separately. **Check** sends a short provider test without your recordings. Available providers include OpenAI, OpenRouter, DeepSeek and Polza AI.

## Long recordings and recovery

Resona saves 30-second FLAC segments while recording; they are encrypted when local encryption is enabled. A user pause is removed from the audio timeline; the calendar keeps the session's actual start and end times.

If all active sources stay quiet for a while, Resona asks whether to continue. **Continue** resets the timer; **Stop** saves the meeting. Recording continues if you do not answer. Choose 2, 5, 10 or 15 minutes, or turn the reminder off. The default is 5 minutes. Resona prevents automatic sleep during recording, but closing a laptop lid, a disconnected device or a full disk can still interrupt it.

Meetings and voice notes are transcribed after recording stops. During long dictation, saved segments are processed locally and the final text is inserted after stopping. If recognition crashes, Resona retries the last segment once on the CPU. You can restart transcription from the recording details.

Resona processes overlapping audio segments and looks for pauses at their boundaries. Silero VAD skips silence. The silence reminder works without it. Microphone and system tracks are recognized separately. Optional Sortformer estimates changes of voice in system audio and imports. The transcript labels the source and does not assign participant numbers. Speaker playback can also leak into the microphone track.

## Remove downloaded models or the app

Open **Settings → Voice → Model storage → Remove all** to move every downloaded model to the trash. Recordings, transcripts and settings remain. Finish recording, processing, downloads and sync first. You can download models again.

The Windows EXE uninstaller removes the current user's models while retaining the library and settings; updates preserve models. For a portable ZIP copy, remove models inside Resona before deleting the app folder. On Mac, **Settings → Voice → Remove Resona and models** moves the installed `/Applications/Resona.app` and its models to the trash after confirmation, then closes the app. The library remains. Dragging only Resona.app to the trash in Finder while the app is closed leaves the models on disk. Empty the trash to reclaim space.

## Keep data local or connect GitHub

A clean installation on Mac or Windows starts with an unencrypted local library. Resona uses ordinary JSON and FLAC files, without `master.key` or a request to the system keychain. Anyone who can read the library folder can read recordings, settings, saved API keys, GitHub token and archive passphrase, sync state and audio.

To protect the library, open **Settings → Data → Encrypt**. Resona generates a random encryption password and encrypts existing and new data, including recordings, settings and entered API keys, GitHub token and archive passphrase, sync state and audio. It protects the password with Mac Keychain or Windows DPAPI. If needed, macOS asks for your account password. Resona never sees it. Your library normally opens automatically. Allow enough free disk space for another copy of the library during the change. Turn off **Markdown copies** before enabling encryption.

After encryption is enabled, use **Copy password** in **Settings → Data** and save it in a password manager. The button remains available in settings. The clipboard copy is cleared after one minute if it has not changed. If system protection is unavailable, for example on a new device, choose **Use saved password** on the lock screen and paste the saved password. Then open **Settings → Data → Save on device**. If you lose both the saved password and access to system protection, Resona cannot recover your data.

Disabling protection after confirmation decrypts the data and removes the key. A library protected by the operating system in 0.1.16 keeps its existing protection, and its password can also be copied. GitHub archive encryption is configured independently of local protection. Resona 0.1.16 cannot read an unencrypted 0.1.17 library.

Enable **Settings → Data → Markdown copies** to create unencrypted Markdown files under **Objects**, grouped by type. Use **Open folder** to find them. Each file has YAML fields for type, aliases and links, followed by its title and description. Only saved items are exported. Edit them in Resona. The app replaces external changes and removes its generated copies when you switch the setting off.

Sync is not part of first-run setup. To connect it later, open **Settings → Sync → GitHub**. Use one separate private repository for your recording archive. This archive is separate from the public Resona download channel.

1. Create an empty private repository on GitHub.
2. Create a fine-grained personal access token. Under **Repository access**, choose **Only select repositories** and select only your private archive. Give **Contents → Read and write** permission. **Metadata** is added automatically; other permissions are not needed.
3. In Resona, select **New archive**, paste the repository URL or `owner/repo`, and enter the token. Archive encryption is on by default and a key is generated for you. Use **Copy key** and save it in a password manager. The copy is available on the clipboard for one minute.
4. Choose whether to enable **Auto-sync every 2 minutes** and **Include audio**. **Test connection** checks access without uploading recordings. Press **Connect and sync** to save the connection and start exchanging data.
5. On another computer, select **Existing archive** and enter the same repository, a token with access to it, and the archive encryption key. Match the audio setting if you want to restore sound as well as text. The local library can already contain recordings: the first sync combines both libraries and keeps divergent versions separately. An empty local library receives the archive; an initialized empty archive receives local recordings. Models and provider keys are configured separately on each computer.

The question-mark controls beside Repository and Token open the relevant GitHub pages and explain the required settings. Once connected, use **Sync** or **Save and sync** in this panel, or the sync button next to the status in the bottom right. Hover over the status for details. The status shows the transfer stage, last sync time, received records and sent records. When enabled, automatic sync checks at startup and every two minutes, skipping checks during recording or processing.

Encryption is chosen before connecting and cannot be changed while connected. Turning it off makes archive contents readable to anyone with repository access. **Disconnect** asks for confirmation, removes the local token and archive key, and leaves recordings on the computer and GitHub. Simultaneous edits can produce two versions of a recording; previous remote versions remain in Git history. See the [archive format and sync details](sync/README.md).

Removed objects and tasks are archived during sync. Removing an object from a recording keeps that recording and its audio; removing a standalone card keeps its deletion marker. Old versions from another device cannot return the removed occurrence to the active list, and concurrent object edits remain in the archive. Other occurrences with their own source recording or object ID stay active. All devices need a current version of Resona for this behavior. The archive uses the same encryption key; a local agent can read deleted snapshots with `node sync/read.mjs --repo ./library-clone --archived-objects`. There is no restore or purge control in the app.

Local speech models process audio on the device. OpenAI transcription sends audio segments to OpenAI. AI edits, analysis, chat and cloud summaries send the relevant text to the selected provider. Sync uploads text and metadata, plus audio only when you enable it. Provider API keys and the GitHub token stay on the device.

## Update Resona

Click **?** in the bottom right and select **Check for updates**. You can also use the menu bar or tray icon. Releases are published at [Resona releases](https://github.com/davidyich/resona/releases). Downloads and update checks do not require a GitHub token or GitHub CLI.

The update window shows changes and package size. Press **Download**. Resona checks the size and SHA-256 and verifies the package again before opening it. Stop recording and wait for processing to finish first. Opening the package closes Resona.

On a Mac, choose **Open disk image**, move Resona to Applications and confirm replacement. On Windows, choose **Run installer** and follow its steps. For a portable copy, choose **Open archive**, extract the complete folder into a new location and start Resona from there. Recordings and models are stored separately from the app. You can also download the appropriate package directly from the release page and follow [Installation](INSTALL.md).
