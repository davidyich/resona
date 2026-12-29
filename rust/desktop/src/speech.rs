mod draft;
mod openai;
#[cfg(feature = "test-channel")]
mod performance;
pub(crate) mod probe;
pub use openai::openai_worker;
pub(crate) mod pipe;
mod rating;
pub(crate) mod status;
pub use crate::dictation::engine::dictation_worker;
use crate::{
    Language, Resona,
    detail::Tab,
    dictation::{
        Submission,
        cleanup::{self, Consent},
        engine::{Config, Pool},
    },
};
use gpui::{prelude::*, *};
pub(crate) use rating::model_rating;
use resona_audio::{
    self as audio, Kind,
    speech::{Backend, ModelId, ModelStore, Recognizer, Recording, Segment, native::Runtime},
};
use resona_library::{AudioSource, Entry, Library};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    process::Child,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};

#[derive(Default)]
pub struct Job {
    order: OnceLock<u64>,
    stage: Mutex<Option<status::Stage>>,
    #[cfg(feature = "test-channel")]
    measured: Mutex<Option<performance::Meeting>>,
    cancel: AtomicBool,
    progress: AtomicU8,
    pub(crate) child: Mutex<Option<Weak<Mutex<Child>>>>,
}

impl Job {
    pub(crate) fn canceled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub(crate) fn progress(&self, fraction: f64) {
        self.progress.store(
            (fraction * 100.).floor().clamp(0., 99.) as u8,
            Ordering::Relaxed,
        );
    }
    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(proc) = self.child.lock().unwrap().as_ref().and_then(Weak::upgrade) {
            let _ = proc.lock().unwrap().kill();
        }
    }
}

struct Request {
    audio: AudioSource,
    config: Config,
    duration: f64,
    kind: Kind,
    separate: bool,
    cloud: Option<Arc<openai::Consent>>,
}

/// Read the previous Telegram choice until the shared picker is edited.
/// Never merge a legacy preset with a selection made in the new picker.
pub(crate) fn speech_languages(settings: &Value) -> &str {
    let codes = settings["language"]
        .as_str()
        .filter(|s| resona_library::valid_speech_languages(s))
        .unwrap_or("auto");
    if settings["dictation"] == "tinyasr" && !codes.contains(',') {
        return match resona_library::tinyasr_languages(settings) {
            "inherit" => codes,
            preset => preset,
        };
    }
    codes
}

/// In automatic mode show the actual candidates of the Telegram pack.
/// Keep "auto" for the meeting model and for recommendations.
pub(crate) fn checked_languages(settings: &Value) -> &str {
    match speech_languages(settings) {
        "auto" if settings["dictation"] == "tinyasr" => "ru,en,uk",
        codes => codes,
    }
}

fn tinyasr_language(settings: &Value) -> &'static str {
    match speech_languages(settings) {
        "ru" => "ru",
        "en" => "en",
        "uk" => "uk",
        "ru,en" => "ru,en",
        "en,uk" => "en,uk",
        "ru,uk" => "ru,uk",
        _ => "auto",
    }
}

fn config(settings: &Value, store: ModelStore, kind: Kind) -> Config {
    let model = selected(settings, kind);
    // Both live drafts and final passes are keyed by this configuration.
    let codes = speech_languages(settings);
    let language = if kind == Kind::Dictation && model == ModelId::Tinyasr {
        tinyasr_language(settings)
    } else if codes.contains(',') {
        // transcribe.cpp accepts one language hint or automatic detection.
        "auto"
    } else {
        codes
    };
    Config {
        store,
        model,
        language: language.into(),
        silence: settings["silence"] != false,
    }
}

impl Request {
    fn new(lib: &Library, entry: &Entry, models: ModelStore) -> anyhow::Result<Self> {
        let kind = match entry.kind.as_str() {
            "meeting" => Kind::Meeting,
            "dictation" => Kind::Dictation,
            _ => Kind::Note,
        };
        Ok(Self {
            audio: lib.audio_source(&entry.id)?,
            config: config(lib.settings(), models, kind),
            duration: entry.duration,
            kind,
            separate: lib.settings()["separate"] != false,
            cloud: None,
        })
    }

