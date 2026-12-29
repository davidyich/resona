mod follow;
mod imports;
mod messages;
mod panel;
mod power;
#[cfg(test)]
pub(crate) mod recovery;
mod sources;
mod worker;
pub(crate) use messages::localized;
pub(crate) use worker::helper;

use crate::{
    Resona,
    dictation::Submission,
    speech,
    style::icon,
    workspace::{Filter, Page},
};
use gpui::{prelude::*, *};
use resona_audio::{self as audio, Kind};
use resona_library::{Entry, Library};
use serde_json::json;
use sources::{Selection, Sources};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use worker::{Control, Source, Update, Worker};

pub struct Active {
    id: String,
    control: Arc<Control>,
    live: bool,
    elapsed: f64,
    submit: Option<Submission>,
    input: Option<Selection>,
    kind: Kind,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.control.stop_at(Instant::now());
    }
}

#[derive(Default)]
pub struct Media {
    active: Option<Active>,
    pub(crate) playback: crate::player::Availability,
    power: power::Power,
    queue: imports::Queue,
    dictation: Option<Active>,
    pub(crate) speech: speech::Queue,
    sources: Sources,
}

impl Media {
    // Pin the destination at the first stop. A later shortcut while audio
    // drains must never redirect pending text or arm a manual recording.
    pub(crate) fn dictation_target(&mut self) -> Option<&mut resona_dictation::Target> {
        let active = self.dictation.as_mut()?;
        if active.control.stop.load(Ordering::Acquire) {
            return None;
        }
        match active.submit.as_mut()? {
            Submission::Focused { target, .. } => Some(target),
            #[cfg(all(test, windows))]
            Submission::Rejected(_) => None,
        }
    }

    /// A meeting with only system audio owns no microphone. Dictation then
    /// has its own device, clock and writer, just as when no meeting is open.
    fn dictation_parent(&self) -> Option<&Active> {
        self.active.as_ref().filter(|a| {
            a.live && !(a.kind == Kind::Meeting && a.input.as_ref().is_some_and(|s| !s.mic))
        })
    }

    fn dictation_source(&self, mic_id: &str, start: Instant) -> audio::Result<Source> {
        if let Some(parent) = self.dictation_parent() {
            return follow::Follow::attach(&parent.control, start).map(Source::Follow);
        }
        Ok(Source::Live(
            Kind::Dictation,
            Selection {
                mic_id: mic_id.into(),
                ..Selection::default()
            },
        ))
    }

    fn attached_dictation(&self) -> Option<&Active> {
        // Only Source::Follow borrows a live input instead of owning one.
        self.dictation
            .as_ref()
            .filter(|d| d.live && d.input.is_none())
    }

    fn stop_primary(&self) {
        if let Some(active) = &self.active {
            let now = Instant::now();
            if active.live
                && let Some(dictation) = self.attached_dictation()
            {
                dictation.control.stop_at(now);
            }
            active.control.stop_at(now);
        }
    }
}

// Keep library extension fields in the saved manifest. Playback and speech
// need only the four audio fields, even in a meeting with thousands of files.
pub(crate) fn audio_tracks(tracks: &[resona_library::Track]) -> audio::Result<Vec<audio::Track>> {
    tracks
        .iter()
        .map(|track| {
            let channel = match track.channel.as_str() {
                "mic" => audio::Channel::Mic,
                "system" => audio::Channel::System,
                _ => return Err(audio::Error::Unavailable),
            };
            Ok(audio::Track {
                channel,
                name: track.name.clone(),
                start: track.start,
                samples: track.samples,
            })
        })
        .collect()
}

fn store(
    lib: &mut Library,
    id: &str,
    track: audio::Track,
    bytes: &[u8],
) -> resona_library::Result<()> {
    lib.write_audio(id, &track.name, bytes)?;
    let entry = lib.get(id).ok_or(resona_library::Error::NotFound)?;
    let mut tracks = entry.tracks.clone();
    let duration = entry.duration.max(track.end_ms());
    tracks.push(resona_library::Track {
        channel: match track.channel {
            audio::Channel::Mic => "mic",
            audio::Channel::System => "system",
        }
        .into(),
        name: track.name,
        start: track.start,
        samples: track.samples,
        extra: Default::default(),
    });
    lib.update(id, json!({"tracks":tracks,"duration":duration}))
}

