#[cfg(all(test, windows))]
mod download_test;
mod stream;
mod voice;
pub(crate) const DICTATION_HINT: &str = "dictation-model-needed";
use crate::Resona;
use gpui::{AppContext, Context, TaskExt};
use resona_audio::{
    Kind,
    speech::{ModelId, ModelInfo, ModelStore},
};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

impl crate::Profile {
    pub(crate) fn model_store(&self) -> ModelStore {
        let store = ModelStore::new(self.models());
        #[cfg(feature = "test-channel")]
        {
            // Installed speech models are large. Reuse verified weights through
            // the existing read-only fallback, never direct downloads to Electron.
            let source = if self.using_original() {
                self.original_profile().ok()
            } else if self.local_workspace.0 {
                crate::profile::electron_import_profile(self.explicit_profile)
            } else {
                None
            };
            if let Some(profile) = source
                && let Ok(linked) = store.clone().with_fallback(profile.join("models"))
            {
                return linked;
            }
        }
        store
    }
}

pub const fn name(id: ModelId) -> &'static str {
    match id {
        ModelId::Silero => "Silero VAD",
        ModelId::Whisper => "Whisper Large v3",
        ModelId::WhisperTurbo => "Whisper Turbo",
        ModelId::WhisperSmall => "Whisper Small",
        ModelId::Parakeet => "Parakeet Ultra",
        ModelId::CohereNano => "Cohere Transcribe 2 Nano",
        ModelId::Gigaam => "GigaAM v3",
        ModelId::Gigaam4 => "GigaAM v4",
        ModelId::Tinyasr => "Telegram TinyASR",
        ModelId::Sortformer => "Sortformer",
        ModelId::Openai => "OpenAI API",
    }
}

#[derive(Default)]
struct Download {
    fraction: AtomicU64,
    speed: AtomicU64,
    cancel: AtomicBool,
    client: OnceLock<ureq::Agent>,
}

struct Transfer {
    id: ModelId,
    job: Arc<Download>,
    choose: Vec<Kind>,
}

#[derive(Default)]
pub struct Inventory {
    available: Vec<ModelInfo>,
    pub(crate) missing_dictation_model: bool,
    panel: voice::Panel,
    loading: Vec<Transfer>,
    polling: bool,
}

impl Inventory {
    #[cfg(test)]
    pub(crate) fn fixture_installed(&mut self, id: ModelId) {
        self.available
            .iter_mut()
            .find(|item| item.id == id)
            .expect("known model")
            .installed = true;
    }
    pub(crate) fn available(&self) -> &[ModelInfo] {
        &self.available
    }
    pub(crate) fn progress(&self) -> Option<(ModelId, u8)> {
        self.loading.first().map(|t| (t.id, t.job.percent()))
    }

    fn transfer(&self, id: ModelId) -> Option<&Transfer> {
        self.loading.iter().find(|t| t.id == id)
    }
}

impl Drop for Inventory {
    fn drop(&mut self) {
        for transfer in &self.loading {
            transfer.job.stop();
        }
    }
}

fn install(store: ModelStore, id: ModelId, job: &Download) -> anyhow::Result<()> {
    if store.list()?.iter().any(|m| m.id == id && m.detached) {
        if !job.cancel.load(Ordering::Acquire) {
            store.set_detached(id, false)?;
        }
        return Ok(());
    }
    anyhow::ensure!(!cfg!(test), "Network disabled for model tests");
    fetch_model(store, id, job)
}

fn fetch_model(store: ModelStore, id: ModelId, job: &Download) -> anyhow::Result<()> {
    let spec = id.spec().ok_or(resona_audio::speech::SpeechError::Model)?;
    let urls = std::iter::once(&spec.url)
        .chain(&spec.append)
        .cloned()
        .collect();
    job.save(store, id, job.fetch_all(urls)?)
}

impl Download {
    fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
        // A flag alone cannot interrupt a socket waiting for headers or bytes.
        // Each transfer owns its connection pool, including all CUDA files.
        if let Some(client) = self.client.get() {
            client.clone().shutdown();
        }
    }

    #[cfg(windows)]
    fn fetch(&self, url: &str) -> std::io::Result<stream::Body<'_>> {
        self.fetch_all(vec![url.to_owned()])
    }

    fn fetch_all(&self, urls: Vec<String>) -> std::io::Result<stream::Body<'_>> {
        let client = self.client.get_or_init(download_client);
        if self.cancel.load(Ordering::Acquire) {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        stream::Body::open(client.clone(), urls, &self.cancel)
    }

    fn publish(&self, progress: f64, speed: f64) {
        self.speed.store(speed.max(0.) as u64, Ordering::Relaxed);
        self.fraction
            .store(progress.clamp(0., 1.).to_bits(), Ordering::Release);
    }

    fn fraction(&self) -> f64 {
        f64::from_bits(self.fraction.load(Ordering::Acquire))
    }

    fn percent(&self) -> u8 {
        (self.fraction() * 100.).floor() as u8
    }

    fn save(
        &self,
        store: ModelStore,
        id: ModelId,
        source: impl std::io::Read,
    ) -> anyhow::Result<()> {
        store.install_from(id, source, &self.cancel, |progress, speed| {
            self.publish(progress, speed);
        })?;
        Ok(())
    }
}