    fn recognize(
        self,
        job: &Job,
        pool: &Pool,
        prefix: draft::Prefix,
        #[cfg(feature = "test-channel")] measure: bool,
    ) -> anyhow::Result<Vec<Segment>> {
        if self.kind == Kind::Dictation {
            return prefix.complete(pool, self.config, &self.audio, self.duration, job);
        }
        let store = self.config.store;
        let id = self.config.model;
        if id == ModelId::Gigaam4 {
            *job.stage.lock().unwrap() = Some(status::Stage::Preparing);
        }
        #[cfg(feature = "test-channel")]
        let started = std::time::Instant::now();
        let tracks = crate::media::audio_tracks(self.audio.tracks())?;
        let runtime;
        let mut worker;
        let mut engine = if let Some(cloud) = self.cloud {
            runtime = Runtime::bundled()?;
            worker = openai::Worker::new(job, &cloud, &self.config.language)?;
            Recognizer::cloud(
                &runtime,
                &store,
                self.config.silence,
                self.separate,
                &mut worker,
            )?
        } else {
            let models = store.models(id, self.config.silence, self.separate)?;
            let policy;
            (runtime, policy) = Runtime::for_model(&store, id, self.kind)?;
            let mut local = Recognizer::new(&runtime, models, policy, &self.config.language);
            if policy == Backend::Cuda {
                local.set_activity_bundle(Runtime::bundled_dir()?);
            }
            local
        };
        if id == ModelId::Gigaam4 {
            let preferred = store.preferred_backend(id, self.kind);
            engine.on_device(move |actual, device| {
                *job.stage.lock().unwrap() = Some(status::Stage::active(preferred, actual, device));
            });
            #[cfg(feature = "test-channel")]
            if measure {
                engine.measure_meeting(preferred);
            }
        }
        let result = engine.recognize(
            Recording {
                kind: self.kind,
                duration: self.duration,
                tracks: &tracks,
            },
            |name| {
                self.audio
                    .read_audio(name)
                    .map_err(|e| audio::Error::Storage(e.to_string()))
            },
            &job.cancel,
            |fraction| job.progress(fraction),
        )?;
        #[cfg(feature = "test-channel")]
        if let Some(measured) = engine.take_measurement() {
            *job.measured.lock().unwrap() = Some(performance::Meeting {
                duration_ms: self.duration,
                elapsed_ms: started.elapsed().as_secs_f64() * 1000.,
                measured,
            });
        }
        Ok(result)
    }
}

pub fn selected(prefs: &Value, kind: Kind) -> ModelId {
    let field = if kind == Kind::Dictation {
        "dictation"
    } else {
        "meeting"
    };
    let codes = speech_languages(prefs);
    prefs[field]
        .as_str()
        .and_then(|v| v.parse::<ModelId>().ok())
        .filter(|id| id.supports(kind) && id.supports_language(codes))
        .unwrap_or_else(|| {
            ModelId::recommended(kind, codes, prefs["uiLanguage"].as_str().unwrap_or("en"))
        })
}

pub(crate) fn model_choices(prefs: &Value, kind: Kind) -> Vec<ModelId> {
    use ModelId::*;
    let codes = speech_languages(prefs);
    let ui = prefs["uiLanguage"]
        .as_str()
        .and_then(Language::from_code)
        .unwrap_or(Language::En)
        .code();
    let preferred = ModelId::recommended(kind, codes, ui);
    let mut list = if kind == Kind::Dictation {
        // Stable sorting puts the language recommendation first and TinyASR next.
        vec![
            Tinyasr,
            Gigaam4,
            Parakeet,
            CohereNano,
            WhisperTurbo,
            WhisperSmall,
        ]
    } else {
        vec![Gigaam4, WhisperTurbo, WhisperSmall, Whisper]
    };
    let coverage = if codes == "auto" { ui } else { codes };
    list.retain(|id| id.supports_language(coverage));
    list.sort_by_key(|id| *id != preferred);
    list
}

struct Work {
    id: String,
    job: Arc<Job>,
    request: Request,
    draft: Option<Box<draft::Draft>>,
    was_ready: bool,
    previous: Vec<resona_library::Segment>,
    submit: Option<Submission>,
}

