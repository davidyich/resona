//! Dictation uses the standard bundle in its own copy of this executable.
//! In particular, never bind Windows GGML DLLs from the CUDA meeting pack
//! and the CPU/Vulkan pack in the same process. FLAC is requested by name
//! from the host's read-only snapshot. No library keys cross this pipe.
use crate::speech::{
    Job,
    pipe::{FRAME_LIMIT, Pipe, emit, frame, read},
};
#[cfg(test)]
use anyhow::Context;
use anyhow::{Result, bail, ensure};
use resona_audio::{
    self as audio, Kind, Track,
    speech::{DictationPass, ModelId, ModelStore, Recognizer, Recording, Segment, native::Runtime},
};
use resona_library::AudioSource;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

const ARG: &str = "--resona-dictation-worker";
const FLAC_LIMIT: usize = 6 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(60);

fn serve() -> Result<()> {
    let mut input = BufReader::new(io::stdin());
    let (path, fallback, id, language, silence): (PathBuf, Option<PathBuf>, ModelId, String, bool) =
        serde_json::from_slice(&read(&mut input, 64 * 1024)?)?;
    ensure!(
        path.is_absolute() && id.supports(Kind::Dictation),
        "Invalid dictation model"
    );
    let mut store = ModelStore::new(path);
    if let Some(source) = fallback {
        ensure!(source.is_absolute(), "Invalid model directory");
        store = store.with_fallback(source)?;
    }
    let models = store.models(id, silence, false)?;
    let (runtime, policy) = Runtime::for_model(&store, id, Kind::Dictation)?;
    let mut engine = Recognizer::new(&runtime, models, policy, &language);
    engine.warm()?;
    while !input.fill_buf()?.is_empty() {
        let (duration, tracks, pass): (f64, Vec<Track>, DictationPass) =
            serde_json::from_slice(&read(&mut input, FRAME_LIMIT)?)?;
        let recording = Recording {
            kind: Kind::Dictation,
            duration,
            tracks: &tracks,
        };
        let (through, segments) = engine.recognize_pass(
            recording,
            pass,
            |name| {
                emit(json!({"read":name}))
                    .and_then(|_| read(&mut input, FLAC_LIMIT))
                    .map_err(|_| audio::Error::Interrupted)
            },
            &AtomicBool::new(false),
            |progress| {
                let _ = emit(json!({"progress":progress}));
            },
        )?;
        emit(json!({"through": through, "done":segments}))?;
    }
    Ok(())
}

