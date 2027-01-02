# Using Resona 0.3.8

[Русский](GUIDE.ru.md) · [Installation](INSTALL.md) · [Установка](INSTALL.ru.md)

## Get started

Resona starts in Russian on a Russian-language system and in English elsewhere. By default, the theme follows the system, the accent is blue and transparency is off. Change the theme, accent, transparency or language under **Settings → Appearance**. Speech language is a separate setting. **Translucency** also applies to the compact recorder, dictation indicator and pop-ups. Background blur depends on system support and transparency settings. On Mac, the Dock icon follows the selected theme.

To type by voice, choose **Dictation only** on first launch. This turns off meeting recording, voice notes, Calendar, Tasks, advanced objects, and Dictionary. Enable any of them later under **Settings → Features**. If you already use Resona, go to **Settings → System → Step-by-step setup → Dictation**.

1. On Mac, grant microphone access when asked. **System default** is selected on the microphone step unless you already chose a device. Click **Test microphone** and say a few words. The check saves no audio.
2. On Mac, choose **Set up later** to dictate in Resona only. For automatic insertion into other apps, read [why Resona asks to control your Mac](#permission-to-control-your-mac). If you grant access, return to Resona and set up your shortcuts. The guide remembers your step if you restart.
3. Confirm the model and download size. **GigaAM v4** is the default for Russian. If the model is already on your device, click **Next**.
4. Click **Dictate**, say a short phrase and click **Finish**. Recording stops automatically after 15 seconds. The text appears here and the recording is saved in your library.

For recording conversations, choose **Dictation and meetings**. To test other participants’ audio separately, go to **Settings → System → Step-by-step setup → Meeting audio**. Change dictation and meeting shortcuts together in **Settings → System → Keyboard shortcuts**. Sync is configured separately in **Settings → Data → Sync → GitHub**.

On Windows, choose a microphone or keep **System default**. Reinstalling the app keeps your profile.

On Windows, **Settings → System → Check audio** checks the microphone and system audio without saving a recording. If both work, leave Windows settings as they are. If the microphone is unavailable, enable microphone access for desktop apps through the offered system-settings link. This is a shared Windows setting; Resona may not have a separate entry. System audio uses WASAPI and needs no screen-recording permission. If it is silent, play music; if the source cannot open, check the Windows output device in Sound settings. Windows may prevent dictation from inserting text into an app running with higher privileges.

On a Mac, the microphone captures your voice. **Screen & System Audio Recording** captures other participants’ audio. Resona saves only the audio. Check access in **Settings → System**. If you use Fn for dictation, set the Fn or Globe key action to **Do Nothing** in macOS Keyboard settings.

If macOS blocks the app from opening, see [Opening Resona for the first time](INSTALL.md#gatekeeper). Allowing Resona to open does not give it permission to control other apps.

If access appears to be on after an update but Resona can’t use it, check that you opened the copy in Applications and ejected the installer disk. macOS may remember a grant for an older signature. In the setup guide, go to the affected permission, choose **Reset permission…** and confirm with **Reset and request**. Resona checks again and resets only its own permission for that section if access is still denied. Restart the app if macOS asks.

Choose speech models and confirm the download size with **Download**. You can skip model setup, cancel a download, or return to **Settings → Voice**. Local models need no API key. Model downloads show progress and speed, and Resona checks their size and SHA-256. The **Check** button beside a model tests a built-in synthetic phrase. Checking OpenAI API sends that test phrase to OpenAI.

## Import a library from Electron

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

## Record a meeting or note

Choose **Meeting** or **Note** at the bottom of the sidebar and press **Record**. For a meeting, open the audio-source control to choose **Entire computer** or specific apps. Select **System default**, choose a specific microphone, or select **Do not use microphone** for meetings. App audio is mixed into one track, with your microphone on a separate track. For a voice note, use the microphone control to choose your input. The microphone choice is shared by recording and dictation. Use **Settings → Features → Recording modes** to enable meetings and voice notes independently. The mode picker appears when both are enabled, and previous recordings stay in your library.

When you start recording, the sidebar panel or compact window expands and the app icon changes. On Windows, the taskbar icon turns red during recording in either view. Type a title and press Enter to move to the notes field. You can switch between windows. Resona saves the title and notes as you type. Notes can contain up to 12,000 characters. Type `@` in either window to find an object, another meeting or a voice note. Select a result with the arrow keys and press Enter. After recording, open the **Note** tab and click the name to follow the link.

The title and notes scroll together. Attachments and recording controls stay in place. Drag the bottom-right corner of the compact window during a meeting. Resona remembers the size for your next recording on this computer.

Drag a file onto the panel, paste a file or screenshot, or click **Attach** at the bottom right. Click **+N** to see all attachments. Press Esc or click the × at the top right to return to your notes. Each recording can hold up to 20 files of 32 MB each. Hover over a thumbnail and click its × to remove that attachment. Once you stop, open **Objects** in the recording. Your files and the HTTP and HTTPS links in your notes appear there automatically, even with object extraction disabled. Images appear as thumbnails. Open a file card to save a copy.

The **Note** tab shows your notes separately from the summary. The title, notes and explicit spoken requests about the analysis supplement the base analysis. For example, ask to highlight risks and still get your usual summary. Resona excludes file contents and linked page contents from the request. Long recordings may require an extra request to combine partial summaries.

Click a saved recording title to rename it. Press Enter to save or Escape to cancel. Transcribe, AI analysis and Delete are next to the date. AI can replace the default title and keeps any title you entered yourself.

**Pause** stops both tracks until **Resume**. **Stop and save** saves the recording and starts transcription if automatic transcription is enabled. Hover over the recording controls to see their keyboard shortcuts. Assign meeting start, pause and stop shortcuts in **Settings → System**.

To cancel a recording, click the × at the top and confirm with **Discard**. Resona removes the audio, notes and attached copies without transcription or analysis. Your original files stay in place. **Keep** returns to the recording. Stopping or discarding restores the panel to its previous size.

On Windows, drag the space between the title and the buttons at the top right to move the library window. Double-click this area or click the square to maximize the window. Repeat either action to restore the previous size. Use **Ctrl + Plus** and **Ctrl + Minus** to scale the interface without resizing the window. **Ctrl + 0** restores 100%. Resona saves the scale on this device.

Use the arrows at the top right to switch to the compact panel. A small progress indicator appears above the panel, or below it if there is not enough room. To stop transcription or analysis, hover over the indicator here or in the library status bar and click the square. Your audio, notes and any previous transcript stay intact. Drag the panel by its grip, or by the top row while recording. Use the pin to keep it on top and the arrows to return to the library. Recording continues while the library is hidden. Clicking the menu-bar or tray icon hides or restores the current window. Its context menu provides recording controls and **Quit Resona**, which exits the app. In **Settings → System → App behavior**, choose **Hide in tray** (Windows), **Hide in Menu Bar** (Mac), or **Quit the app** when closing the window. On Mac this choice also applies to ⌘Q. With **Hide in tray** selected, closing the library sends a Windows notification. Click it to reopen Resona. **Open Resona at login** is off by default. Your system may ask for permission when you turn it on.

During recording, click the audio icon next to the close button. In a meeting you can switch microphones, turn the microphone off, or choose **Entire computer** or one or more apps. Click **Done**. If an app has several windows, their audio may be captured together. For voice notes, you can switch microphones. Changes apply to the current recording only.

Click **Edit** in the **Note** tab to edit formatted text and tables directly. Select text to apply bold, italics, inline code or a heading. Press F2 to focus the formatting menu. Type `/` at the start of a paragraph to insert a block or `@` to link an object, a meeting or another note. Use the arrow keys and Enter to choose an option. To move a block, drag its handle or press Alt+Up or Alt+Down.

Click a table cell and start typing. Use Tab and Shift+Tab to move between cells. Use the table toolbar to add or remove rows and columns. Press F2 while in a cell to focus the toolbar. Resona saves the note as Markdown. Click **Preview** to follow a link to a recording.

The `@` picker searches meetings, voice notes and objects. Keep typing to filter, then use the arrow keys and Enter or scroll the results. Dictations are excluded. Internal links appear as chips with the type icon. Click the six-dot block handle to insert above or below, duplicate or delete a block. Drag the handle to move it. **Insert block above** and **Insert block below** show all eight block types at once, including paragraph, heading, bullet list, numbered list, task list, quote, code block and table.

To edit a UTF-8 Markdown attachment, open its file card, click **Open**, and save your changes in the editor. Resona saves to the library copy. Use **Save as…** to export that copy.

## Import and transcribe

In **Settings → Voice**, download multiple models and choose separate defaults for meetings and dictation. GigaAM v4 is the default for Russian speech, including automatic detection with the Russian interface. You can choose a different model. Try Whisper Turbo for English meetings. Whisper Large v3 supports multilingual recordings. Whisper Small uses less storage. If you already use an installed copy of GigaAM v3, it stays active until you select another model. You can remove the old file under **Local models**. Once you switch, you can’t reselect v3.

GigaAM v4 on Windows uses Vulkan by default. With an NVIDIA driver, open **Settings → Voice → Additional features → NVIDIA CUDA** to download acceleration for meetings and notes. The download is about 827 MB and requires 2 GB of free space to install. The package stays on this computer. For long meetings, GigaAM v4 can use CUDA for recognition and speaker separation. If CUDA is unavailable, Resona tries Vulkan, then the CPU. Short Windows dictations use the CPU by default.

GigaAM v4 can process several parts of a long meeting at once on Windows. The number depends on available memory and processor resources. Hover over the status bar to see the current device. In Resona Test, open **Settings → Testing → Last GigaAM v4 transcription** for the audio duration, elapsed time and device. Hover over the time to see how long Resona spent detecting speech, separating speakers and transcribing audio. The tooltip also shows how many fragments ran at once, memory use and total encoding and decoding time. These tasks can overlap, so adding their times can give a longer duration than the actual wait. The app keeps these figures until you quit.

For compact offline dictation, choose **Settings → Voice → Dictation → Telegram TinyASR** and confirm the 39 MB download. Resona downloads the recognizer, Silero VAD and TinyLID together from Hugging Face. Recognition runs on the CPU. No Telegram account is needed and the recognizer sends no audio to Telegram. If you enable cloud text cleanup, the usual text sharing settings still apply.

Use **Settings → Appearance** to change the interface language. Choose Russian, English, Spanish, Brazilian Portuguese or Simplified Chinese.

In **Settings → Voice → Input and language**, open **Speech language**. Check one or more languages and click **Save**. This selection applies to dictation, meetings and voice notes. Choose Russian, English, Ukrainian, Chinese, Spanish or Portuguese. In **Auto-detect** mode, Resona suggests models based on the interface language.

For Telegram TinyASR, automatic detection starts with all three languages in its package checked. Uncheck Ukrainian to limit TinyASR to Russian and English. If you previously selected only Russian, check English too. Choose **Auto-detect** to restore all languages in the model. With several languages checked, other local models use their own automatic detection.

Resona suggests models that support all selected languages. With a Russian interface and Russian and English checked, GigaAM v4 comes first. For Spanish, Portuguese or Chinese, alone or with English, try Cohere Transcribe 2 Nano for dictation (528 MB) and Whisper Turbo for meetings. For Ukrainian or Russian with Spanish, Resona suggests Parakeet Ultra for dictation. “Different model” means that your current dictation model does not cover that language. Each new download needs your confirmation. Installed models remain under **Local models**. Whisper Large v3 is available only for meetings and notes.

Automatic detection selects one language per audio window. Short or mixed-language phrases can still be misidentified within the selected set. Use **Test** under **Local models** to try a built-in sample in Russian or English. See the [dictation comparison](docs/speech-benchmarks.md).

Use **Delete** next to a downloaded model to remove it. You can download it again later.

**Local models** lists installed models first. To install a model from the **Dictation** or **Meetings and notes** list, select it, check the download size and click **Download**. Once the download finishes, the model is selected. Click **Save** to make it the default. If you cancel the download or it fails, your previous selection stays in place.

Open the dictation picker to compare the time needed to recognize one minute of speech and the error rate. Lower values are better. The recommendation comes first and Telegram TinyASR comes second when compatible. In a Windows comparison of three models with Russian fixed, TinyASR took about 0.53 seconds per minute of speech, GigaAM v4 took 1.88 seconds and Parakeet Ultra took 3.17 seconds. The picker identifies the sample language and the reference device. Compare times within the same device and mode. Whisper Small and Turbo use fixed-language Apple M5 measurements. Handy results use a Ryzen 4750U. Results are built into the app and require no local benchmark. [How we measured accuracy and speed](docs/speech-benchmarks.md).

Drop files into the window or press **Import** in **All recordings**. Files imported while the **Notes** filter is selected become voice notes. In **All recordings**, files become meetings if enabled, or voice notes if that is the only mode enabled. Recording filters appear according to the types present; **All** appears when there is more than one type. Search appears after the first recording. Supported files include WAV, MP3, WebM, M4A, AAC, FLAC, AIFF, Telegram OGG or Opus voice messages, and videos with audio. Resona extracts the first audio track from a video.

Select several files at once or add more during an import. Resona processes them in order. The queue shows the current file, its position and transcription progress. If automatic transcription is off, press **Transcribe** in the queue after import. The **Imported** label in the list distinguishes these files from recordings made in Resona. Click the error icon to see the issue for each file. If the audio was saved, **Retry** transcribes it without importing a second copy.

**Stop** cancels the current operation and removes pending files from the queue. Original files and recordings already imported are kept. Restart cancelled transcription from the recording details. If file reading was cancelled before import finished, add that file again.

Open a recording and press **Transcribe**. With multiple models installed, use the arrow next to the button to choose a model for one recording or queue. This leaves your default unchanged. Transcribing again requires confirmation and only replaces the current text after a successful run.

Click a timestamp to play from that point. You can select a track and adjust playback speed. Edit the text directly in the paragraph. Esc cancels the current field edit. Use **Save**, ⌘Enter on Mac or Ctrl+Enter on Windows to save changes. Timestamps are preserved. You can also edit notes, copy text and run AI analysis here.

Enable **Settings → Analysis → Chat alongside search**, select a model and enter its key. In a recording, choose **Note → Edit with AI**. The chat opens with a mention of the recording and a starter prompt. Describe what to change or add and send the request. The assistant provider receives your request, draft, recording notes, transcript and any extra sources you select. Review the reply in chat, choose **Apply to draft**, then **Save**. The note stays unchanged until you apply the edit.

**All recordings** shows a title and a short description for each recording. AI analysis generates the description alongside the notes when analysis is enabled. Click the description below a recording's title to edit it directly; your version is kept during later analysis. Older recordings show a short excerpt until a description is saved. Click the date to open the calendar picker directly. Daily summaries have a **Content** tab, with their source meetings at the bottom of the note.

Imported recordings have an **Imported** tag next to their type. Hover over the tag, or focus it with the keyboard, for details. If reading the file produced an error, the tooltip explains that some audio may be missing. Calendar cards use a file import icon for these recordings.

## Dictate into another app

If Resona cannot find the selected model when you start dictating, click the system notification to open the picker in **Settings → Voice → Speech models → Dictation**. Choose a model and confirm the download. If you dismiss the notification or turn notifications off, a colored dot beside **Voice** stays until the selected model is available. The hint is stored only on this device.

On Windows, put the cursor in a text field, hold **Ctrl+Win**, speak and release either required modifier to finish. For hands-free dictation, press **Alt+D**, release the keys, speak and press **Alt+D** again to stop. Hold and hands-free shortcuts are independent and configurable in **Settings → System**. Older Windows defaults, Alt+D and F8, migrate to this pair; other saved shortcuts stay. Choices made in the new two-shortcut setup survive later starts.

You can switch windows while dictating on Windows and Mac. Before you stop, click the field where you want the text. For example, start in Zoom, look at a design in Figma, return to the Zoom chat and click the message box. Press **Alt+D** again on Windows or release **Fn** if you’re holding it on Mac. Keep that field focused until the text appears. If you switch fields after stopping, you can copy the full text from **Dictations**.

On Windows, **Inserting…** means Resona is waiting to deliver the text. **Text sent** means Windows accepted the input command. Resona does not read the contents of the other app to check what appeared. If the panel says **Not inserted**, check the field before copying the saved text from **Dictations**. **Saved** alone confirms that Resona kept the transcript.

On a Mac, hold **Fn**, speak, then release it to finish. For hands-free dictation, press **Fn+Space** and release both keys. Press **Fn** or **Fn+Space** again to stop. Configure hold and hands-free separately in **Settings → System**. The same shortcut cannot be assigned to both modes or to a meeting action.

You can dictate into another app while recording a meeting. If the meeting microphone is off, use the usual dictation shortcut in the selected field. Resona opens the microphone just for dictation. The meeting keeps only system audio, and you can pause or stop either recording independently.

If a meeting or voice note is already using the microphone, dictation takes a copy of that microphone stream. Pausing or stopping the main recording also ends that dictation.

The panel at the bottom of the screen shows microphone activity and recognition progress. After stopping, Resona inserts the result into the focused text field when possible. If focus changed or insertion failed, the text is kept in **Dictations**. Click the text to copy it, or use the playback control to listen when audio is available. **Dictate** lets you check the microphone and model without a global shortcut. If the model detects no speech, the panel shows **No speech detected**.

Under **Settings → Voice → Dictation insertion**, choose **Instantly** or **Gradually, letter by letter**. By default, Resona pastes the finished text in one operation. The setting controls insertion speed. Recognition takes the same time. Gradual insertion stops if you type or switch fields. The complete text remains in **Dictations**.

To add another phrase in ChatGPT or another editor, leave the cursor in the same field and use the dictation shortcut again. On Mac, hold **Fn** again. Resona checks for the same field if the app redraws it. It pastes multiline text on Mac in one operation so that Return won’t send the message. On Windows, Resona briefly waits for focus to return. If the editor is still opening or Resona can’t confirm the original field, copy the text from **Dictations**.

In **Settings → Analysis → Dictation cleanup**, enable **Polish dictation with AI** to correct punctuation and small recognition errors. Cleanup is off by default. Choose a provider and a fast model, enter your API key and click **Test** to measure response time on a sample phrase. Save the settings to use it for dictation.

Use **Dictation prompt** to customize corrections. The provider receives the prompt and the dictated text. The original stays in **Dictations**. Resona waits up to one second and inserts the uncorrected text if the response is slow, fails or does not pass validation. Dictations longer than 2,000 characters or 300 words skip cleanup. Provider charges apply.

### Permission to control your Mac

**Control your Mac and all apps** describes what the permission allows. This broad access lets an app see windows and keystrokes. Resona uses it for dictation in other apps. It detects your global shortcut, identifies the focused text field and inserts the text there. The warning alone does not mean someone has connected to your Mac remotely.

In macOS 27.3 and later, look for **System & App Protection Override**. While Resona listens for your shortcut, macOS may show a [persistent activity indicator](https://support.apple.com/en-us/148830) even when you’re silent. You can change how it appears in System Settings. In macOS 27.0–27.2, look for **Device Control and Data Access**. Earlier versions call it **Accessibility**.

**How to hide the large indicator and keep dictating**

In macOS 27.3, go to **System Settings → Privacy & Security → System & App Protection Override**. Click **ⓘ** next to **Resona**, turn off **Live Activity** and click **Done**. Enter an administrator password if prompted.

Resona keeps its permission. A smaller icon may remain in the menu bar. This setting applies to each app separately. If another app triggers the Live Activity, Resona may still appear in its list.

**How to use Resona without this access**

1. Choose **Set up later** during setup. In Resona, go to **Settings → System** and turn off **Dictation in any app**. Resona will stop listening for dictation shortcuts.
2. If you already granted access, go to **System Settings → Privacy & Security → System & App Protection Override**, select **Resona** and click **−**. On earlier versions, turn off the switch next to Resona. Restart the app if macOS asks.
3. Open **Dictations**, click **Dictate**, say a phrase and finish dictating. Click the text to copy it and paste it with **⌘V**. You can also record meetings and transcribe files without this permission.

**If you want automatic insertion**

Turn on **Dictation in any app** and open the permission settings from Resona. If macOS offers [Choose Apps](https://support.apple.com/en-us/149699), start with just the apps you want to dictate into. Global shortcuts or insertion may not work with limited access. Return to Resona, then test insertion in the target app. If you prefer to keep access limited, copy and paste manually.

## Teach Resona your vocabulary

Open **Dictionary** in the sidebar. Show, hide or reorder it in **Settings → Features**. Enter the desired spelling, such as GitHub, and recognition variants separated by commas. You can paste several lines.

Review the variants and press **Add**. Changes are saved immediately. The pencil opens an existing entry for editing while preserving a draft for a new word. While Dictionary is enabled, its rules apply to new transcription and retranscription on that device.

## Search and chat

Click the floating bar to expand it. Long queries wrap automatically. **Shift+Enter** adds a line. In search mode, **Enter** opens a page with all matching recordings, passages and objects. In assistant mode it sends your question. **Esc** collapses the bar.

Press **⌘K** on a Mac or **Ctrl+K** on Windows. Search finds words in titles, notes, transcripts and objects without an API key. **Settings → Features** lets you hide sections and reorder the sidebar by dragging the grips. Hidden Dictations are excluded from search and chat; the dictation shortcut still works. Search also finds objects by alias.

To use chat, enable it in **Settings → Analysis**, choose a provider and model, save an API key, then switch from search to **Assistant**. Mention a project, person or distinctive phrase to help find relevant recordings. The assistant shows sources below its answer, which you can open. Chat stays in memory until you clear it or quit. Dismiss the model hint once to keep it hidden. Sending a question still opens the conversation.

In chat, type `@` and part of a name, title or date. Click a suggestion or use the arrow keys and Tab or Enter. Esc closes the list. Meetings, notes and objects are available; dictations are excluded. Remove a selection with ×. For text attachments up to 1 MiB (TXT, Markdown, CSV, TSV, SRT or VTT), the provider can receive a text excerpt. Other attachments contribute metadata only.

The assistant follows internal references, including the meetings in a summary and related objects. It reads up to 64 sources per request within a 96,000-character context budget, with at most 8,000 characters per source. Long material is shortened; the chat reports shortened or unavailable sources. Without explicit sources, library search finds up to 24 starting points. Answers render Markdown headings, lists and tables.

Ask the assistant to create one or more tasks. It saves tasks in the current space without asking for confirmation. Open the links in chat to review or edit them. You can review drafts of other objects before saving.

The `@` picker groups sources by date. Dictations are still available in regular search when the section is enabled. Hover over a selected source to see its full name.

Ask the assistant to create a Markdown file from the selected material. Review the content and filename, then click **Create file**. The new library copy opens immediately and can be edited or exported. An existing file with the same name is not overwritten.

## Assistant recipes

Open **Settings → Analysis → Assistant recipes** and click **Add recipe** or the name of a saved recipe. In the editor, enter an instruction, choose how many recent calendar days to include, and select recording and object types. A linked object counts toward the date of the recording that mentions it. Dictations and recipe outputs are excluded.

Under **Repeat**, choose **Manual only**, **Daily** or **Weekly**. Set a local time and, for weekly runs, a weekday. Older recipes keep their fixed dates until you switch them to recent days. Click **Done**, then **Save** in settings. **Run** and the recipes button in chat both create a new Markdown note using the assistant’s model, key and reasoning preferences.

In chat, type `@` and part of a recipe name, or open the recipe picker next to Send to find or create a recipe.

Schedules run while Resona is open. If it was closed, the next launch processes the latest missed period. Restarting or deleting the result does not repeat a completed scheduled run. Recipe definitions and schedules stay on this device; result notes sync with the library. You can run a recipe manually again at any time.

## Plan in the calendar

In a narrow week view, the event keeps room for its title and the recording beside it collapses to a waveform icon. Hover for the title and time or click the icon to open the recording.

When you start recording a meeting during a scheduled event, including a recurring one, Resona fills in the event title. If several events overlap, the latest start takes priority. For simultaneous starts, the shorter event wins. You can edit the title in the recorder. The original event stays on the calendar alongside the recording.

Calendar opens near the current time. Switch between day and week views. The date arrows move through periods; click the date to choose another day. A recording with an audio icon opens the meeting. In week view, choose the date above a column for that day's summary. A local summary collects key phrases, notes and tasks. A provider key enables an AI summary. Summaries are saved as notes.

Press **Event** to plan a meeting. Events do not start recording automatically. For a series, choose its frequency, interval, and end date or number of occurrences. You can select several dates in a month or combinations such as the last Monday and Friday of every second month. A date missing from a month is skipped. Edit one occurrence or the whole series. Calendar events stay on the device.

## Schedule meeting summaries

Open **Settings → Analysis → Meeting summaries**. Enable a schedule to set the time on the same row. The weekly row also has a weekday picker. Choose a provider, model, reasoning level and optional prompt below. Save the provider key in **Settings → Analysis**. Recording analysis and the assistant have independent reasoning settings. Manual calendar summaries use the analysis model and reasoning level. If a model has no supported reasoning control, it uses its default.

Schedule times, models and prompts sync. Each schedule starts off and is enabled separately on each device. Enable it on one computer per synced library. Resona sends meeting notes or transcripts for the current day or the last seven calendar days through the scheduled time. It skips dictations, voice notes and empty periods. Find the same summary in **All recordings → Summaries** and on the last day of the period in Calendar. New summaries link to the meetings they include. After a missed run, the next launch processes the latest due period.

Weekly summaries also propose tasks that are not already in the library or pending review, including a check against completed tasks. Review these suggestions before adding them. The report lists files and web links found in the period so you can return to them.

## Work with tasks and objects

In **Tasks**, click **Add** or open a card to edit it. If you enter only a description or tag, the task is saved as **New task**. Click the checkbox to move from **To do** to **In progress**, then **Done**. Click again to reopen. In **Board**, drag cards between columns. Existing custom stages remain available.

Group tasks and calendar events into spaces. **All** shows them together. Add a date, time and #tags. Start the description with @ to assign a person. Shift+Enter in the title saves the task and opens another. Collapse Done to save room and drag finished tasks onto the heading.

Tasks, files, and web links are basic types. Turn on **Advanced objects** in **Settings → Features** to use people, projects, terms, facts, and custom types. Saved objects and links stay in the library when the feature is off. In **Objects**, click **Types** or open **Settings → Features → Object types**. Click **New type**, enter a name and a description, choose a color and search for an icon in English or Russian. Describe what should count as a match, for example “Companies that order design services from us”. You can also create a type when adding an object. Types created here stay available even when empty. Click a type to edit it. Colors and icons sync with your library settings.

To merge types, click the merge icon on the source row, select a destination and review the object and suggestion counts. Confirm to move them with all occurrences, sources and links intact. A custom source type disappears. A built-in type stays available. Tasks, files and web links have dedicated fields and cannot be merged. When deleting a custom type, choose whether to transfer its objects and suggestions or delete them too. Recordings and notes remain. In the graph you can select several types at once.

Add alternate names or abbreviations in **Aliases**, separated by commas. In **Projects and relations**, find an existing object or type a new name and choose its type in the results. New relations stay in the draft until you save. The **Source** section shows where an object came from.

Object descriptions use the same formatted editor as notes. Type `@` to search for another object and insert a mention. After saving, the mention creates a two-way relation. Remove a relation from either object's card, then save. Unlinking keeps both objects and leaves the name as plain text. If you delete an object, its mentions in notes and descriptions also become plain text.

To link a recording to an existing card, open **Objects** in the recording, click the chain next to **+** and search by name or alias. Click the linked object to edit its card. **Unlink from recording** removes just this connection.

In **Objects**, filter by type. **Timeline** lists individual occurrences. **Graph** arranges matching objects and their links using a force simulation. Drag the background to pan or a card to move it. Use the mouse wheel or scroll or pinch on a trackpad to zoom around the pointer. The compact controls beside search fit the graph, restore 100% or open appearance settings for link distance, repulsion, live physics, type labels and the grid.

Hover or focus a node to reveal **+**, then drag it to another node to save a relation. The target lights up. A message tells you if the objects are already linked. Drop the line on an empty part of the graph to create a linked object. Pick an existing type or create one. Save the card to add the object and its link. You can also activate **+** with the keyboard and select a target. Esc cancels. Select a line and press Delete or Backspace to remove the relation in both directions. You can also unlink from either object's card. Changes sync with the library.

Click a row, name or graph node to view and edit the object. Click **Source** at the bottom of the card to see recordings, files and quotes that the object came from. Select one to open its recording. Save changes before navigating. Use **Back** and **Forward**, the mouse's extra navigation buttons, **⌘[ / ⌘]** on a Mac, or **Alt+Left / Alt+Right** on Windows to move through object history. After following a timestamp into a transcript, use Back to return to the object or the recording’s Objects tab.

To delete an object or task, click its trash icon. Check the title and source in the bar that replaces search or chat, then choose **Delete**. Choose **Cancel** or press **Esc** to keep it. Deleting one occurrence leaves the recording and other occurrences intact.

## Review AI results

In **Settings → Analysis → Tasks and objects**, choose **Off**, **Review first**, or **Automatic**. Review is the default. Start **AI analysis** from a recording, or enable automatic analysis after transcription. Automatic analysis is initially off and does not process dictations.

Open **What to extract**, check one or more types, then click **Save**. Your custom types appear in the same list. Analysis uses the descriptions of the selected types to match words and entities to their context. You can switch off **People** and still get **Projects**, **Terms**, **Tasks** and your own types. The setting applies to future analyses in both modes. Existing objects and pending suggestions stay in your library. If a switch is unavailable, enable the corresponding section under **Settings → Features**. With all types off, you get just the summary.

In review mode, open **Objects** in the meeting or **Tasks** if only tasks are enabled. The count shows how many suggestions await review. Filter by type, click rows, drag across them, Shift-click a range, or select all visible rows. The actions appear next to search. **Add** creates only the selected items. **Reject** asks for confirmation and removes only those selected. Leave any others for later. The **Suggestions** button in the recording list opens this tab directly. Saved items appear above the remaining suggestions.

When **Tasks** is on, Resona looks for explicit assignments and commitments. A quoted urgent instruction or near deadline can give a task **Elevated** priority. You can change the priority yourself.

Each extracted object needs an exact quotation from an utterance or your recording notes. Quotations from notes have no timestamp or speaker. Resona checks the type, name and aliases locally. **Link** adds the recording and quote to a matching card. **Apply** handles a mix of links and new objects. In automatic mode, Resona links matches directly. If several cards share an alias, choose one manually. Paraphrases can still produce duplicates. Add a surname or other detail to distinguish people with the same name. Reanalysis preserves existing identifiers, links and manual edits to the summary.

Long transcripts are sent in chunks of roughly 24,000 characters. When objects are enabled, analysis also receives names and descriptions for up to 100 selected custom types, up to 60 relevant object titles of selected types from visible sections, and the recording date. In **Settings → Analysis**, use **Base analysis prompt** to choose what to focus on when analyzing a recording. **Summary prompt** controls the content and format of the summary. Each field has a **Restore default** button. **Check** sends a short provider test without your recordings. Available providers include OpenAI, OpenRouter, DeepSeek and Polza AI.

## Long recordings and recovery

In **Settings → Voice → Additional features → Silence reminder**, choose an interval or turn reminders off. If no speech is detected for that long during a meeting, Resona shows a system notification even with the window open. Click it to return to the recorder. The prompt stays available in the app if system notifications are disabled. Recording does not stop automatically.

Resona saves 30-second FLAC segments while recording; they are encrypted when local encryption is enabled. A user pause is removed from the audio timeline; the calendar keeps the session's actual start and end times.

If Resona detects no speech for a while, it asks whether to keep recording. A brief noise like a clap won’t reset the timer. Resona checks each track separately, so it can still detect other participants speaking when your microphone is off. When you capture the whole computer, speech from other apps can also delay the reminder. Select the meeting app to limit the sources.

If the sidebar is hidden, choose **Show recorder**. In the background, Resona also sends a system notification if allowed. The question stays in the app even if notifications are off. **Continue** resets the timer. **Stop and save** ends the meeting. Recording continues if you do not answer. Choose 2, 5, 10 or 15 minutes, or turn the reminder off. The default is 5 minutes. Resona prevents automatic sleep during recording, but closing a laptop lid, a disconnected device or a full disk can still interrupt it.

Meetings and voice notes are transcribed after recording stops. During long dictation, saved segments are processed locally and the final text is inserted after stopping. If recognition crashes, Resona retries the last segment once on the CPU. You can restart transcription from the recording details.

Resona processes overlapping audio segments and looks for pauses at their boundaries. Silero VAD skips silence. The silence reminder works without it. Microphone and system tracks are recognized separately. Optional Sortformer estimates changes of voice in system audio and imports. Resona compares overlapping speech to keep a single turn together across segments. The transcript labels the source and does not assign participant numbers. Speaker playback can also leak into the microphone track.

## Remove downloaded models or the app

Open **Settings → Data → Delete data → Remove all** to move every downloaded model to the trash. Recordings, transcripts and settings remain. Finish recording, processing, downloads and sync first. You can download models again.

To remove downloaded models, use **Remove all** in Data settings first. On Windows, uninstall **Resona** under **Settings → Apps → Installed apps**, or delete the extracted folder for a portable copy. Uninstalling leaves your models, library and settings in place. On Mac, **Settings → Data → Delete data → Remove Resona and models** moves the installed `/Applications/Resona.app` and its models to the trash after confirmation, then closes the app. The library remains. Dragging only Resona.app to the trash in Finder while the app is closed leaves the models on disk. Empty the trash to reclaim space.

To reset the app, open **Settings → Data → Delete data → Erase all data** and enter the exact phrase **Erase my data**. This erases the library, settings, keys, models and update cache, then returns Resona to first-run setup. The remote GitHub archive, original imported files and unrelated files remain.

## Keep data local or enable sync

Under **Settings → Data → Sync**, choose **GitHub** or **Cloudflare**. GitHub remains the default. The GitHub instructions below also explain the shared encryption, conflict and deletion behavior. For your own server, see [Cloudflare sync](#cloudflare-sync).

In **Settings → Data → Library folder**, choose **Open** to open the folder. To move it, choose **Manage… → Change folder…**. New standard installations use `Documents/Resona`.

On Windows, Resona uses the system Documents folder, even if you moved it. If `Resona` already contains files, including the original library, Resona uses a free name such as `Resona (2)`. When you open an earlier import stored in AppData, Resona copies it with your latest edits, checks the files and switches to the verified copy. The old files stay in place. If copying fails, the current folder stays active. Check permissions and free space, then restart Resona. Folders you chose yourself stay where they are.

To move a library manually, choose an empty folder. If it is not empty, Resona creates a `Resona` subfolder. Confirm with **Move**. Resona checks and moves its source files, leaving unrelated files in place. In an unencrypted library, recordings use ordinary JSON and FLAC files, with notes and text also in a separate `<uuid>/transcript.txt`. When encryption is enabled, ordinary access to the files outside Resona is unavailable. Documents may be synced by iCloud or OneDrive. Uninstalling the app keeps the library; its path and encryption key are stored separately from `installation.json`.

A clean installation on Mac or Windows starts with an unencrypted local library. Resona uses ordinary JSON and FLAC files, without `master.key` or a request to the system keychain. Anyone who can read the library folder can read recordings, settings, saved API keys, GitHub token and archive password, sync state and audio.

Attached copies and thumbnails stay on the device where you added them. Library encryption covers them. GitHub sync includes the notes, links and file details, including filenames. File contents stay local even when audio sync is on.

To protect the library, open **Settings → Data → Library protection → On this device**. Resona uses your existing Resona password or generates one, then encrypts existing and new data, including recordings, settings and entered API keys, GitHub token and archive password, sync state and audio. It protects the password with Mac Keychain or Windows DPAPI. If needed, macOS asks for your account password. Resona never sees it. Your library normally opens automatically. Allow enough free disk space for another copy of the library during the change. Resona protects its generated Markdown files automatically. Files you added yourself remain unchanged.

After encryption is enabled, use **Copy password** in **Settings → Data** and save it in a password manager. The button remains available in settings. The clipboard copy is cleared after one minute if it has not changed. If system protection is unavailable, for example on a new device, choose **Use saved password** on the lock screen and paste the saved password. Then open **Settings → Data → Save on device**. If you lose both the saved password and access to system protection, Resona cannot recover your data.

Enable local encryption under **Library protection → On this device**, and archive encryption under **Sync → GitHub**. These settings are independent. When both use the same **Resona password**, Sync tells you so. Copy it under **Library protection**. The password protects your archive on GitHub or Cloudflare. You still need a separate access token. When connecting to an existing encrypted archive, paste the password from your first device. After successful verification and sync it also unlocks the protected library on this computer. If the passwords differed, Resona links the archive password to the library after unlock. Use this same password for your agent. If Resona Test asks for the old password, enter the local library password once and click **Unlock and link passwords**. Keep the old key with older backups. Disabling local encryption leaves a connected archive protected.

New unencrypted libraries keep saved objects and tasks in Markdown under **Objects**, grouped by type. The files include aliases, links and descriptions. Edit items in Resona. The app regenerates its files and preserves the previous choice for existing libraries. Encrypting the library protects the generated files and their names. Other files you put in those folders remain untouched.

Sync is not part of first-run setup. To connect it later, open **Settings → Data → Sync → GitHub**. Use one separate private repository for your recording archive. This archive is separate from the public Resona download channel.

1. Create an empty private repository on GitHub.
2. Create a fine-grained personal access token. Under **Repository access**, choose **Only select repositories** and select only your private archive. Give **Contents → Read and write** permission. **Metadata** is added automatically; other permissions are not needed.
3. Under **Sync → GitHub**, choose **New archive** for an empty repository. Enter its URL or `owner/repo` and paste the token. **Encrypt archive** is on by default. If your library is encrypted, a new encrypted archive automatically uses its password. Otherwise click **Create password**, then **Copy password**. Save the password in your password manager. Resona clears an unchanged clipboard after one minute.
4. **Auto-sync** defaults to every two minutes for a new connection. Select 5 or 10 minutes, daily or off if you prefer. Choose **Include audio** separately. **Test connection** checks access without uploading recordings. Select **Create archive** to save the connection and transfer the archive.
5. On another computer, choose **Existing archive** under **Sync → GitHub**. Enter the same repository and a token for it. Match **Encrypted archive** to the first device. For an encrypted archive, paste the Resona password from your first device. If it matches your protected local library, you can explicitly select **Use this library’s password**. Select **Connect archive**. Match the audio setting if you want to restore sound as well as text. The local library can already contain recordings: the first sync combines both libraries and keeps divergent versions separately. An empty local library receives the archive; an initialized empty archive receives local recordings.

GitHub sync carries section visibility and order, appearance, model choices, prompts for analysis, summaries and dictation, object types, task statuses and the dictionary. Download model files and enter API keys on each device. Keys, the GitHub token and archive password stay local. An empty provider field says **Paste your API key here**.

When you connect to an existing archive, its saved preferences apply on this device. Subsequent syncs combine changes to different fields. If two devices change the same setting before syncing, the first value written to GitHub wins. Change that field again after syncing to replace it. Lists such as the section order count as one setting. Keep all devices up to date. Microphones, shortcuts, login launch, CLI access, local file settings and the sync connection are device-specific.

The question marks inside Repository and Token open the corresponding GitHub pages. Press **How to connect** for instructions on connecting another device or agent. The lock next to **On device** shows whether the local library is encrypted. Once you connect sync, **GitHub** takes its place and the lock shows whether the archive is encrypted. After sync, the bar also shows the time and, if space permits, the record counts. Automatic sync checks at launch and at the selected interval, waiting for recording and processing to finish.

Choose archive encryption before connecting. It cannot change while connected. Turning it off makes archive contents readable to anyone with repository access. **Disconnect** asks for confirmation, removes the connection and local token, and leaves recordings on the computer and GitHub. Simultaneous edits can produce two versions of a recording; previous remote versions remain in Git history. See the [archive format and sync details](sync/README.md).

Removed objects and tasks are archived during sync. Removing an object from a recording keeps that recording and its audio; removing a standalone card keeps its deletion marker. Old versions from another device cannot return the removed occurrence to the active list, and concurrent object edits remain in the archive. Other occurrences with their own source recording or object ID stay active. All devices need a current version of Resona for this behavior. The archive uses the same encryption key; a local agent can read deleted snapshots with `node sync/read.mjs --repo ./library-clone --archived-objects`. There is no restore or purge control in the app.

Local speech models process audio on the device. OpenAI transcription sends audio segments to OpenAI. AI edits, analysis, chat and cloud summaries send the relevant text to the selected provider. Sync uploads text and metadata, plus audio only when you enable it. Provider API keys and the GitHub token stay on the device.

## Cloudflare sync

You can use [your own Cloudflare Worker with R2](sync/cloudflare-worker/README.md) instead of GitHub. Deploy it using the linked instructions, then choose **Settings → Data → Sync → Cloudflare**. Enter the HTTPS Worker origin, library ID and library token. Choose **New archive** for an empty library or **Existing archive** to connect another device, using the same Resona password and encryption setting. Audio and automatic sync are optional. Attachments remain local, as with GitHub.

Each local library has one active sync connection. Disconnect before switching services; local and remote data remain. A new Cloudflare archive receives the local library, without GitHub history. Download any remote-only audio first if you want to move it. The status bar shows **Cloudflare** when connected. The server has a 16 MiB object limit, and Cloudflare quotas can limit large uploads. The deployment guide explains token rotation, backup needs and other limits. The Git archive reader `sync/read.mjs` does not read Cloudflare; use the local Resona CLI for an agent.

## Update Resona

Starting with 0.3.5, Resona checks for a stable release in the background each time you launch the app and open your profile. When a newer version is available, **Update** replaces the version number in the sidebar. Nothing downloads until you choose **Download**.

Resona saves the date of the last successful startup check on your device. On the first check each UTC day, it sends the same flag as every other installation. The update service keeps a daily total to estimate how many installations were active. The request contains no device or user ID, recordings, notes or account details. The service does not log IP addresses. Manual checks and fallback checks go directly to GitHub and do not count. Set `RESONA_DISABLE_UPDATE_STATS=1` before launch to always check GitHub directly.

Click the version in the sidebar, or click **?** in the bottom right and select **Check for updates**. You can also use the menu bar or tray icon. Releases are published at [Resona releases](https://github.com/davidyich/resona/releases). Downloads and update checks do not require a GitHub token or GitHub CLI.

The update window shows changes in the interface language. Select **Download**. Resona verifies the size and SHA-256 twice, on download and before opening. Save your changes and wait for recording, processing and sync to finish.

The first time you open Resona after an update, **What’s new** shows the release notes included with the app. You can read them offline.

Resona caches update installers in the user profile. If you close an installer, the next update check validates the cached package and opens it without downloading again. After the updated version starts, Resona removes its own cache; older downloads saved by the user are left untouched.

On **Mac**, the update from Electron or 0.3.0 requires one manual replacement. Click **Open disk image**, drag Resona to Applications, confirm replacement and reopen the app. From 0.3.1, **Update and restart** can install later releases signed by the same publisher. Keep Resona in Applications or your user’s Applications folder. Both the app and the folder must be writable. macOS may ask for confirmation. If the restart option is unavailable, use **Open disk image**.

On **Windows**, click **Update and restart** (**Run installer** in 0.3.0). Windows may ask for confirmation. The installed app closes, updates in the same folder and reopens. For a portable copy, choose **Open ZIP**, extract the archive to a new folder, quit the old copy and run **resona.exe** from the new folder.