#[cfg(test)]
type FixtureDecoder =
    Arc<dyn Fn(ModelId, &AudioSource) -> anyhow::Result<Vec<Segment>> + Send + Sync>;

#[derive(Default)]
pub(crate) struct Queue {
    #[cfg(feature = "test-channel")]
    last_meeting: Option<Arc<performance::Meeting>>,
    #[cfg(test)]
    pub(crate) fixture_decoder: Option<FixtureDecoder>,
    draft: Option<Box<draft::Draft>>,
    dictation: Option<(String, Arc<Job>)>,
    last_order: u64,
    waiting: [VecDeque<Work>; 2],
    pool: Pool,
}

impl Queue {
    pub(crate) fn dictation_pool(&self) -> Pool {
        self.pool.clone()
    }
    pub(crate) fn busy(&self) -> bool {
        self.dictation.is_some() || self.waiting.iter().any(|q| !q.is_empty())
    }
}

fn prepare(
    lib: &mut Library,
    id: String,
    dir: ModelStore,
    submit: Option<Submission>,
    model: Option<ModelId>,
) -> anyhow::Result<Option<Work>> {
    let entry = lib.get(&id).ok_or(resona_library::Error::NotFound)?;
    if matches!(
        entry.status.as_str(),
        "recording" | "processing" | "importing"
    ) {
        return Ok(None);
    }
    anyhow::ensure!(lib.available(&id), "Audio unavailable");
    let mut request = Request::new(lib, entry, dir)?;
    if let Some(model) = model {
        anyhow::ensure!(
            model.supports(request.kind)
                && model.supports_language(speech_languages(lib.settings()))
                && (request.kind != Kind::Dictation || model == request.config.model),
            "Model unavailable for this recording"
        );
        request.config.model = model;
    }
    if request.config.model == ModelId::Openai {
        let consent = openai::Consent::from_settings(lib.settings())
            .filter(|_| lib.is_writable() && !lib.is_preview())
            .ok_or_else(|| anyhow::anyhow!("Select OpenAI and add an API key to transcribe."))?;
        request.config.language = speech_languages(lib.settings()).into();
        request.cloud = Some(Arc::new(consent));
    }
    let previous = entry.segments.clone();
    let was_ready = entry.status == "ready" || !entry.segments.is_empty();
    lib.update(&id, json!({"status":"processing","message":null}))?;
    Ok(Some(Work {
        id,
        job: Arc::default(),
        request,
        draft: None,
        was_ready,
        previous,
        submit,
    }))
}

fn text<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

const NO_SPEECH_RU: &str = "Речь не распознана. Проверьте уровень звука и язык.";
const NO_SPEECH_EN: &str = "No speech detected. Check the audio level and language.";

// An entry can arrive through sync from a device with another UI language.
pub(crate) fn no_speech_detected(entry: &Entry) -> bool {
    matches!(
        entry.extra.get("message").and_then(Value::as_str),
        Some(NO_SPEECH_RU | NO_SPEECH_EN)
    )
}

fn reset(
    lib: &mut Library,
    id: &str,
    was_ready: bool,
    message: Option<&str>,
) -> anyhow::Result<()> {
    let entry = lib.get(id).ok_or(resona_library::Error::NotFound)?;
    if entry.status != "processing" {
        return Ok(());
    }
    let status = if was_ready || !entry.segments.is_empty() {
        "ready"
    } else if message.is_some() {
        "failed"
    } else {
        "pending"
    };
    lib.update(id, json!({"status":status,"message":message}))?;
    Ok(())
}

#[cfg(all(test, windows))]
mod cleanup_test;

struct Transcript {
    original: Option<String>,
    segments: Vec<Segment>,
}

impl Transcript {
    fn apply_cleanup(&mut self, cleaned: Vec<String>) {
        if cleaned.len() != self.segments.len() {
            return;
        }
        for (segment, next) in self.segments.iter_mut().zip(cleaned) {
            segment.text = next;
        }
    }
}

fn prepare_text(prefs: &Value, dictation: bool, mut segments: Vec<Segment>) -> Transcript {
    segments.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.end.total_cmp(&b.end))
    });
    let original = dictation.then(|| text(segments.iter().map(|s| s.text.as_str())));
    if prefs["showVocabulary"] != false
        && let Some(dictionary) = crate::dictionary::Dictionary::parse(&prefs["vocabulary"])
    {
        for segment in &mut segments {
            segment.text = dictionary.replace(&segment.text);
        }
    }
    Transcript { segments, original }
}