pub fn dictation_worker() -> Option<Result<()>> {
    if std::env::args_os().nth(1)?.to_str() != Some(ARG) {
        return None;
    }
    Some(serve().inspect_err(|err| {
        let _ = emit(json!({"error":err.to_string()}));
    }))
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Config {
    pub store: ModelStore,
    pub model: ModelId,
    pub language: String,
    pub silence: bool,
}

struct Process {
    config: Config,
    used: Instant,
    pipe: Pipe,
}

impl Process {
    fn start(config: Config, exe: &Path) -> Result<Self> {
        let mut process = Self {
            config,
            used: Instant::now(),
            pipe: Pipe::start(exe, ARG)?,
        };
        let c = &process.config;
        frame(
            &mut process.pipe.sender,
            &serde_json::to_vec(&(
                c.store.dir(),
                c.store.fallback_dir(),
                c.model,
                &c.language,
                c.silence,
            ))?,
        )?;
        Ok(process)
    }

    fn recognize(
        &mut self,
        source: &AudioSource,
        duration: f64,
        pass: DictationPass,
        job: &Job,
    ) -> Result<(usize, Vec<Segment>)> {
        ensure!(!job.canceled(), "Canceled");
        frame(
            &mut self.pipe.sender,
            &serde_json::to_vec(&(duration, source.tracks(), pass))?,
        )?;
        loop {
            ensure!(!job.canceled(), "Canceled");
            let mut answer: Value =
                serde_json::from_slice(&read(&mut self.pipe.receiver, FRAME_LIMIT)?)?;
            if let Some(name) = answer["read"].as_str() {
                let flac = source.read_audio(name)?;
                ensure!(flac.len() <= FLAC_LIMIT, "Invalid audio chunk");
                frame(&mut self.pipe.sender, &flac)?;
            } else if let Some(progress) = answer["progress"].as_f64() {
                job.progress(progress);
            } else if let Some(error) = answer["error"].as_str() {
                bail!("{}", error);
            } else {
                let through: usize = serde_json::from_value(answer["through"].take())?;
                ensure!(
                    through >= pass.through && through <= (duration * 16.).round() as usize,
                    "Invalid dictation boundary"
                );
                return Ok((through, serde_json::from_value(answer["done"].take())?));
            }
        }
    }
}

#[derive(Default, Clone)]
pub(crate) struct Pool {
    slot: Arc<Mutex<Option<Process>>>,
    #[cfg(test)]
    executable: Option<PathBuf>,
}
impl Pool {
    pub(crate) fn release(&self) {
        if let Ok(mut slot) = self.slot.lock() {
            *slot = None;
        }
    }
    // The timer never keeps the application alive. A later request reuses
    // the same process, but makes this timer stale even if its model matches.
    pub fn arm_idle(&self, executor: &gpui::BackgroundExecutor) {
        let pool = Arc::downgrade(&self.slot);
        let deadline = Instant::now();
        let timer = executor.timer(IDLE);
        executor
            .spawn(async move {
                timer.await;
                if let Some(pool) = pool.upgrade()
                    && let Ok(mut slot) = pool.try_lock()
                    && slot.as_ref().is_some_and(|p| p.used <= deadline)
                {
                    *slot = None;
                }
            })
            .detach();
    }

    fn prepare<'a>(
        &self,
        slot: &'a mut Option<Process>,
        config: &Config,
    ) -> Result<&'a mut Process> {
        let replace = match slot {
            Some(proc) if &proc.config == config => {
                proc.pipe.child.lock().unwrap().try_wait()?.is_some()
            }
            _ => true,
        };
        if replace {
            *slot = None;
            #[cfg(test)]
            let exe = self
                .executable
                .as_ref()
                .context("No isolated test worker")?;
            #[cfg(not(test))]
            let exe = &std::env::current_exe()?;
            *slot = Some(Process::start(config.clone(), exe)?);
        }
        let process = slot.as_mut().unwrap();
        process.used = Instant::now();
        Ok(process)
    }

    pub fn warm(&self, config: Config) {
        if let Ok(mut slot) = self.slot.try_lock() {
            let _ = self.prepare(&mut slot, &config);
        }
    }

    pub fn recognize(
        &self,
        config: Config,
        source: &AudioSource,
        duration: f64,
        job: &Job,
    ) -> Result<Vec<Segment>> {
        self.recognize_pass(config, source, duration, DictationPass::default(), job)
            .map(|(_, segments)| segments)
    }

    pub fn recognize_pass(
        &self,
        config: Config,
        source: &AudioSource,
        duration: f64,
        pass: DictationPass,
        job: &Job,
    ) -> Result<(usize, Vec<Segment>)> {
        let mut slot = self.slot.lock().unwrap();
        let mut retried = false;
        loop {
            ensure!(!job.canceled(), "Canceled");
            let process = self.prepare(&mut slot, &config)?;
            *job.child.lock().unwrap() = Some(Arc::downgrade(&process.pipe.child));
            let result = process.recognize(source, duration, pass, job);
            process.used = Instant::now();
            *job.child.lock().unwrap() = None;
            if result.is_err() {
                *slot = None;
            }
            let lost = result
                .as_ref()
                .err()
                .and_then(|e| e.downcast_ref::<io::Error>())
                .is_some_and(|e| {
                    matches!(
                        e.kind(),
                        io::ErrorKind::BrokenPipe
                            | io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::ConnectionReset
                    )
                });
            if retried || !lost || job.canceled() {
                return result;
            }
            retried = true;
        }
    }
}

