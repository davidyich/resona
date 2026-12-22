//! Recognition may run while the microphone is still open. Keep one read
//! in flight and never publish an unfinished dictation into the library.
use super::{AudioSource, Config, Job, Library, Pool, Queue, Resona, Segment};
use async_channel::{Receiver, TryRecvError};
use gpui::{AppContext, Context};
use resona_audio::speech::DictationPass;
use std::sync::Arc;

#[cfg(all(test, windows))]
mod test;

#[derive(Default)]
pub(super) struct Prefix {
    through: usize,
    segments: Vec<Segment>,
    source: Option<AudioSource>,
}

impl Prefix {
    fn matches(&self, source: &AudioSource) -> bool {
        self.source.as_ref().is_none_or(|old| {
            old.id() == source.id()
                && source.tracks().starts_with(old.tracks())
                && source.tracks()[old.tracks().len()..]
                    .iter()
                    .all(|track| track.channel == "mic" && track.start * 16. >= self.through as f64)
        })
    }

    pub(super) fn complete(
        mut self,
        pool: &Pool,
        config: Config,
        source: &AudioSource,
        duration: f64,
        job: &Job,
    ) -> anyhow::Result<Vec<Segment>> {
        if self.through == 0
            || !self.matches(source)
            || self.through > (duration * 16.).round() as usize
        {
            return pool.recognize(config, source, duration, job);
        }
        let pass = DictationPass {
            through: self.through,
            preparing: false,
        };
        let (_, tail) = pool.recognize_pass(config, source, duration, pass, job)?;
        self.segments.extend(tail);
        Ok(self.segments)
    }
}

struct Update {
    source: AudioSource,
    through: usize,
    segments: Vec<Segment>,
}

pub(super) struct Draft {
    pub(super) id: String,
    pub(super) config: Config,
    pub(super) job: Arc<Job>,
    prefix: Prefix,
    running: Option<Receiver<Option<Update>>>,
    failed: bool,
}

impl Drop for Draft {
    fn drop(&mut self) {
        if self.running.is_some() {
            self.job.stop();
        }
    }
}

impl Draft {
    pub(super) fn new(id: &str, config: Config) -> Self {
        Self {
            id: id.into(),
            config,
            job: Arc::default(),
            prefix: Prefix::default(),
            running: None,
            failed: false,
        }
    }

    fn accept(&mut self, update: Option<Update>) {
        self.running = None;
        if let Some(update) = update {
            self.prefix.segments.extend(update.segments);
            self.prefix.through = update.through;
            self.prefix.source = Some(update.source);
        } else {
            // Foreground recognition can retry the failed region with the
            // previous good prefix and a freshly started worker.
            self.failed = true;
        }
    }

    pub(super) async fn finish(mut self) -> Prefix {
        if let Some(rx) = &self.running {
            let update = rx.recv().await.ok().flatten();
            self.accept(update);
        }
        std::mem::take(&mut self.prefix)
    }

    fn prepare(&mut self, lib: &Library, pool: &Pool, cx: &mut Context<Resona>) {
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(update) => self.accept(update),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Closed) => self.accept(None),
            }
        }
        if self.failed || self.job.canceled() {
            return;
        }
        let Some(entry) = lib
            .get(&self.id)
            .filter(|e| e.kind == "dictation" && e.status == "recording")
        else {
            return;
        };
        let duration = entry.duration;
        let pass = DictationPass {
            through: self.prefix.through,
            preparing: true,
        };
        if !pass.ready(duration) {
            return;
        }
        let Ok(source) = lib.audio_source(&self.id) else {
            return;
        };
        if !self.prefix.matches(&source) {
            self.failed = true;
            return;
        }

        let (sender, rx) = async_channel::bounded(1);
        self.running = Some(rx);
        let config = self.config.clone();
        let job = self.job.clone();
        let pool = pool.clone();
        let executor = cx.background_executor().clone();
        cx.background_spawn(async move {
            let update = pool
                .recognize_pass(config, &source, duration, pass, &job)
                .ok()
                .map(|(through, segments)| Update {
                    source,
                    through,
                    segments,
                });
            pool.arm_idle(&executor);
            let _ = sender.try_send(update);
        })
        .detach();
    }
}

impl Queue {
    pub(super) fn take_draft(&mut self, id: &str, config: &Config) -> Option<Box<Draft>> {
        self.draft
            .take_if(|draft| draft.id == id)
            .filter(|draft| &draft.config == config)
    }

    pub(crate) fn saved_dictation(&mut self, id: &str, lib: &Library, cx: &mut Context<Resona>) {
        if let Some(draft) = self.draft.as_mut().filter(|draft| draft.id == id) {
            draft.prepare(lib, &self.pool, cx);
        }
    }

    pub(crate) fn cancel_draft(&mut self, id: &str) {
        self.draft.take_if(|draft| draft.id == id);
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Draft, Library, Prefix, Queue};
    use resona_audio::speech::{ModelId, ModelStore};
    use resona_library::Entry;
    use serde_json::json;

    #[test]
    fn pending_work_cannot_follow_a_different_recording_model_vad_or_language() {
        let config = Config {
            store: ModelStore::new("fixture"),
            model: ModelId::Gigaam4,
            language: "ru".into(),
            silence: true,
        };
        for changed in [
            Config {
                model: ModelId::Parakeet,
                ..config.clone()
            },
            Config {
                language: "en".into(),
                ..config.clone()
            },
            Config {
                silence: false,
                ..config.clone()
            },
        ] {
            let mut queue = Queue::default();
            let mut draft = Draft::new("recording", config.clone());
            let job = draft.job.clone();
            let (_tx, rx) = async_channel::bounded(1);
            draft.running = Some(rx);
            queue.draft = Some(Box::new(draft));
            assert!(queue.take_draft("another", &config).is_none());
            assert!(!job.canceled());
            assert!(queue.take_draft("recording", &changed).is_none());
            assert!(job.canceled() && queue.draft.is_none());
        }
    }

    #[test]
    fn silent_window_is_reusable_only_while_recorded_tracks_still_match() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut lib = Library::open_writable(dir.path())?;
        let entry = Entry::new("dictation", "Synthetic");
        let id = entry.id.clone();
        lib.put(entry)?;
        let first = json!({"channel":"mic","name":"mic-000000.flac","start":0,"samples":480000});
        lib.update(&id, json!({"tracks":[first], "duration":30000}))?;
        let prefix = Prefix {
            through: 21 * 16000,
            segments: vec![],
            source: Some(lib.audio_source(&id)?),
        };
        let tail = json!({"channel":"mic","name":"mic-000001.flac","start":30000,"samples":1600});
        lib.update(&id, json!({"tracks":[first, tail], "duration":30100}))?;
        assert!(prefix.matches(&lib.audio_source(&id)?));
        lib.update(&id, json!({"tracks":[tail]}))?;
        assert!(!prefix.matches(&lib.audio_source(&id)?));
        Ok(())
    }
}
