//! A batch owns one decoder/recognizer at a time. Once FLAC has been saved,
//! further work refers to its library ID, never the source file path.
mod panel;
#[cfg(all(test, windows))]
mod render_test;
#[cfg(test)]
mod tests;
use super::{Filter, Source};
use crate::{Resona, speech, style::Language, workspace::Page};
use gpui::{Context, Subscription};
use resona_audio::{Kind, speech::ModelId};
use resona_library::Library;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

#[derive(Debug)]
enum Item {
    File(PathBuf, Kind),
    Saved(String),
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Reading,
    Queued,
    Transcribing,
    Analyzing,
    Stopping,
    Stopped,
    Complete,
}

impl Phase {
    fn ended(self) -> bool {
        matches!(self, Self::Complete | Self::Stopped)
    }
}

#[derive(Default)]
struct Batch {
    phase: Phase,
    work: VecDeque<Item>,
    model: Option<ModelId>,
    total: usize,
    completed: usize,
    ready: usize,
    pending: Vec<String>,
    retryable: usize,
    issues: Vec<(String, String)>,
    file: String,
    id: Option<String>,
    details: bool,
    menu: Option<crate::actions::ModelMenu>,
    watch: Option<Subscription>,
}

#[derive(Default)]
pub(super) struct Queue(Option<Batch>);

fn local_media(path: &Path) -> bool {
    let path_text = path.as_os_str().to_string_lossy();
    if !path.is_absolute() || path_text.starts_with(r"\\") || path_text.starts_with("//") {
        return false;
    }
    let Some(ext) = path.extension().and_then(|v| v.to_str()) else {
        return false;
    };
    "wav wave mp3 webm ogg oga opus m4a m4b aac flac aiff aif aifc wma caf amr alac mka mp2 ac3 au ape weba spx 3ga mp4 mkv mov avi m4v 3gp wmv mpeg mpg"
        .split_whitespace().any(|e|e.eq_ignore_ascii_case(ext))
}

fn import_enabled(kind: Kind, settings: &serde_json::Value) -> bool {
    match kind {
        Kind::Meeting => settings["meetingsEnabled"] != false,
        Kind::Note => settings["voiceNotesEnabled"] != false,
        Kind::Dictation => false,
    }
}

// Only the unfiltered library (and the independent tray command) can
// fall back to notes. Never silently change the type of a targeted import.
pub(super) fn file_kind(filter: Option<Filter>, settings: &serde_json::Value) -> Option<Kind> {
    let kind = match filter {
        Some(Filter::Note) => Kind::Note,
        Some(Filter::All) if !import_enabled(Kind::Meeting, settings) => Kind::Note,
        _ => Kind::Meeting,
    };
    import_enabled(kind, settings).then_some(kind)
}

impl Batch {
    fn append(&mut self, work: impl IntoIterator<Item = Item>) {
        self.work.extend(work);
        self.total = self.completed + self.work.len();
        self.details = false;
        self.menu = None;
        if self.phase.ended() {
            self.phase = Phase::Reading;
        }
    }
    fn finish_one(&mut self, result: Result<bool, String>, retry: bool) {
        self.watch = None;
        match result {
            Ok(true) => self.ready += 1,
            Ok(false) => {
                if let Some(id) = &self.id {
                    self.pending.push(id.clone());
                }
            }
            Err(message) => {
                self.issues.push((self.file.clone(), message));
                if retry && let Some(id) = &self.id {
                    self.pending.push(id.clone());
                    self.retryable += 1;
                }
            }
        }
        self.id = None;
        self.work.pop_front();
        self.completed += 1;
    }
    fn stopped(&mut self) {
        self.watch = None;
        for job in self.work.drain(..) {
            if let Item::Saved(id) = job {
                self.pending.push(id);
            }
        }
        self.id = None;
        self.phase = Phase::Stopped;
    }
    fn remember_audio(&mut self, id: &str) {
        self.id = Some(id.to_owned());
        if let Some(front) = self.work.front_mut() {
            *front = Item::Saved(id.to_owned());
        }
    }
}

