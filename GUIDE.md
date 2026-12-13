# Using Resona 0.1.15

[Русский](GUIDE.ru.md) · [Installation](INSTALL.md) · [Установка](INSTALL.ru.md)

## Get started

Resona records meetings, voice notes and dictation on Windows and macOS. A new installation opens in English with a blue accent, the Clean style and glass effects turned off. Change the language and appearance in Settings. Existing preferences are kept when you update.

First-run setup covers access, your dictation shortcut and speech models. You can edit the shortcut before finishing setup or change it later in **Settings → Shortcuts**. Sync is optional and is configured later in **Settings → Sync → GitHub**.

On Windows, allow microphone access for desktop apps in system privacy settings. This is a shared Windows setting rather than a separate permission for Resona. System audio uses WASAPI. Play sound and make a short test recording to check the selected source. Windows may prevent dictation from inserting text into an app running with higher privileges.

On a Mac, allow the microphone, Accessibility for dictation insertion, and Screen & System Audio Recording for meeting audio. Resona saves audio, not screen images. **Settings → Access** opens the relevant system settings and provides checks. After changing access, restart Resona if macOS asks you to. If you use Fn for dictation, set the Fn or Globe key action to **Do Nothing** in macOS Keyboard settings.

Choose speech models and confirm the download size with **Download**. You can skip model setup, cancel a download, or return to **Settings → Voice**. Local models need no API key. Model downloads show progress and speed, and Resona checks their size and SHA-256. The **Check** button beside a model tests a built-in synthetic phrase. Checking OpenAI API sends that test phrase to OpenAI.

## Record a meeting or note

Choose **Meeting** or **Note** at the bottom of the sidebar and press **Record**. For a meeting, open the audio-source control to choose **Entire computer** or specific apps. Enable the microphone to capture your voice. App audio is mixed into one track, with your microphone on a separate track. For a voice note, use the microphone control to choose your input. The microphone choice is shared by recording and dictation.

While a meeting is recording, type its name in the recording panel. Changes are saved as you type or leave the field. You can rename a saved recording in its details. If a recording still has its default name, AI analysis can replace it with a short title based on the transcript. A title you entered yourself is kept.

**Pause** stops both tracks until **Resume**. **Stop** saves the recording and starts transcription if automatic transcription is enabled. Hover over the recording controls to see their keyboard shortcuts. Assign meeting start, pause and stop shortcuts in **Settings → Shortcuts**.

Use the arrows at the top right to switch to the compact panel. Drag it by its grip, use the pin to keep it on top, and use the arrows to return to the library. Recording continues while the library is hidden. Clicking the menu-bar or tray icon hides or restores the current window. Its context menu provides recording controls and **Quit**.

## Import and transcribe

Drop files into the window or press **Import** in **All recordings**. Files imported while the **Notes** filter is selected become voice notes. Otherwise they become meetings. Supported files include WAV, MP3, WebM, M4A, AAC, FLAC, AIFF, Telegram OGG or Opus voice messages, and videos with audio. Resona extracts the first audio track from a video.

Select several files at once or add more during an import. Resona processes them in order. The queue shows the current file, its position and transcription progress. If automatic transcription is off, press **Transcribe** in the queue after import.

**Stop** cancels the current operation and removes pending files from the queue. Original files and recordings already imported are kept. Restart cancelled transcription from the recording details. If file reading was cancelled before import finished, add that file again.

Open a recording and press **Transcribe** to process it individually. Resona notifies you when the transcript is ready. In the recording details, choose a track, adjust playback speed, or click an utterance to play from that point. You can edit the transcript and notes, copy their text, and run AI analysis from the same view.

## Dictate into another app

On Windows, put the cursor in a text field and press **Alt+D** once. Release the keys, speak, then press **Alt+D** again to stop. Windows dictation uses this start/stop behavior for your chosen shortcut. If you already configured another shortcut, updating Resona keeps it.

On a Mac, hold **Fn**, speak, then release it to finish. For hands-free dictation, hold Fn, press Space, then release both keys. Press Fn again to stop. If your chosen shortcut already contains Space, use Enter for hands-free mode. The current combinations are shown in **Settings → Shortcuts**.

The panel at the bottom of the screen shows microphone activity and recognition progress. After stopping, Resona inserts the result into the focused text field when possible. If focus changed or insertion failed, the text is kept in **Dictations**. Click the text to copy a paragraph, or use **View** to open its player and editor. **Dictate here** lets you check the microphone and model without a global shortcut.