pub(crate) fn missing_model_message(lang: crate::Language) -> &'static str {
    lang.t(
        "Выберите и скачайте модель для диктовки в настройках «Голос».",
        "Choose and download a dictation model in Voice settings.",
    )
}

fn dictation_model_issue(
    lang: crate::Language,
    resolved: audio::speech::Result<Option<PathBuf>>,
) -> Option<String> {
    match resolved {
        Ok(Some(_)) => None,
        Ok(None) => Some(missing_model_message(lang).into()),
        Err(error) => Some(format!(
            "{} {error}",
            lang.t(
                "Не удалось прочитать модель диктовки.",
                "Could not read the dictation model.",
            )
        )),
    }
}

impl Resona {
    #[cfg(all(test, any(windows, all(target_os = "macos", feature = "gpu-probe"))))]
    pub(crate) fn synthetic_recording(&mut self, cx: &mut Context<Self>) -> anyhow::Result<String> {
        let mut entry = Entry::new("meeting", "Meeting");
        self.seed_recording_title(&mut entry);
        let id = entry.id.clone();
        self.profile.library.put(entry)?;
        self.media.active = Some(Active {
            id: id.clone(),
            control: Arc::default(),
            live: true,
            elapsed: 0.,
            submit: None,
            input: None,
            kind: Kind::Meeting,
        });
        self.start_recording_draft(&id, Kind::Meeting, cx);
        cx.notify();
        Ok(id)
    }

    #[cfg(all(test, feature = "gpu-probe"))]
    pub(crate) fn pause_synthetic_recording(&self) {
        self.media
            .active
            .as_ref()
            .unwrap()
            .control
            .ready
            .store(true, Ordering::Release);
        self.tray_pause();
    }

    pub(crate) fn recording_state(&self) -> Option<bool> {
        self.current_recording()
            .map(|a| a.control.pause.load(Ordering::Acquire))
    }

    fn current_recording(&self) -> Option<&Active> {
        self.media
            .active
            .as_ref()
            .filter(|a| a.live)
            .or(self.media.dictation.as_ref())
    }

    pub(crate) fn tray_record(&mut self, note: bool, cx: &mut Context<Self>) {
        if self.erase.busy() || self.current_recording().is_some() {
            return;
        }
        self.recording_note = note;
        self.record(cx);
    }

    pub(crate) fn tray_pause(&self) {
        if let Some(active) = self
            .current_recording()
            .filter(|a| a.control.ready.load(Ordering::Acquire))
        {
            active.control.toggle_pause();
        }
    }

    pub(crate) fn tray_stop(&self) {
        if self.media.active.as_ref().is_some_and(|a| a.live) {
            self.stop_main();
        } else {
            self.stop_dictation();
        }
    }

    pub(crate) fn keep_recording(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(active) = self.media.active.as_ref()
            && active.id == id
            && active.live
            && active.kind == Kind::Meeting
            && !active.control.stop.load(Ordering::Acquire)
            && self
                .quiet_prompt()
                .is_some_and(|(current, _)| current == id)
        {
            active.control.keep.store(true, Ordering::Release);
            self.dismiss_quiet(cx);
        }
    }

    fn reminder_minutes(&self) -> u32 {
        self.profile.library.settings()["quietMinutes"]
            .as_u64()
            .unwrap_or(5)
            .min(60) as u32
    }

    pub(crate) fn update_reminder_minutes(&self) {
        if let Some(recording) = self
            .media
            .active
            .as_ref()
            .filter(|a| a.live && a.kind == Kind::Meeting)
        {
            recording
                .control
                .quiet_minutes
                .store(self.reminder_minutes(), Ordering::Release);
        }
    }

    pub(crate) fn resume_after_attachments(
        &mut self,
        id: &str,
        result: audio::Result<bool>,
        cx: &mut Context<Self>,
    ) {
        self.receive(id, false, Update::Done(result), cx);
    }