impl Queue {
    pub(super) fn stopping(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.phase == Phase::Stopping)
    }
    fn append(&mut self, files: &[PathBuf], kind: Kind, model: Option<ModelId>) {
        if files.is_empty() || self.stopping() {
            return;
        }
        let keep = self.0.as_ref().is_some_and(|s| {
            !s.phase.ended()
                || s.phase == Phase::Complete
                    && model.is_none()
                    && s.model.is_none()
                    && !s.pending.is_empty()
        });
        if !keep {
            self.0 = Some(Batch {
                model,
                ..Default::default()
            });
        }
        self.0
            .as_mut()
            .unwrap()
            .append(files.iter().cloned().map(|path| Item::File(path, kind)));
    }
    fn retry(&mut self, lib: &Library, model: ModelId) {
        let Some(s) = self.0.as_ref().filter(|s| s.phase.ended()) else {
            return;
        };
        let mut batch = Batch {
            model: Some(model),
            ..Default::default()
        };
        batch.append(
            s.pending
                .iter()
                .filter(|id| {
                    lib.get(id)
                        .is_some_and(|e| matches!(e.status.as_str(), "pending" | "failed"))
                        && lib.available(id)
                })
                .cloned()
                .map(Item::Saved),
        );
        self.0 = (!batch.work.is_empty()).then_some(batch);
    }
    pub(super) fn request_stop(&mut self) -> Option<String> {
        let s = self.0.as_mut().filter(|s| !s.phase.ended())?;
        s.phase = Phase::Stopping;
        if s.id.is_none() {
            s.stopped();
        }
        s.id.clone()
    }
}

impl Resona {
    pub(crate) fn imports_busy(&self) -> bool {
        self.media
            .queue
            .0
            .as_ref()
            .is_some_and(|s| !s.phase.ended())
    }
    pub(crate) fn import_entry(&self) -> Option<&str> {
        self.media
            .queue
            .0
            .as_ref()
            .filter(|s| !s.phase.ended())?
            .id
            .as_deref()
    }
    pub(crate) fn import_kind(&self) -> Option<Kind> {
        let tab = (self.page == Page::Library).then(|| self.recording_filter());
        file_kind(tab, self.profile.library.settings())
    }

    pub(super) fn enqueue_import(&mut self, files: &[PathBuf], kind: Kind, cx: &mut Context<Self>) {
        let prefs = self.profile.library.settings();
        if self.erase.busy() || files.is_empty() || !import_enabled(kind, prefs) {
            return;
        }
        if self.media.queue.stopping() {
            self.error = Some(
                self.lang
                    .t("Дождитесь остановки импорта.", "Wait for imports to stop.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let model =
            (prefs["autoTranscribe"] == true).then(|| speech::selected(prefs, Kind::Meeting));
        self.media.queue.append(files, kind, model);
        self.next_import(cx);
        cx.notify();
    }
    pub(crate) fn transcribe_imports(&mut self, model: ModelId, cx: &mut Context<Self>) {
        if self.erase.busy() || self.imports_busy() {
            return;
        }
        if !self.import_models().1.contains(&model) {
            self.open_settings(crate::settings::Tab::Voice, cx);
            return;
        }
        self.media.queue.retry(&self.profile.library, model);
        self.next_import(cx);
        cx.notify();
    }
    pub(super) fn stop_imports(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.media.queue.request_stop() {
            if self
                .media
                .active
                .as_ref()
                .is_some_and(|a| !a.live && a.id == id)
            {
                self.stop_main();
            } else {
                self.cancel_transcription(&id);
                self.cancel_analysis(&id, cx);
                self.update_batch_asr(cx);
            }
        }
        cx.notify();
    }
    pub(super) fn next_import(&mut self, cx: &mut Context<Self>) {
        if self.media.active.is_some() {
            return;
        }
        let l = self.lang;
        // A long list of unsupported paths must still yield to Stop.
        for _ in 0..25 {
            let Some(batch) = self
                .media
                .queue
                .0
                .as_mut()
                .filter(|s| !s.phase.ended() && s.id.is_none())
            else {
                return;
            };
            if batch.phase == Phase::Stopping {
                batch.stopped();
                cx.notify();
                return;
            }
            let Some(job) = batch.work.front() else {
                batch.phase = Phase::Complete;
                if batch.total == 1 && batch.ready == 1 {
                    self.media.queue.0 = None;
                }
                cx.notify();
                return;
            };
            match job {
                Item::Saved(id) => {
                    let id = id.clone();
                    batch.file = self
                        .profile
                        .library
                        .get(&id)
                        .map_or_else(String::new, |e| e.title.clone());
                    batch.id = Some(id.clone());
                    self.begin_import_asr(id, cx);
                    return;
                }
                Item::File(path, kind) => {
                    batch.phase = Phase::Reading;
                    batch.file = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    if !local_media(path) || !path.is_file() {
                        batch.finish_one(
                            Err(l
                                .t(
                                    "Формат не поддерживается или файл недоступен.",
                                    "Unsupported or inaccessible file.",
                                )
                                .into()),
                            false,
                        );
                        continue;
                    }
                    let (kind, path) = (*kind, path.clone());
                    self.start_audio(kind, Source::File(path), None, false, cx);
                    let Some(batch) = &mut self.media.queue.0 else {
                        return;
                    };
                    if let Some(active) = &self.media.active {
                        batch.id = Some(active.id.clone());
                        return;
                    }
                    batch.finish_one(
                        Err(self.error.take().unwrap_or_else(|| {
                            l.t("Не удалось добавить файл.", "Could not import file.")
                                .into()
                        })),
                        false,
                    );
                }
            }
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1))
                .await;
            let _ = this.update(cx, Self::next_import);
        })
        .detach();
    }