#[cfg(all(test, windows))]
pub(crate) fn isolated_bundle() -> anyhow::Result<tempfile::TempDir> {
    use std::fs;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let tmp = tempfile::tempdir()?;
    let bundle = root.join("node_modules/@transcribe-cpp/win32-x64-cpu-vulkan");
    for folder in ["", "licenses"] {
        let dest = tmp.path().join("speech").join(folder);
        fs::create_dir_all(&dest)?;
        for entry in fs::read_dir(bundle.join(folder))? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), dest.join(entry.file_name()))?;
            }
        }
    }
    Ok(tmp)
}

#[cfg(all(test, windows))]
fn built_program(name: &str) -> PathBuf {
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target")
        .join(profile)
        .join(name)
}

#[cfg(all(test, windows))]
pub(crate) fn isolated_pool() -> anyhow::Result<(tempfile::TempDir, Pool, Vec<i16>)> {
    use std::fs;
    let tmp = isolated_bundle()?;
    let exe = tmp.path().join("resona.exe");
    fs::copy(built_program("resona.exe"), &exe)?;
    // Never start an old GUI executable that cannot handle our worker argument.
    assert!(regex::bytes::Regex::new(ARG)?.is_match(&fs::read(&exe)?));
    let samples = crate::speech::probe::samples("ru")?;

    Ok((
        tmp,
        Pool {
            executable: Some(exe),
            ..Default::default()
        },
        samples,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn pipe_keeps_binary_data_framed_and_rejects_bad_lengths() {
        let mut pipe = Vec::new();
        super::frame(&mut pipe, b"abc\n\0").unwrap();
        super::frame(&mut pipe, b"ok").unwrap();
        let mut input = &pipe[..];
        assert_eq!(super::read(&mut input, 5).unwrap(), b"abc\n\0");
        assert_eq!(super::read(&mut input, 2).unwrap(), b"ok");
        assert!(super::read(&mut &pipe[..], 4).is_err());
        assert!(super::read(&mut &pipe[..7], 8).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires fresh resona and resona-tinyasr binaries plus isolated RESONA_MODELS"]
    fn tinyasr_dictates_in_both_languages_and_auto() -> anyhow::Result<()> {
        use super::{Config, Job, ModelId, ModelStore};
        use resona_audio::{Channel, encode};
        use resona_library::{Entry, Library};
        use serde_json::json;
        let (tmp, pool, _) = super::isolated_pool()?;
        let helper = super::built_program("resona-tinyasr.exe");
        std::fs::copy(helper, tmp.path().join("resona-tinyasr.exe"))?;
        let store = ModelStore::new(std::env::var("RESONA_MODELS")?);
        let mut lib = Library::open_writable(tmp.path().join("vault"))?;
        for (code, expected) in [("ru", "глаголы"), ("en", "verbs")] {
            let samples = crate::speech::probe::tinyasr_sample(code)?;
            let duration = samples.len() as f64 / 16.;
            let entry = Entry::new("dictation", "FLEURS");
            let id = entry.id.clone();
            lib.put(entry)?;
            let file = "mic-000000.flac";
            lib.write_audio(&id, file, &encode(&samples)?)?;
            lib.update(&id, json!({"duration":duration,"tracks":[{"name":file,"channel":"mic","start":0,"samples":samples.len()}]}))?;
            let source = lib.audio_source(&id)?;
            let with_ukrainian = if code == "ru" { "ru,uk" } else { "en,uk" };
            for language in [code, "auto", "ru,en", with_ukrainian] {
                let config = Config {
                    store: store.clone(),
                    model: ModelId::Tinyasr,
                    language: language.into(),
                    silence: language == "auto",
                };
                let run = || pool.recognize(config.clone(), &source, duration, &Job::default());
                let result = run()?;
                assert_eq!(result, run()?);
                assert!(
                    result
                        .iter()
                        .any(|s| s.text.to_lowercase().contains(expected)),
                    "{code}/{language} {result:?}"
                );
                assert!(result.iter().all(|s| s.channel == Channel::Mic
                    && s.start >= 0.
                    && s.start < s.end
                    && s.end <= duration + 1.));
            }
            // A live draft may commit the first phrase before the user stops.
            // The final pass must preserve the offset and not repeat that text.
            let second = "mic-000001.flac";
            lib.write_audio(&id, second, &encode(&samples)?)?;
            let duration = 24_000. + duration;
            lib.update(
                &id,
                json!({"duration":duration,"tracks":[
                    {"name":file,"channel":"mic","start":0,"samples":samples.len()},
                    {"name":second,"channel":"mic","start":24000,"samples":samples.len()}
                ]}),
            )?;
            let source = lib.audio_source(&id)?;
            let config = Config {
                store: store.clone(),
                model: ModelId::Tinyasr,
                language: "ru,en".into(),
                silence: true,
            };
            let mut pass = super::DictationPass {
                through: 0,
                preparing: true,
            };
            let job = Job::default();
            let (through, mut segments) =
                pool.recognize_pass(config.clone(), &source, duration, pass, &job)?;
            assert!(!segments.is_empty() && through > samples.len());
            pass.through = through;
            pass.preparing = false;
            let (_, tail) = pool.recognize_pass(config.clone(), &source, duration, pass, &job)?;
            assert!(tail.first().is_some_and(|s| s.start >= 24_000.));
            segments.extend(tail);
            assert_eq!(segments, pool.recognize(config, &source, duration, &job)?);
        }
        pool.release();
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires freshly built resona.exe, the checked CPU bundle and isolated GigaAM v4 + Silero"]
    fn synthetic_dictation_reuses_the_process_and_recovers_after_cancel() -> anyhow::Result<()> {
        use super::{Config, Job, ModelId, ModelStore};
        use resona_audio::{Channel, encode};
        use resona_library::{Entry, Library};
        use serde_json::json;
        use std::{
            path::Path,
            sync::Arc,
            time::{Duration, Instant},
        };

        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        let (tmp, pool, samples) = super::isolated_pool()?;
        let mut lib = Library::open_writable(tmp.path().join("vault"))?;
        let duration = samples.len() as f64 / 16.;
        let mut entry = Entry::new("dictation", "Synthetic");
        entry.status = "pending".into();
        let id = entry.id.clone();
        lib.put(entry)?;
        let file = "mic-000000.flac";
        lib.write_audio(&id, file, &encode(&samples)?)?;
        lib.update(&id,json!({"duration":duration,"tracks":[{"name":file,"channel":"mic","start":0,"samples":samples.len()}]}))?;
        let source = lib.audio_source(&id)?;
        let config = Config {
            store: ModelStore::new(root.join(".artifacts/models")),
            model: ModelId::Gigaam4,
            language: "ru".into(),
            silence: true,
        };
        pool.warm(config.clone());
        let child = || {
            pool.slot
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .pipe
                .child
                .clone()
        };
        let first = child();
        let recognize = |job: &Job| pool.recognize(config.clone(), &source, duration, job);
        let check = || -> anyhow::Result<()> {
            let result = recognize(&Job::default())?;
            assert_eq!(result.len(), 1);
            let segment = &result[0];
            assert_eq!(segment.channel, Channel::Mic);
            assert_eq!(segment.text, "Здравствуйте, доброго утра.");
            // Three runs of the beta.16 Jobs path yielded exactly this mic span.
            assert_eq!((segment.start, segment.end), (280., 3280.));
            Ok(())
        };
        check()?;
        check()?;
        assert!(Arc::ptr_eq(&first, &child()));
        std::thread::scope(|s| {
            let job = Arc::new(Job::default());
            let worker = job.clone();
            let recognize = &recognize;
            let task = s.spawn(move || recognize(&worker));
            let deadline = Instant::now() + Duration::from_secs(3);
            while job.child.lock().unwrap().is_none() {
                assert!(
                    Instant::now() < deadline,
                    "worker did not accept the next request"
                );
                std::thread::yield_now();
            }
            job.stop();
            assert!(task.join().unwrap().is_err());
        });
        assert!(first.lock().unwrap().try_wait()?.is_some());
        check()?;
        assert!(!Arc::ptr_eq(&first, &child()));
        Ok(())
    }
}