fn download_error(l: crate::Language, error: &anyhow::Error) -> &'static str {
    use resona_audio::speech::SpeechError;
    use std::io;
    let full = error.chain().any(|cause| {
        let io = match cause.downcast_ref::<SpeechError>() {
            Some(SpeechError::Io(e)) => Some(e),
            _ => cause.downcast_ref::<io::Error>(),
        };
        io.is_some_and(|e| e.kind() == io::ErrorKind::StorageFull)
    });
    if full {
        l.t(
            "Недостаточно места для модели.",
            "Not enough space for the model.",
        )
    } else {
        l.t(
            "Не удалось скачать модель. Проверьте соединение и повторите попытку.",
            "Could not download the model. Check your connection and try again.",
        )
    }
}

fn download_client() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(3600)))
        .build()
        .new_agent()
}

impl Resona {
    // This is a device-local hint. Model availability doesn't travel with a synced library.
    pub(crate) fn mark_missing_dictation_model(&mut self) {
        if !self.models.missing_dictation_model {
            self.models.missing_dictation_model = true;
            let _ = std::fs::File::create_new(self.profile.path().join(DICTATION_HINT));
        }
    }

    pub(crate) fn clear_missing_dictation_model(&mut self) {
        if self.models.missing_dictation_model {
            self.models.missing_dictation_model = false;
            self.clear_model_notice();
            let _ = std::fs::remove_file(self.profile.path().join(DICTATION_HINT));
        }
    }

    fn check_dictation_hint(&mut self) {
        if self.models.missing_dictation_model {
            let id = crate::speech::selected(self.profile.library.settings(), Kind::Dictation);
            if matches!(self.profile.model_store().resolve(id), Ok(Some(_))) {
                self.clear_missing_dictation_model();
            }
        }
    }

    pub fn refresh_models(&mut self) {
        self.models.missing_dictation_model |= self.profile.path().join(DICTATION_HINT).is_file();
        self.check_dictation_hint();
        let store = self.profile.model_store();
        #[cfg(all(windows, target_arch = "x86_64"))]
        self.refresh_cuda(&store);
        match store.list() {
            Ok(items) => self.models.available = items,
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub(crate) fn download(&mut self, id: ModelId, cx: &mut Context<Self>) {
        // The sequential first-run guide uses one action to start and stop its active model.
        if let Some(transfer) = self.models.transfer(id) {
            transfer.job.stop();
            cx.notify();
        } else {
            self.download_for(id, None, cx);
        }
    }
    fn download_for(&mut self, id: ModelId, choose: Option<Kind>, cx: &mut Context<Self>) {
        self.begin_download(id, choose, install, cx);
    }
    fn begin_download(
        &mut self,
        id: ModelId,
        choose: Option<Kind>,
        transfer: impl FnOnce(ModelStore, ModelId, &Download) -> anyhow::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.erase.busy() || self.models.panel.removing.is_some() {
            return;
        }
        // Both pickers and the catalog share one install per model. Selecting a
        // different target must not let an older completion overwrite the draft.
        if let Some(kind) = choose {
            for active in &mut self.models.loading {
                active.choose.retain(|&selected| selected != kind);
            }
        }
        if let Some(active) = self.models.loading.iter_mut().find(|t| t.id == id) {
            active.choose.extend(choose);
            cx.notify();
            return;
        }
        let job = Arc::new(Download::default());
        let store = self.profile.model_store();
        self.models.loading.push(Transfer {
            id,
            job: job.clone(),
            choose: choose.into_iter().collect(),
        });
        let worker = job.clone();
        let owner = store.clone();
        let task = cx.background_spawn(async move { transfer(store, id, &worker) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                let Some(index) = app
                    .models
                    .loading
                    .iter()
                    .position(|t| Arc::ptr_eq(&t.job, &job))
                else {
                    return;
                };
                let active = app.models.loading.remove(index);
                let cancelled =
                    job.cancel.load(Ordering::Acquire) || app.profile.model_store() != owner;
                app.refresh_models();
                if !cancelled {
                    if let Err(e) = result {
                        app.error = Some(download_error(app.lang, &e).into());
                    } else if app
                        .models
                        .available
                        .iter()
                        .any(|m| m.id == id && m.installed)
                    {
                        for kind in active.choose {
                            app.set_voice_model(id, kind, cx);
                        }
                    }
                }
                app.guide_download_finished(id, cancelled, cx);
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
        if self.models.polling {
            return;
        }
        self.models.polling = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if !this.update(cx, |app, cx| {
                    app.models.polling = !app.models.loading.is_empty();
                    if app.models.polling {
                        cx.notify();
                    }
                    app.models.polling
                })? {
                    break;
                }
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
    }

    pub fn save_setting(&mut self, patch: serde_json::Value, cx: &mut Context<Self>) {
        if let Err(e) = self.profile.library.update_settings(patch) {
            self.error = Some(e.to_string());
        }
        cx.notify();
    }
}