    pub(super) fn decoded_import(
        &mut self,
        id: &str,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(batch) = self
            .media
            .queue
            .0
            .as_mut()
            .filter(|s| s.id.as_deref() == Some(id))
        else {
            return;
        };
        if batch.phase == Phase::Stopping {
            batch.stopped();
        } else if let Some(error) = error {
            batch.finish_one(Err(localized(self.lang, error)), false);
        } else if batch.model.is_some() {
            batch.remember_audio(id);
            self.begin_import_asr(id.to_owned(), cx);
        } else {
            batch.finish_one(Ok(false), false);
        }
        self.next_import(cx);
        cx.notify();
    }

    fn begin_import_asr(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(batch) = &mut self.media.queue.0 else {
            return;
        };
        batch.phase = Phase::Queued;
        let model = batch.model.expect("saved jobs always have a model");
        // Observe the existing ASR and analysis queues. No periodic polling
        // and no second worker that could race writes to the same entry.
        batch.watch = Some(cx.observe_self(Self::update_batch_asr));
        self.transcribe_with_model(id, model, cx);
        cx.notify();
    }

    fn update_batch_asr(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .media
            .queue
            .0
            .as_ref()
            .filter(|s| s.watch.is_some())
            .and_then(|s| s.id.clone())
        else {
            return;
        };
        let analyzing = self.is_analyzing(&id);
        let processing = self.transcription_percent(&id).is_some();
        let Some(batch) = &mut self.media.queue.0 else {
            return;
        };
        if processing || analyzing {
            let phase = if batch.phase == Phase::Stopping {
                Phase::Stopping
            } else if analyzing {
                Phase::Analyzing
            } else if self.asr.as_ref().is_some_and(|(key, _)| key == &id) {
                Phase::Transcribing
            } else {
                Phase::Queued
            };
            if batch.phase != phase {
                batch.phase = phase;
                cx.notify();
            }
            return;
        }
        if batch.phase == Phase::Stopping {
            batch.stopped();
            cx.notify();
            return;
        }
        let current = self.profile.library.get(&id);
        if current.is_some_and(|e| e.status == "ready") {
            batch.finish_one(Ok(true), false);
        } else {
            let retry = current.is_some_and(|e| matches!(e.status.as_str(), "failed" | "pending"));
            let message = current
                .and_then(|e| e.extra.get("message")?.as_str().map(str::to_owned))
                .or_else(|| self.error.clone())
                .unwrap_or_else(|| {
                    self.lang
                        .t("Не удалось расшифровать.", "Transcription failed.")
                        .into()
                });
            batch.finish_one(Err(message), retry);
        }
        self.next_import(cx);
        cx.notify();
    }
}

fn localized(l: Language, error: String) -> String {
    match error.as_str() {
        "This file has no audio track." => l
            .t(
                "В файле нет звуковой дорожки.",
                "This file has no audio track.",
            )
            .into(),
        "Cannot open the file. Check read permissions." => l
            .t(
                "Не удалось открыть файл. Проверьте права на чтение.",
                "Cannot open the file. Check read permissions.",
            )
            .into(),
        "Unsupported audio codec. Export the recording as WAV or FLAC." => l
            .t(
                "Неподдерживаемый аудиокодек. Сохраните запись в WAV или FLAC.",
                "Unsupported audio codec. Export the recording as WAV or FLAC.",
            )
            .into(),
        "The file header is invalid. Choose the full recording from the beginning." => l
            .t(
                "Повреждено начало файла. Выберите полную запись с самого начала.",
                "The file header is invalid. Choose the full recording from the beginning.",
            )
            .into(),
        "The decoder stopped responding. Retry the import." => l
            .t(
                "Декодер перестал отвечать. Повторите импорт.",
                "The decoder stopped responding. Retry the import.",
            )
            .into(),
        _ => error,
    }
}