    pub fn import_button(&self, empty: bool, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let kind = self.import_kind()?;
        let l = self.lang;
        let p = self.palette;
        let compact = !empty && self.main_width() < px(540.);
        let label = if empty {
            l.t("Загрузить файл", "Import file")
        } else {
            l.t("Импорт", "Import")
        };
        Some(
            p.secondary_button(if empty { "empty-import" } else { "import" }, label)
                .h(px(34.))
                .flex_none()
                .gap(px(7.))
                .rounded(px(10.))
                .when(!empty, |el| el.ml_auto())
                .when(compact, |el| el.w(px(34.)).px_0())
                .when(!compact, |el| el.px(px(12.)))
                .font_weight(FontWeight::MEDIUM)
                .child(icon(include_bytes!("../art/Upload.svg"), 16.).text_color(p.ink))
                .when(!compact, |el| el.child(label))
                .tooltip(crate::appearance::hint(
                    l.t(
                        "Аудио и голосовые сообщения · WAV, MP3, WebM, OGG, Opus, FLAC…",
                        "Audio and voice messages · WAV, MP3, WebM, OGG, Opus, FLAC…",
                    ),
                    p,
                ))
                .on_click(cx.listener(move |app, _, _, cx| app.pick_import(kind, cx))),
        )
    }

    pub(crate) fn tray_import(&mut self, cx: &mut Context<Self>) {
        if let Some(kind) = imports::file_kind(Some(Filter::All), self.profile.library.settings()) {
            self.pick_import(kind, cx);
        }
    }