## Teach Resona your vocabulary

Open **Settings → Vocabulary**. Enter the desired spelling, such as GitHub, and recognition variants separated by commas. You can paste several lines. In **Voice sample**, press **Speak** to record up to three seconds; the local model fills in the recognized variant.

Review the variants, press **Add**, then **Save**. The pencil opens an existing entry for editing while preserving a draft for a new word. Vocabulary rules apply to new transcription and retranscription on that device.

## Search and chat

Press **⌘K** on a Mac or **Ctrl+K** on Windows. Search finds words in titles, notes, transcripts and objects without an API key. **Settings → Sections** lets you hide sections and reorder the sidebar by dragging the grips. Hidden Dictations are excluded from search and chat; the dictation shortcut still works.

To use chat, enable it in **Settings → AI**, choose a provider and model, save an API key, then switch from search to **Assistant**. Mention a project, person or distinctive phrase to help find relevant recordings. The assistant shows sources below its answer, which you can open. Chat stays in memory until you clear it or quit.

The chat provider receives your question, up to six recent messages of up to 1,000 characters, and up to eight matching excerpts of up to 800 characters with their titles. It does not receive your entire library for each question.

With the relevant sections enabled, ask the assistant to create a task, project or term. **Review and add** opens an editable draft. Nothing is added until you confirm it.

## Plan in the calendar

Switch between day and week views. The date arrows move through periods; click the date to choose another day. A recording with an audio icon opens the meeting. In week view, choose the date above a column for that day's summary. A local summary collects key phrases, notes and tasks. A provider key enables an AI summary. Summaries are saved as notes.

Press **Event** to plan a meeting. Events do not start recording automatically. For a series, choose its frequency, interval, and end date or number of occurrences. You can select several dates in a month or combinations such as the last Monday and Friday of every second month. A date missing from a month is skipped. Edit one occurrence or the whole series. Calendar events stay on the device.

## Work with tasks and objects

Tasks have a checkbox beside their editable title. Add a description, date, duration, priority, assignee and tags. Separate tags with commas or Enter. Click a tag to filter the list. Use the project filter or a project chip to see related tasks. In the calendar, open **Unscheduled** and drag a task to a time slot.

In **Projects and relations**, search for an existing object or type a name to create one. Narrow the choices by type. New related objects stay in the draft until you press **Save** or **Add**. **Cancel** discards your unconfirmed edits. A task extracted from a recording shows its source in a separate read-only block.

Enable **Objects** in **Settings → Sections**. The available types include people, projects and terms, and you can create your own type. Type names are matched without regard to case or extra spaces. A custom type remains available while at least one object uses it. Facts are no longer created by default; existing facts remain accessible. Tasks use one object type, with completion handled by their checkbox.

Use the timeline, cloud or graph and filter by type or text. Opening an object shows a wide detail view with its relations and sources. Click a related object or neighboring graph node to continue exploring. Use **Back** and **Forward**, the mouse's extra navigation buttons, **⌘[ / ⌘]** on a Mac, or **Alt+Left / Alt+Right** on Windows to move through object history. Sources are listed separately from graph connections. Open a source or quotation to return to its recording.

## Review AI results

In **Settings → AI → Tasks and objects**, choose **Do not extract**, **Review first**, or **Automatic**. Review is the default. Start **AI analysis** from a recording, or enable automatic analysis after transcription. Automatic analysis is initially off and does not process dictations.

In **Suggested objects**, filter by type, click cards, drag across cards with the left mouse button, use Shift for a range, or select all visible items. Selection also works with the keyboard. **Add** saves the selected items and removes the remaining suggestions. **Reject all** asks you to confirm. **Cancel** or closing the window keeps the suggestions for later; reopen them with **Suggestions** in the recording.

Analysis produces a summary and extracts explicit assignments, people, projects and specialist terms from enabled sections. It does not turn every idea into a task. A quoted urgent instruction or near deadline can give a task **Elevated** priority; you can change the priority yourself. If both Tasks and Objects are hidden, analysis produces only the summary. Hiding a section does not delete its data.

Each extracted object must point to an utterance and a matching quotation. Resona rejects evidence that does not match the transcript. Type and title matching across the current library reduces repeated objects, but paraphrases can still produce duplicates. Add a surname or other detail to distinguish people with the same name. Reanalysis preserves existing identifiers, links and manual edits to the summary.