fn save(
    lib: &mut Library,
    id: &str,
    transcript: Transcript,
    previous: &[resona_library::Segment],
    source: &AudioSource,
) -> anyhow::Result<String> {
    let entry = lib.get(id).ok_or(resona_library::Error::NotFound)?;
    anyhow::ensure!(
        entry.status == "processing"
            && entry.segments == previous
            && entry.tracks == source.tracks(),
        "Recording changed"
    );
    anyhow::ensure!(
        transcript
            .segments
            .iter()
            .any(|s| !s.text.trim().is_empty()),
        "Empty transcription"
    );
    let mut patch = json!({"status":"ready","segments":transcript.segments,"message":null});
    if let Some(text) = transcript.original {
        patch["originalDictation"] = text.into();
    }
    lib.update(id, patch)?;
    Ok(text(
        lib.get(id)
            .ok_or(resona_library::Error::NotFound)?
            .segments
            .iter()
            .map(|s| s.text.as_str()),
    ))
}

impl Resona {
    fn active_job(&self, dictation: bool) -> Option<&(String, Arc<Job>)> {
        if dictation {
            self.media.speech.dictation.as_ref()
        } else {
            self.asr.as_ref()
        }
    }

    fn transcription_job(&self, id: &str) -> Option<&Arc<Job>> {
        [false, true]
            .into_iter()
            .filter_map(|kind| self.active_job(kind))
            .find(|(key, _)| key == id)
            .map(|(_, job)| job)
            .or_else(|| {
                self.media
                    .speech
                    .waiting
                    .iter()
                    .flatten()
                    .find(|work| work.id == id)
                    .map(|work| &work.job)
            })
    }

    // Both workers have a separate FIFO, but the two surfaces show the first
    // enqueued job not already represented by their own import/overlay UI.
    pub(crate) fn first_transcription(&self, except: Option<&str>) -> Option<(&str, &Arc<Job>)> {
        [false, true]
            .into_iter()
            .filter_map(|kind| {
                self.active_job(kind)
                    .map(|(id, job)| (id.as_str(), job))
                    .filter(|(id, _)| Some(*id) != except)
                    .or_else(|| {
                        self.media.speech.waiting[usize::from(kind)]
                            .front()
                            .filter(|work| Some(work.id.as_str()) != except)
                            .map(|work| (work.id.as_str(), &work.job))
                    })
            })
            .min_by_key(|(_, job)| job.order.get())
    }

    pub(crate) fn transcription_percent(&self, id: &str) -> Option<u8> {
        self.transcription_job(id)
            .map(|job| job.progress.load(Ordering::Relaxed))
    }

    pub(crate) fn warm_dictation(&mut self, id: &str, cx: &mut Context<Self>) {
        let cfg = config(
            self.profile.library.settings(),
            self.profile.model_store(),
            Kind::Dictation,
        );
        self.media.speech.draft = Some(Box::new(draft::Draft::new(id, cfg.clone())));
        if cfg!(test) {
            return;
        }
        let pool = self.media.speech.pool.clone();
        let executor = cx.background_executor().clone();
        cx.background_spawn(async move {
            pool.warm(cfg);
            pool.arm_idle(&executor);
        })
        .detach();
    }

    pub(crate) fn enqueue_transcription(
        &mut self,
        id: String,
        submit: Option<Submission>,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_with_model(id, submit, None, cx);
    }

    fn enqueue_with_model(
        &mut self,
        id: String,
        submit: Option<Submission>,
        model: Option<ModelId>,
        cx: &mut Context<Self>,
    ) {
        if self.erase.busy() || self.transcription_percent(&id).is_some() {
            return;
        }
        let dir = self.profile.model_store();
        match prepare(&mut self.profile.library, id.clone(), dir, submit, model) {
            Ok(Some(mut work)) => {
                self.cancel_analysis(&id, cx);
                let dictation = work.request.kind == Kind::Dictation;
                if dictation {
                    work.draft = self.media.speech.take_draft(&id, &work.request.config);
                    if let Some(draft) = &work.draft {
                        work.job = draft.job.clone();
                    }
                }
                let queue = &mut self.media.speech;
                queue.last_order += 1;
                work.job.order.get_or_init(|| queue.last_order);
                queue.waiting[usize::from(dictation)].push_back(work);
                self.next_transcription(dictation, cx);
            }
            Ok(None) => return,
            Err(error) => {
                self.dictation.finish(&id, false, false);
                self.error = Some(crate::media::localized(self.lang, error.to_string()));
            }
        }
        cx.notify();
    }