    fn pick_import(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if cfg!(test) || self.erase.busy() {
            return;
        }
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let paths = result.await;
            this.update(cx, |app, cx| match paths {
                Ok(Ok(Some(files))) => app.enqueue_import(&files, kind, cx),
                Ok(Err(err)) => {
                    app.error = Some(err.to_string());
                    cx.notify();
                }
                Err(_) | Ok(Ok(None)) => {}
            })
        })
        .detach_and_log_err(cx);
    }

    pub(crate) fn import_target(&self, root: Div, cx: &Context<Self>) -> Div {
        if self.erase.open() || self.erase.busy() {
            return root;
        }
        let root = root.on_drop(cx.listener(|app, files: &ExternalPaths, _, cx| {
            app.enqueue(files.paths(), cx);
        }));
        if !cx.has_active_drag() || self.compact.is_recording() {
            return root;
        }
        let Some(kind) = self.import_kind() else {
            return root;
        };
        let label = if kind == Kind::Note {
            self.lang.t("Добавить в заметки", "Import as notes")
        } else {
            self.lang.t("Добавить во встречи", "Import as meetings")
        };
        let p = self.palette;
        // The hitbox covers the full window, including the 10 px margin.
        // Internal drags (e.g. reordering sections) must not show this hint.
        root.child(
            div()
                .absolute()
                .inset_0()
                .invisible()
                .drag_over::<ExternalPaths>(|el, _, _, _| el.visible())
                .child(
                    div()
                        .id("import-drop-zone")
                        .absolute()
                        .inset(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .rounded(px(20.))
                        .bg(p.popup_surface(8.))
                        .shadow(p.floating_shadow())
                        .map(|d| crate::motion::popup(d, "drop-prompt", 0.5, 0.5, 0.018))
                        .role(Role::Status)
                        .aria_label(label)
                        .text_color(p.ink)
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(icon(include_bytes!("../art/Upload.svg"), 24.))
                        .child(label),
                ),
        )
    }

    pub fn enqueue(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        if files.is_empty() || self.erase.open() || self.erase.busy() {
            return;
        }
        if self.compact.is_recording() {
            self.attach_recording_files(files, cx);
        } else if let Some(kind) = self.import_kind() {
            let filter = if kind == Kind::Note {
                Filter::Note
            } else {
                Filter::All
            };
            if !self.navigate_to_list(Page::Library, filter, cx) {
                return;
            }
            if let Some(list) = &self.catalog.state {
                list.scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                });
            }
            self.enqueue_import(files, kind, cx);
        }
    }

    pub(crate) fn meeting_shortcut(
        &mut self,
        action: resona_dictation::MeetingAction,
        cx: &mut Context<Self>,
    ) {
        use resona_dictation::MeetingAction::*;
        if self.erase.busy() {
            return;
        }
        match action {
            Start if self.media.active.is_none() && self.media.dictation.is_none() => {
                self.recording_note = false;
                self.record(cx);
            }
            Pause if let Some(main) = self.media.active.as_ref().filter(|a| a.live) => {
                main.control.toggle_pause();
            }
            Stop if self.media.active.as_ref().is_some_and(|a| a.live) => self.stop_main(),
            _ => return,
        }
        cx.notify();
    }

    pub(crate) fn is_dictating(&self) -> bool {
        self.media.dictation.is_some()
    }

    pub(crate) fn capture_dictation(
        &mut self,
        submit: Option<Submission>,
        hands_free: bool,
        cx: &mut Context<Self>,
    ) {
        if self.erase.busy() || self.is_dictating() || self.voice_check_in_progress(cx) {
            return;
        }
        let start = Instant::now();
        let l = self.lang;
        let id = speech::selected(self.profile.library.settings(), Kind::Dictation);
        let resolved = self.profile.model_store().resolve(id);
        let missing = matches!(resolved, Ok(None));
        if let Some(message) = dictation_model_issue(l, resolved) {
            if missing && self.phase == crate::Phase::Library {
                self.mark_missing_dictation_model();
                self.show_model_notice(&message, cx);
            }
            self.error = Some(message);
            cx.notify();
            return;
        }
        self.clear_missing_dictation_model();
        #[cfg(target_os = "macos")]
        if self.media.dictation_parent().is_none()
            && self.phase == crate::Phase::Library
            && !self.require_inputs(true, false, cx)
        {
            return;
        }
        let settings = self.profile.library.settings();
        let mic_id = settings["micId"].as_str().unwrap_or_default();
        let Ok(source) = self.media.dictation_source(mic_id, start) else {
            self.error = Some(l.t(
                "Микрофон пока недоступен. Дождитесь подключения и повторите диктовку.",
                "The microphone is unavailable. Wait for it to connect and try dictating again.",
            ).into());
            cx.notify();
            return;
        };
        self.start_audio(Kind::Dictation, source, submit, hands_free, cx);
    }

    pub(crate) fn dictation_paused(&self) -> bool {
        self.media
            .dictation
            .as_ref()
            .is_some_and(|d| d.control.pause.load(Ordering::Acquire))
    }

    pub(crate) fn pause_dictation(&self) {
        if let Some(active) = &self.media.dictation {
            active.control.toggle_pause();
        }
    }

    pub(crate) fn stop_dictation(&self) {
        if let Some(active) = &self.media.dictation {
            active.control.stop_at(Instant::now());
        }
    }

    pub(crate) fn revoke_target(&mut self) {
        if let Some(active) = &mut self.media.dictation
            && active.submit.take().is_some()
        {
            active.control.stop_at(Instant::now());
        }
    }

    fn start_audio(
        &mut self,
        kind: Kind,
        source: Source,
        submit: Option<Submission>,
        hands_free: bool,
        cx: &mut Context<Self>,
    ) {
        let dictating = kind == Kind::Dictation;
        if self.erase.busy() {
            return;
        }
        if dictating && self.is_dictating()
            || !dictating
                && (self.media.active.is_some()
                    || self.is_dictating() && matches!(source, Source::Live(..)))
        {
            return;
        }
        let l = self.lang;
        let (key, title) = match kind {
            Kind::Note => ("note", l.t("Голосовая заметка", "Voice note")),
            Kind::Meeting => ("meeting", l.t("Встреча", "Meeting")),
            Kind::Dictation => ("dictation", l.t("Диктовка", "Dictation")),
        };
        let mut entry = Entry::new(key, title);
        let input = if let Source::Live(_, input) = &source {
            Some(input.clone())
        } else {
            None
        };
        let live = match &source {
            Source::File(path) => {
                entry.title = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                entry.status = "importing".into();
                entry.extra.insert("source".into(), json!("Импорт"));
                false
            }
            Source::Live(_, _) | Source::Follow(_) => {
                entry.extra.insert(
                    "source".into(),
                    json!(if dictating {
                        "Микрофон".into()
                    } else if kind == Kind::Meeting {
                        input
                            .as_ref()
                            .map(Selection::description)
                            .unwrap_or_default()
                    } else {
                        String::new()
                    }),
                );
                self.seed_recording_title(&mut entry);
                true
            }
        };
        let id = entry.id.clone();
        if let Err(err) = self.profile.library.put(entry) {
            self.error = Some(err.to_string());
            cx.notify();
            return;
        }
        if !dictating && live {
            #[cfg(windows)]
            {
                self.media.sources.check_playback = true;
                self.media.sources.playback_query = None;
            }
            self.media.sources.dismiss();
            self.page = Page::Library;
            self.current = None;
            self.editing = None;
            self.filter = Filter::All;
        }
        let control = Arc::new(Control::default());
        if live && !dictating {
            control
                .quiet_minutes
                .store(self.reminder_minutes(), Ordering::Release);
            self.start_recording_draft(&id, kind, cx);
        }
        let (sender, receiver) = async_channel::bounded(8);
        let active = Active {
            id: id.clone(),
            input,
            kind,
            live,
            control: control.clone(),
            elapsed: 0.,
            submit,
        };
        if dictating {
            self.media.dictation = Some(active);
            self.dictation.start(&id, hands_free);
            self.warm_dictation(&id, cx);
        } else {
            self.media.active = Some(active);
        }
        cx.background_spawn(async move { Worker { sender, control }.run(source) })
            .detach();
        cx.spawn(async move |this, cx| {
            loop {
                let event = receiver
                    .recv()
                    .await
                    .unwrap_or(Update::Done(Err(audio::Error::Interrupted)));
                if this.update(cx, |app, cx| app.receive(&id, dictating, event, cx))? {
                    break;
                }
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn receive(
        &mut self,
        id: &str,
        dictating: bool,
        event: Update,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous_warning = self.quiet_prompt().map(|(_, minutes)| minutes);
        let slot = if dictating {
            &mut self.media.dictation
        } else {
            &mut self.media.active
        };
        let Some(active) = slot.as_mut().filter(|active| active.id == id) else {
            return true;
        };
        let lib = &mut self.profile.library;
        let result = match event {
            Update::InputChanged(result) => {
                match result {
                    Ok(next) => {
                        #[cfg(windows)]
                        {
                            self.media.sources.playback_query = None;
                            self.media.sources.check_playback = next.mic;
                        }
                        active.input = Some(next);
                        self.media.sources.dismiss_for(id);
                    }
                    Err(e) => {
                        if !self.media.sources.retry(id) {
                            self.error = Some(localized(self.lang, e.to_string()));
                        }
                    }
                }
                active.control.acknowledge_switch();
                cx.notify();
                return false;
            }
            Update::Tick(state) => {
                active.elapsed = state.elapsed;
                if dictating {
                    self.dictation.tick(id, &state);
                } else {
                    self.compact.tick(id, &state);
                    // The first capture tick follows the helper's Ready event.
                    #[cfg(windows)]
                    self.check_headset(cx);
                    if previous_warning != self.quiet_prompt().map(|(_, minutes)| minutes) {
                        self.quiet_changed(cx);
                    }
                }
                cx.notify();
                return false;
            }
            Update::Track(track, bytes) => match store(lib, id, track, &bytes) {
                Ok(()) => {
                    if dictating && !active.control.stop.load(Ordering::Acquire) {
                        self.media.speech.saved_dictation(id, lib, cx);
                    }
                    cx.notify();
                    return false;
                }
                Err(e) => {
                    // Stop the device now, even if a pending attachment delays
                    // closing the draft until its bytes have been committed.
                    active.control.stop_at(Instant::now());
                    Err(audio::Error::Storage(e.to_string()))
                }
            },
            Update::Done(result) => result,
        };
        let Some(result) = self.compact.defer_finish(id, result) else {
            return true;
        };
        let discard = match self.compact.finish(id, lib, self.lang, cx) {
            Ok(value) => value,
            Err(e) => {
                self.error = Some(e.to_string());
                false
            }
        };
        let importing = !active.live;
        let result = if importing && self.media.queue.stopping() {
            Err(audio::Error::Canceled)
        } else {
            result
        };
        let mut import_error = None;
        let auto = !importing
            && !discard
            && result.is_ok()
            && (dictating || lib.settings()["autoTranscribe"] == true);
        let ended = jiff::Timestamp::now().as_millisecond();
        let saved = match result {
            _ if discard => lib.discard_draft(id),
            Ok(incomplete) => lib.update(
                id,
                json!({"status":"pending","incompleteAudio":incomplete,"endedAt":ended}),
            ),
            Err(e) => {
                let message = localized(self.lang, e.to_string());
                if importing {
                    import_error = Some(message.clone());
                } else if !matches!(e, audio::Error::Canceled) {
                    self.error = Some(message.clone());
                }
                if active.live
                    && let Some(entry) = lib.get(id).filter(|entry| {
                        !entry.tracks.is_empty()
                            || !entry.objects.is_empty()
                            || entry
                                .recording_notes
                                .as_deref()
                                .is_some_and(|text| !text.trim().is_empty())
                            || entry
                                .extra
                                .get("titleSource")
                                .is_some_and(|value| value == "manual")
                    })
                {
                    lib.update(id,json!({"status":"failed","message":message,"incompleteAudio":!entry.tracks.is_empty(),"endedAt":ended}))
                } else {
                    lib.discard_draft(id)
                }
            }
        };
        let submit = active.submit.take();
        *slot = None;
        if importing {
            self.decoded_import(
                id,
                import_error.or_else(|| saved.err().map(|e| e.to_string())),
                cx,
            );
            return true;
        }
        if !dictating {
            self.media.sources.dismiss_for(id);
            if previous_warning.is_some() {
                self.quiet_changed(cx);
            }
        }
        if auto && saved.is_ok() {
            if dictating {
                self.dictation.processing(id);
            }
            self.enqueue_transcription(id.to_owned(), submit, cx);
        } else {
            if dictating {
                self.dictation.finish(id, false, false);
            }
            if let Err(err) = saved {
                self.error = Some(err.to_string());
            }
        }
        if dictating {
            self.media.speech.cancel_draft(id);
        }
        self.next_import(cx);
        cx.notify();
        true
    }

    pub fn recorder_controls(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let row = div().flex().gap(px(6.)).h(px(34.)).items_center();
        let Some(active) = &self.media.active else {
            let kind = self.source_kind();
            let label = if kind == Kind::Meeting {
                l.t("Записать встречу", "Record meeting")
            } else {
                l.t("Записать заметку", "Record note")
            };
            let hint = self.recording_hint(l.t("Начать запись", "Start recording"), kind, "start");
            return row.child(self.audio_source_button(cx)).child(
                p.control("record", label)
                    .tooltip(crate::appearance::hint(hint, p))
                    .h_full()
                    .flex_1()
                    .rounded(px(crate::workspace::SIDEBAR_CONTROL_RADIUS))
                    .gap(px(8.))
                    .bg(if p.glass { p.ink.opacity(0.86) } else { p.ink })
                    .text_color(p.bg)
                    .hover(|s| {
                        s.bg(if p.glass {
                            p.ink.opacity(0.97)
                        } else {
                            p.ink.blend(p.bg.opacity(0.15))
                        })
                        .text_color(p.bg)
                    })
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().size(px(12.)).rounded_full().bg(rgb(0xf53f51)))
                    .child(l.t("Записать", "Record"))
                    .on_click(cx.listener(|app, _, _, cx| app.record(cx))),
            );
        };
        let control = active.control.clone();
        let paused = control.pause.load(Ordering::Relaxed);
        let elapsed = (active.elapsed / 1000.).floor();
        let label = if active.live {
            format!("{:02.0}:{:02.0}", (elapsed / 60.).floor(), elapsed % 60.)
        } else {
            l.t("Импорт", "Import").into()
        };
        row.when(active.live, |el| {
            el.child(self.audio_source_button(cx)).child(
                p.icon_button(
                    "pause",
                    if paused {
                        l.t("Продолжить", "Resume")
                    } else {
                        l.t("Пауза", "Pause")
                    },
                )
                .size(px(34.))
                .child(
                    icon(
                        if paused {
                            include_bytes!("../art/Play.svg")
                        } else {
                            include_bytes!("../art/Pause.svg")
                        },
                        16.,
                    )
                    .text_color(p.ink),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    control.toggle_pause();
                    cx.notify();
                })),
            )
        })
        .child(
            p.icon_button("stop", l.t("Остановить", "Stop"))
                .h_full()
                .flex_1()
                .bg(p.active)
                .child(icon(include_bytes!("../art/Square.svg"), 16.).text_color(rgb(0xf53f51)))
                .child(label)
                .on_click(cx.listener(|app, _, _, cx| {
                    if app.media.active.as_ref().is_some_and(|a| !a.live) {
                        app.stop_imports(cx);
                    } else {
                        app.stop_main();
                    }
                    cx.notify();
                })),
        )
    }

    pub fn stop_audio(&mut self) {
        self.media.sources.dismiss();
        if let Some(id) = self.media.queue.request_stop() {
            self.cancel_transcription(&id);
        }
        self.stop_main();
        self.stop_dictation();
    }

    fn stop_main(&self) {
        self.media.stop_primary();
    }
    pub fn busy(&self) -> bool {
        self.media.active.is_some()
            || self.imports_busy()
            || self.is_dictating()
            || self.media.speech.busy()
            || self.media.sources.starting()
    }
}