Long transcripts are sent in chunks of roughly 24,000 characters. When objects are enabled, analysis also receives up to 100 custom type names, up to 60 relevant object titles from visible sections, and the recording date. You can edit the summary prompt in AI settings; extraction instructions are applied separately. **Check** sends a short provider test without your recordings. Available providers include OpenAI, OpenRouter, DeepSeek and Polza AI.

## Long recordings and recovery

Resona saves encrypted 30-second FLAC segments while recording. A user pause is removed from the audio timeline; the calendar keeps the session's actual start and end times.

If all active sources stay quiet for a while, Resona asks whether to continue. **Continue** resets the timer; **Stop** saves the meeting. Recording continues if you do not answer. Choose 2, 5, 10 or 15 minutes, or turn the reminder off. The default is 5 minutes. Resona prevents automatic sleep during recording, but closing a laptop lid, a disconnected device or a full disk can still interrupt it.

Meetings and voice notes are transcribed after recording stops. During long dictation, saved segments are processed locally and the final text is inserted after stopping. If recognition crashes, Resona retries the last segment once on the CPU. You can restart transcription from the recording details.

Speech is processed in overlapping parts, with boundaries chosen near pauses. Install Silero VAD to skip silence during transcription; the recording-time silence reminder works without it. Microphone and system tracks are recognized separately. Optional Sortformer estimates speaker changes in system audio or imported files, without identifying people. Overlapping speech, noise and long gaps can affect speaker labels. Speaker playback can also leak into the microphone track.

## Keep data local or connect GitHub

Recordings, private settings and API keys are encrypted locally with AES-256-GCM. The main encryption key is protected through the operating system's secure storage. Resona also remembers the interface language, setup progress and appearance separately so it can draw the startup screen. Models are stored separately from recordings and use Resona's own model storage.

Sync is not part of first-run setup. To connect it later, open **Settings → Sync → GitHub**. Use one separate private repository for your recording archive. This archive is separate from the public Resona download channel.

1. Create an empty private repository on GitHub.
2. Create a fine-grained personal access token. Under **Repository access**, choose **Only select repositories** and select only your private archive. Give **Contents → Read and write** permission. **Metadata** is added automatically; other permissions are not needed.
3. In Resona, select **New archive**, paste the repository URL or `owner/repo`, and enter the token. Archive encryption is on by default and a key is generated for you. Use **Copy key** and save it in a password manager. The copy is available on the clipboard for one minute.
4. Choose whether to **Include audio** and enable **Auto-sync every 2 minutes**. **Test connection** checks access without uploading recordings. Press **Connect and sync** to save the connection and start exchanging data.
5. On another computer, select **Existing archive** and enter the same repository, a token with access to it, and the archive encryption key. Match the audio setting if you want to restore sound as well as text. Models and provider keys are configured separately on each computer.

The question-mark controls beside Repository and Token open the relevant GitHub pages and explain the required settings. Once connected, use **Sync** or **Save and sync** in this panel, or the sync button beside the sidebar settings button. Hover over the sidebar status for details. The status shows the transfer stage, last sync time, received records and sent records. When enabled, automatic sync checks at startup and every two minutes, skipping checks during recording or processing.

Encryption is chosen before connecting and cannot be changed while connected. Turning it off makes archive contents readable to anyone with repository access. **Disconnect** asks for confirmation, removes the local token and archive key, and leaves recordings on the computer and GitHub. Simultaneous edits can produce two versions of a recording; previous remote versions remain in Git history. See the [archive format and sync details](sync/README.md).

Local speech models process audio on the device. OpenAI transcription sends audio segments to OpenAI. AI edits, analysis, chat and cloud summaries send the relevant text to the selected provider. Sync uploads text and metadata, plus audio only when you enable it. Provider API keys and the GitHub token stay on the device.

## Update Resona

Use **Settings → ? → Check for updates** or **Check for updates** in the menu-bar or tray menu. Releases are published at [Resona releases](https://github.com/davidyich/resona/releases). Downloads and update checks do not require a GitHub token or GitHub CLI.

The update window shows changes and package size. Press **Download**. Resona checks the size and SHA-256 and verifies the package again before opening it. Stop recording and wait for processing to finish first. Opening the package closes Resona.

On a Mac, choose **Open disk image**, move Resona to Applications and confirm replacement. On Windows, choose **Run installer** and follow its steps. For a portable copy, choose **Open archive**, extract the complete folder into a new location and start Resona from there. Recordings and models are stored separately from the app. You can also download the appropriate package directly from the release page and follow [Installation](INSTALL.md).