    fn next_transcription(&mut self, dictation: bool, cx: &mut Context<Self>) {
        if self.active_job(dictation).is_some() {
            return;
        }
        let Some(Work {
            id,
            job,
            request,
            draft,
            was_ready,
            previous,
            submit,
        }) = self.media.speech.waiting[usize::from(dictation)].pop_front()
        else {
            return;
        };
        let slot = if dictation {
            &mut self.media.speech.dictation
        } else {
            &mut self.asr
        };
        *slot = Some((id.clone(), job.clone()));
        let background = job.clone();
        let source = request.audio.clone();
        let cloud = request.cloud.clone();
        let allowed = cloud.as_ref().is_none_or(|c| {
            c.matches(self.profile.library.settings()) && !self.profile.library.is_preview()
        });
        let pool = self.media.speech.pool.clone();
        let executor = cx.background_executor().clone();
        #[cfg(test)]
        let fixture_decoder = self.media.speech.fixture_decoder.clone();
        #[cfg(feature = "test-channel")]
        let measure = !dictation
            && request.config.model == ModelId::Gigaam4
            && crate::test_tools::test_identity(&self.profile);
        let task = cx.background_spawn(async move {
            anyhow::ensure!(allowed, "OpenAI speech settings changed");
            #[cfg(test)]
            if let Some(decode) = fixture_decoder {
                return decode(request.config.model, &request.audio);
            }
            let prefix = match draft {
                Some(draft) => draft.finish().await,
                None => draft::Prefix::default(),
            };
            let result = request.recognize(
                &background,
                &pool,
                prefix,
                #[cfg(feature = "test-channel")]
                measure,
            );
            if dictation {
                pool.arm_idle(&executor);
            }
            result
        });
        let current = job.clone();
        let consent = if dictation {
            Consent::from_settings(self.profile.library.settings()).map(Arc::new)
        } else {
            None
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let no_speech = result
                .as_ref()
                .is_ok_and(|segments| !segments.iter().any(|s| !s.text.trim().is_empty()));
            let mut result = this.update(cx, |app, _| {
                result.map(|parts| prepare_text(app.profile.library.settings(), dictation, parts))
            })?;
            if !no_speech && let (Some(consent), Ok(transcript)) = (consent, &mut result) {
                let texts = transcript.segments.iter().map(|s| s.text.clone()).collect();
                let allowed = |cx: &mut AsyncApp| {
                    !job.canceled()
                        && this
                            .update(cx, |app, _| {
                                let library = &app.profile.library;
                                !library.is_preview()
                                    && library.is_writable()
                                    && library.get(&id).is_some_and(|e| e.status == "processing")
                                    && app
                                        .active_job(true)
                                        .is_some_and(|(_, j)| Arc::ptr_eq(j, &job))
                                    && consent.matches(library.settings())
                            })
                            .unwrap_or(false)
                };
                if let Some(cleaned) = cleanup::request(consent.clone(), texts, cx, allowed).await {
                    transcript.apply_cleanup(cleaned);
                }
            }
            this.update(cx, |app, cx| {
                if !app
                    .active_job(dictation)
                    .is_some_and(|(_, j)| Arc::ptr_eq(j, &job))
                {
                    return;
                }
                if dictation {
                    app.media.speech.dictation = None;
                } else {
                    app.asr = None;
                }
                let outcome = if job.canceled() {
                    reset(&mut app.profile.library, &id, was_ready, None).map(|_| None)
                } else if no_speech {
                    Err(anyhow::anyhow!(app.lang.t(NO_SPEECH_RU, NO_SPEECH_EN)))
                } else {
                    result
                        .and_then(|segments| {
                            save(&mut app.profile.library, &id, segments, &previous, &source)
                        })
                        .map(Some)
                };
                match outcome {
                    Ok(Some(text)) => {
                        #[cfg(feature = "test-channel")]
                        if let Some(stats) = job.measured.lock().unwrap().take() {
                            app.media.speech.last_meeting = Some(Arc::new(stats));
                        }
                        if app.current.as_ref() == Some(&id) {
                            app.tab = Tab::Transcript;
                            app.editing = None;
                        }
                        if dictation {
                            app.saved_dictation(&id, submit, &text);
                        } else {
                            app.auto_analyze(&id, cx);
                        }
                    }
                    Ok(None) => {
                        if dictation {
                            app.dictation.finish(&id, false, false);
                        }
                    }
                    Err(error) => {
                        let message = crate::media::localized(app.lang, error.to_string());
                        app.error = Some(
                            reset(&mut app.profile.library, &id, was_ready, Some(&message))
                                .err()
                                .map(|e| e.to_string())
                                .unwrap_or(message),
                        );
                        if dictation {
                            app.dictation.finish(&id, false, no_speech);
                        }
                    }
                }
                app.next_transcription(dictation, cx);
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !this.update(cx, |app, cx| {
                    let active = app
                        .active_job(dictation)
                        .is_some_and(|(_, j)| Arc::ptr_eq(j, &current));
                    if active {
                        if let Some(consent) = cloud.as_ref()
                            && (!consent.matches(app.profile.library.settings())
                                || app.profile.library.is_preview()
                                || !app.profile.library.is_writable())
                        {
                            current.stop();
                        }
                        cx.notify();
                    }
                    active
                })? {
                    break;
                }
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    pub(crate) fn transcribe_with_model(
        &mut self,
        id: String,
        model: ModelId,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_with_model(id, None, Some(model), cx);
    }

    pub(crate) fn cancel_transcription(&mut self, id: &str) {
        for kind in [false, true] {
            if let Some((_, job)) = self.active_job(kind).filter(|(key, _)| key == id) {
                job.stop();
                return;
            }
            let waiting = &mut self.media.speech.waiting[usize::from(kind)];
            if let Some(index) = waiting.iter().position(|work| work.id == id) {
                let work = waiting.remove(index).unwrap();
                if let Err(e) = reset(&mut self.profile.library, id, work.was_ready, None) {
                    self.error = Some(e.to_string());
                }
                if kind {
                    self.dictation.finish(id, false, false);
                }
                return;
            }
        }
    }

    pub fn cancel_asr(&mut self) {
        for jobs in &mut self.media.speech.waiting {
            for work in jobs.drain(..) {
                if let Err(e) = reset(&mut self.profile.library, &work.id, work.was_ready, None) {
                    self.error = Some(e.to_string());
                }
            }
        }
        for kind in [false, true] {
            if let Some((_, job)) = self.active_job(kind) {
                job.stop();
            }
        }
    }

    pub fn asr_action(&self, entry: &Entry, narrow: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let row = div().flex().items_center().gap(px(8.));
        let id = entry.id.clone();
        if let Some(percent) = self.transcription_percent(&id) {
            let label = l.t("Отменить", "Cancel");
            return row.child(format!("{percent}%")).child(
                p.secondary_button("cancel-transcription", label)
                    .h(px(34.))
                    .when(narrow, |el| {
                        el.w(px(34.))
                            .child(crate::style::icon(include_bytes!("../art/X.svg"), 16.))
                    })
                    .when(!narrow, |el| el.px(px(12.)).child(label))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.cancel_transcription(&id);
                        cx.notify();
                    })),
            );
        }
        if entry.status == "processing" || !self.row_audio(entry) {
            return row;
        }
        self.transcription_buttons(entry, narrow, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelId, ModelStore, Segment, config, prepare, prepare_text, reset, save};
    use resona_audio::{Channel, Kind, encode};
    use resona_library::{Entry, Library};
    use serde_json::json;

    #[test]
    fn shared_speech_selection_survives_reopen_and_migrates_telegram_pairs() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        let store = ModelStore::new(dir.path().join("models"));
        let cfg = |lib: &Library, kind| config(lib.settings(), store.clone(), kind);
        lib.update_settings(json!({"dictation":"tinyasr","language":"auto","meeting":"gigaam4"}))?;
        assert_eq!(super::checked_languages(lib.settings()), "ru,en,uk");
        assert_eq!(cfg(&lib, Kind::Dictation).language, "auto");
        lib.update_settings(json!({"tinyasrLanguages":"ru,en"}))?;
        drop(lib);
        let mut lib = Library::open_writable(dir.path())?;
        assert_eq!(cfg(&lib, Kind::Dictation).language, "ru,en");
        assert_eq!(cfg(&lib, Kind::Meeting).language, "auto");
        lib.update_settings(json!({"tinyasrLanguages":"inherit","language":"uk"}))?;
        for kind in [Kind::Dictation, Kind::Meeting, Kind::Note] {
            assert_eq!(cfg(&lib, kind).language, "uk");
        }
        lib.update_settings(json!({"language":"en,uk"}))?;
        drop(lib);
        let lib = Library::open_writable(dir.path())?;
        assert_eq!(cfg(&lib, Kind::Dictation).language, "en,uk");
        assert_eq!(cfg(&lib, Kind::Note).model, ModelId::WhisperTurbo);
        Ok(())
    }

    #[test]
    fn both_model_lists_cover_the_full_speech_selection() {
        use ModelId::*;
        let mut prefs = json!({"dictation":"tinyasr","meeting":"gigaam4"});
        for (ui, selection, first, meeting) in [
            ("ru", "ru,en", Gigaam4, Gigaam4),
            ("en", "ru,en", Parakeet, WhisperTurbo),
            ("ru", "ru,en,uk", Parakeet, WhisperTurbo),
            ("ru", "es,pt", CohereNano, WhisperTurbo),
            ("es", "zh,pt", CohereNano, WhisperTurbo),
            ("zh", "ru", Gigaam4, Gigaam4),
            ("zh", "auto", CohereNano, WhisperTurbo),
        ] {
            prefs["uiLanguage"] = ui.into();
            prefs["language"] = selection.into();
            for (kind, expected) in [(Kind::Dictation, first), (Kind::Meeting, meeting)] {
                let list = super::model_choices(&prefs, kind);
                assert_eq!(list[0], expected);
                assert!(
                    list.iter()
                        .all(|model| model.supports_language(if selection == "auto" {
                            ui
                        } else {
                            selection
                        }))
                );
            }
        }
        for locale in crate::Language::ALL {
            prefs["uiLanguage"] = locale.code().into();
            let codes = resona_library::SPEECH_LANGUAGES;
            for mask in 1..1usize << codes.len() {
                let choice = codes
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, code)| (mask & (1 << i) != 0).then_some(code))
                    .collect::<Vec<_>>()
                    .join(",");
                prefs["language"] = choice.clone().into();
                for kind in [Kind::Dictation, Kind::Meeting] {
                    let list = super::model_choices(&prefs, kind);
                    assert!(!list.is_empty());
                    assert!(list.contains(&super::selected(&prefs, kind)));
                    assert!(
                        list.iter()
                            .all(|id| id.supports(kind) && id.supports_language(&choice))
                    );
                    if kind == Kind::Dictation {
                        assert!(!list.contains(&Whisper));
                        assert_eq!(
                            list.contains(&CohereNano),
                            CohereNano.supports_language(&choice)
                        );
                    } else if choice.contains("zh") {
                        assert_eq!(list, [WhisperTurbo, WhisperSmall, Whisper]);
                    }
                }
            }
        }
    }

    fn fixture(lib: &mut Library) -> anyhow::Result<String> {
        fixture_kind(lib, "dictation")
    }

    pub(super) fn fixture_kind(lib: &mut Library, kind: &str) -> anyhow::Result<String> {
        let mut entry = Entry::new(kind, "Synthetic");
        entry.status = "pending".into();
        entry.notes = "Preserve me".into();
        let id = entry.id.clone();
        lib.put(entry)?;
        let file = "mic-000000.flac";
        lib.write_audio(&id, file, &encode(&[12; 1600])?)?;
        lib.update(&id,json!({"duration":100,"tracks":[{"name":file,"channel":"mic","start":0,"samples":1600}]}))?;
        Ok(id)
    }

    #[test]
    fn one_off_meeting_keeps_preferences_and_rejects_stale_results() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        lib.update_settings(
            json!({"meeting":"gigaam4","dictation":"parakeet","keys":{"openai":"test-only"}}),
        )?;
        let patch =
            |text: &str| json!({"segments":[{"text":text,"channel":"mic","start":0,"end":100}]});
        for kind in ["meeting", "note"] {
            let id = fixture_kind(&mut lib, kind)?;
            lib.update(&id, patch("previous"))?;
            let launch = |lib: &mut Library, model| {
                prepare(
                    lib,
                    id.clone(),
                    ModelStore::new(dir.path()),
                    None,
                    Some(model),
                )
            };
            for denied in [ModelId::Openai, ModelId::Parakeet, ModelId::Sortformer] {
                assert!(launch(&mut lib, denied).is_err());
                assert_eq!(lib.get(&id).unwrap().status, "pending");
            }
            let work = launch(&mut lib, ModelId::WhisperTurbo)?.unwrap();
            assert_eq!(work.request.config.model, ModelId::WhisperTurbo);
            assert!(work.request.cloud.is_none());
            assert_eq!(lib.settings()["meeting"], "gigaam4");
            assert_eq!(lib.get(&id).unwrap().segments[0].text, "previous");
            assert!(launch(&mut lib, ModelId::Whisper)?.is_none());
            lib.update(&id, patch("corrected meanwhile"))?;
            let next = prepare_text(
                lib.settings(),
                false,
                vec![Segment {
                    channel: Channel::Mic,
                    start: 0.,
                    end: 100.,
                    text: "stale".into(),
                    turn_start: false,
                }],
            );
            assert!(save(&mut lib, &id, next, &work.previous, &work.request.audio).is_err());
            reset(&mut lib, &id, work.was_ready, None)?;
            let e = lib.get(&id).unwrap();
            assert_eq!(e.segments[0].text, "corrected meanwhile");
            assert_eq!(e.status, "ready");
            let tracks = e.tracks.clone();
            let mut missing = tracks.clone();
            missing[0].name = "mic-000003.flac".into();
            lib.update(&id, json!({"tracks":missing}))?;
            assert!(launch(&mut lib, ModelId::Whisper).is_err());
            assert_eq!(lib.get(&id).unwrap().status, "ready");
        }
        Ok(())
    }

    #[test]
    fn retry_preserves_previous_text_on_error_and_while_canceling() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        let id = fixture(&mut lib)?;
        lib.update_settings(
            json!({"showVocabulary":true,"vocabulary":[{"term":"GPUI","aliases":["джипи"]}]}),
        )?;
        let launch =
            |lib: &mut Library| prepare(lib, id.clone(), ModelStore::new(dir.path()), None, None);
        assert!(launch(&mut lib)?.is_some());
        assert!(launch(&mut lib)?.is_none());
        reset(&mut lib, &id, false, None)?;
        assert_eq!(lib.get(&id).unwrap().status, "pending");
        assert!(launch(&mut lib)?.is_some());
        let segment = |start: f64, text: &str| Segment {
            start,
            end: start + 40.,
            channel: Channel::Mic,
            text: text.into(),
            turn_start: false,
        };
        let transcript = prepare_text(
            lib.settings(),
            true,
            vec![segment(50., " джипи\n"), segment(0., "  Проверяем")],
        );
        let source = lib.audio_source(&id)?;
        let result = save(&mut lib, &id, transcript, &[], &source)?;
        assert_eq!(result, "Проверяем GPUI");
        let ready = lib.get(&id).unwrap().clone();
        assert_eq!(ready.extra["originalDictation"], "Проверяем джипи");
        for error in [Some("decoder failed"), None] {
            let work = launch(&mut lib)?.unwrap();
            assert!(work.was_ready);
            assert!(launch(&mut lib)?.is_none());
            reset(&mut lib, &id, work.was_ready, error)?;
            let current = lib.get(&id).unwrap();
            assert_eq!(current.status, "ready");
            assert_eq!(current.segments, ready.segments);
            assert_eq!(current.tracks, ready.tracks);
            assert_eq!(current.notes, ready.notes);
            assert_eq!(
                current.extra["originalDictation"],
                ready.extra["originalDictation"]
            );
        }
        Ok(())
    }
}