#[cfg(test)]
mod tests {
    use super::dictation_model_issue;
    use crate::Language;
    use resona_audio::speech::{ModelId, ModelStore, SpeechError};
    use std::{fs, io};

    #[test]
    fn dictation_model_check_reports_read_errors_separately() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ModelStore::new(dir.path());
        let model = ModelId::Gigaam4;
        let spec = model.spec().unwrap();
        let path = dir.path().join(&spec.filename);
        for lang in [Language::Ru, Language::En] {
            let missing = lang.t(
                "Выберите и скачайте модель для диктовки в настройках «Голос».",
                "Choose and download a dictation model in Voice settings.",
            );
            assert_eq!(
                dictation_model_issue(lang, store.resolve(model)).as_deref(),
                Some(missing)
            );
            fs::write(&path, b"incomplete")?;
            assert_eq!(
                dictation_model_issue(lang, store.resolve(model)).as_deref(),
                Some(missing)
            );
            fs::File::options()
                .write(true)
                .open(&path)?
                .set_len(spec.bytes)?;
            assert_eq!(
                dictation_model_issue(lang, store.resolve(model)).as_deref(),
                Some(missing)
            );
            // Sparse synthetic weights exercise availability only, never inference.
            fs::write(&path, b"GGUF")?;
            fs::File::options()
                .write(true)
                .open(&path)?
                .set_len(spec.bytes)?;
            assert!(dictation_model_issue(lang, store.resolve(model)).is_none());
            for error in [
                SpeechError::Io(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "synthetic access denied",
                )),
                SpeechError::Path,
            ] {
                let detail = error.to_string();
                let issue = dictation_model_issue(lang, Err(error)).unwrap();
                assert!(issue.starts_with(lang.t(
                    "Не удалось прочитать модель диктовки.",
                    "Could not read the dictation model.",
                )));
                assert!(issue.ends_with(&detail));
                assert_ne!(issue, missing);
            }
            fs::remove_file(&path)?;
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "gpu-probe", not(feature = "test-channel")))]
mod reminder_tests {
    use super::{Kind, Ordering, Resona, Update, audio, json};
    use gpui::{App, Window, px, size};
    #[gpui::test]
    fn reminder_collapsed_recorder_keyboard(cx: &mut gpui::TestAppContext) {
        use crate::{Language, Phase, Profile};
        use gpui::{AnyWindowHandle, KeyUpEvent, Keystroke, PlatformInput, VisualTestContext};
        fn press(key: &str, win: &mut Window, cx: &mut App) {
            let keystroke = Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
            win.dispatch_keystroke(keystroke.clone(), cx);
            win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            win.draw(cx).clear(cx);
        }
        let dir = tempfile::tempdir().unwrap();
        let mut profile =
            Profile::load_with_args([format!("--user-data-dir={}", dir.path().display())]).unwrap();
        profile.library.update_settings(json!({"onboarded":true,"modelsReviewed":true,"meetingsEnabled":true,"listen":false,"autoSync":false,"autoTranscribe":false,"cliEnabled":false,"meetingKeys":{}})).unwrap();
        cx.update(crate::editor::init);
        let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app.synthetic_recording(cx).unwrap();
            app
        });
        let entity = cx.read(|cx| handle.entity(cx)).unwrap();
        let window: AnyWindowHandle = handle.into();
        VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
        cx.update(|cx| {
            window
                .update(cx, |_, win, cx| {
                    win.draw(cx).clear(cx);
                    let id = entity.read(cx).media.active.as_ref().unwrap().id.clone();
                    let control = entity
                        .read(cx)
                        .media
                        .active
                        .as_ref()
                        .unwrap()
                        .control
                        .clone();
                    for lang in [Language::En, Language::Ru] {
                        for dark in [false, true] {
                            entity.update(cx, |app, cx| {
                                app.drawer = false;
                                app.lang = lang;
                                app.palette = crate::Palette::new(dark);
                                app.focus.focus(win, cx);
                                for quiet in [None, Some(5)] {
                                    app.receive(
                                        &id,
                                        false,
                                        Update::Tick(audio::CaptureState {
                                            kind: Kind::Meeting,
                                            has_mic: false,
                                            paused: false,
                                            elapsed: 300000.,
                                            system: 0.,
                                            mic: 0.,
                                            quiet,
                                        }),
                                        cx,
                                    );
                                }
                            });
                            win.draw(cx).clear(cx);
                            let label = lang.t(
                                "Нет речи 5 мин · Показать запись",
                                "No speech for 5 min · Show recorder",
                            );
                            assert!(!entity.read(cx).drawer);
                            let mut found = false;
                            for _ in 0..64 {
                                let tree: serde_json::Value =
                                    serde_json::from_str(&win.debug_a11y_tree_json().unwrap())
                                        .unwrap();
                                let focused = tree["gpui_focus"].as_str().unwrap_or("");
                                if tree["nodes"][focused]["aria"]["label"] == label {
                                    found = true;
                                    break;
                                }
                                press("tab", win, cx);
                            }
                            assert!(found, "missing {label}");
                            press("enter", win, cx);
                            assert!(entity.read(cx).drawer);
                            press("enter", win, cx);
                            assert!(entity.read(cx).quiet_prompt().is_none());
                            assert!(control.keep.swap(false, Ordering::AcqRel));
                            entity.update(cx, |app, cx| app.keep_recording(&id, cx));
                            assert!(!control.keep.load(Ordering::Acquire));
                            assert!(control.stopped_at().is_none());
                        }
                    }
                    entity.update(cx, |app, _| app.tray_stop());
                    let stopped = control.stopped_at().unwrap();
                    entity.update(cx, |app, _| app.tray_stop());
                    assert_eq!(control.stopped_at(), Some(stopped));
                })
                .unwrap()
        });
    }

    #[gpui::test]
    fn parallel_dictation_saves_text_without_resuming_the_main_recording(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::{Arc, Instant};
        use crate::{Phase, Profile};
        use resona_dictation::{Action, Event};
        use std::time::Duration;
        for paused in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let mut profile =
                Profile::load_with_args([format!("--user-data-dir={}", tmp.path().display())])
                    .unwrap();
            profile.library.update_settings(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"autoSync":false,"autoTranscribe":false,"dictationCleanup":false,"cliEnabled":false,"meetingKeys":{}})).unwrap();
            cx.update(crate::editor::init);
            let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
                let mut app = Resona::new(profile, win, cx);
                app.phase = Phase::Library;
                app
            });
            let app = cx.read(|cx| handle.entity(cx)).unwrap();
            let (id, voice) = cx.update(|cx| {
                app.update(cx, |app, cx| {
                    let id = app.synthetic_recording(cx).unwrap();
                    let control = app.media.active.as_ref().unwrap().control.clone();
                    control.mic.ready(0.);
                    control.ready.store(true, Ordering::Release);
                    if paused {
                        app.tray_pause();
                    }
                    app.media.speech.fixture_decoder = Some(Arc::new(|_, input| {
                        let track = &input.tracks()[0];
                        let data = input.read_audio(&track.name)?;
                        assert_eq!(audio::decode(&data, track.samples)?, vec![12; 1600]);
                        Ok(vec![audio::speech::Segment {
                            channel: audio::Channel::Mic,
                            start: 0.,
                            end: 100.,
                            turn_start: false,
                            text: "Synthetic note.".into(),
                        }])
                    }));
                    // Simulate key-down at source readiness, then release the shortcut.
                    let source = app
                        .media
                        .dictation_source("", Instant::now() - Duration::from_secs(1))
                        .unwrap();
                    assert!(matches!(source, super::Source::Follow(_)));
                    app.start_audio(Kind::Dictation, source, None, false, cx);
                    let voice = app.media.dictation.as_ref().unwrap().id.clone();
                    control.mic.push(0., &[12; 1600]);
                    assert_eq!(Event::Up(None).action(Some(false)), Action::Stop(None));
                    app.stop_dictation();
                    (id, voice)
                })
            });
            cx.run_until_parked();
            cx.read(|cx| {
                let app = app.read(cx);
                let saved = app.profile.library.get(&voice).unwrap();
                assert_eq!(saved.status, "ready", "{:?}", app.error);
                assert_eq!(saved.segments[0].text, "Synthetic note.");
                assert_eq!(app.profile.library.get(&id).unwrap().status, "recording");
                assert_eq!(app.recording_state(), Some(paused));
                assert!(
                    app.media
                        .active
                        .as_ref()
                        .unwrap()
                        .control
                        .stopped_at()
                        .is_none()
                );
                assert!(!app.is_dictating());
            });
        }
    }
}
