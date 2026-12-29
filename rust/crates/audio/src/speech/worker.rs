//! Silero runs on the optimized CPU bundle. Long Windows GigaAM recordings
//! can run Sortformer in a second, isolated CUDA process. Only bounded PCM
//! windows, speech regions and the last speaker checkpoint cross the pipes.
use super::{
    Backend, Models, Result, SpeechError,
    activity::{Region, Speakers, detect},
    job::boundary,
    native::{Role, Runtime, Session},
};
use crate::{SAMPLE_RATE, capture::command};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const ARG: &str = "--resona-activity-worker";
pub(super) mod tinyasr;

#[derive(Serialize, Deserialize)]
struct Setup {
    bundle: PathBuf,
    silero: Option<PathBuf>,
    sortformer: Option<PathBuf>,
    backend: Backend,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Work {
    Analyze(bool),
    Separate(Vec<Region>),
}

fn speaker_backend(windows: bool, cuda: bool, requested: Option<&str>) -> Backend {
    if !windows || requested == Some("cpu") {
        Backend::Cpu
    } else if cuda && requested != Some("vulkan") {
        Backend::Cuda
    } else {
        Backend::Vulkan
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Detection {
    pub voice: Vec<Region>,
    pub core_end: usize,
    pub vad_ms: f64,
    pub separation_ms: f64,
    pub separation_backend: Option<Backend>,
}

pub(super) struct Activity<'a> {
    runtime: &'a Runtime,
    sortformer: Option<PathBuf>,
    vad: Option<Session<'a>>,
    diar: Option<Session<'a>>,
    speakers: Speakers,
}

impl<'a> Activity<'a> {
    fn new(
        runtime: &'a Runtime,
        silero: Option<PathBuf>,
        sortformer: Option<PathBuf>,
        backend: Backend,
    ) -> Result<Self> {
        let vad = silero
            .map(|p| runtime.load(&p, Role::Silero, Backend::Cpu, None))
            .transpose()?;
        let diar = sortformer
            .as_deref()
            .map(|p| {
                let open = |lane| runtime.load(p, Role::Sortformer, lane, None);
                match backend {
                    Backend::Cuda => open(Backend::Cuda),
                    Backend::Vulkan => open(Backend::Vulkan).or_else(|_| open(Backend::Cpu)),
                    _ => open(Backend::Cpu),
                }
            })
            .transpose()?;
        Ok(Self {
            runtime,
            sortformer,
            vad,
            diar,
            speakers: Speakers::default(),
        })
    }

    fn analyze(
        &mut self,
        samples: &[f32],
        first: usize,
        target: usize,
        system: bool,
    ) -> Result<Detection> {
        let detected = detect_window(self.vad.as_mut(), samples, first, target)?;
        if system && self.diar.is_some() {
            self.separate(samples, first, detected)
        } else {
            Ok(detected)
        }
    }

    fn separate(
        &mut self,
        samples: &[f32],
        first: usize,
        mut detected: Detection,
    ) -> Result<Detection> {
        if detected.voice.is_empty() {
            return Ok(detected);
        }
        if detected
            .voice
            .iter()
            .any(|r| r.first < first || r.first >= r.end || r.end > first + samples.len())
        {
            return Err(SpeechError::Window);
        }
        let start = Instant::now();
        detected.voice = self.speakers.separate(
            &mut self.diar,
            samples,
            first,
            &detected.voice,
            detected.core_end,
            || {
                let path = self.sortformer.as_deref().ok_or(SpeechError::Path)?;
                self.runtime
                    .load(path, Role::Sortformer, Backend::Cpu, None)
            },
        )?;
        detected.separation_ms = start.elapsed().as_secs_f64() * 1000.;
        detected.separation_backend = self.diar.as_ref().map(|session| {
            let device = session.device();
            if !device.gpu {
                Backend::Cpu
            } else if device.kind.eq_ignore_ascii_case("cuda") {
                Backend::Cuda
            } else {
                Backend::Vulkan
            }
        });
        Ok(detected)
    }
}

fn detect_window(
    vad: Option<&mut Session<'_>>,
    samples: &[f32],
    first: usize,
    target: usize,
) -> Result<Detection> {
    let enabled = vad.is_some();
    let start = Instant::now();
    let voice = detect(vad, samples, first)?;
    let vad_ms = if enabled && (!voice.is_empty() || samples.iter().any(|&v| v != 0.0)) {
        start.elapsed().as_secs_f64() * 1000.
    } else {
        0.
    };
    let core_end = boundary(&voice, first, target, samples);
    Ok(Detection {
        voice,
        core_end,
        vad_ms,
        separation_ms: 0.,
        separation_backend: None,
    })
}

fn send(writer: &mut impl Write, value: &impl Serialize) -> Result<()> {
    serde_json::to_writer(&mut *writer, value).map_err(|_| SpeechError::ProcessLost)?;
    writer
        .write_all(b"\n")
        .map_err(|_| SpeechError::ProcessLost)?;
    writer.flush().map_err(|_| SpeechError::ProcessLost)
}

fn receive<T: DeserializeOwned>(reader: &mut impl BufRead) -> Result<T> {
    let mut line = Vec::new();
    reader
        .take(1024 * 1024)
        .read_until(b'\n', &mut line)
        .map_err(|_| SpeechError::ProcessLost)?;
    if line.last() != Some(&b'\n') {
        return Err(SpeechError::ProcessLost);
    }
    serde_json::from_slice(&line).map_err(|_| SpeechError::ProcessLost)
}

// Distinguish an engine error from EOF. Failed CPU inference must not be
// retried as a broken pipe or lose its original status code.
#[derive(Serialize, Deserialize)]
enum Failure {
    Native(i32),
    Analysis(String),
}

fn acknowledge<T>(writer: &mut impl Write, outcome: Result<T>) -> Result<T> {
    let reply: std::result::Result<(), Failure> =
        outcome.as_ref().map(|_| ()).map_err(|e| match e {
            SpeechError::Native(code) => Failure::Native(*code),
            other => Failure::Analysis(other.to_string()),
        });
    send(writer, &reply)?;
    outcome
}

fn status(reader: &mut impl BufRead) -> Result<()> {
    receive::<std::result::Result<(), Failure>>(reader)?.map_err(|e| match e {
        Failure::Native(code) => SpeechError::Native(code),
        Failure::Analysis(message) => SpeechError::Activity(message),
    })
}

fn serve() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let (setup, previous, cpu): (Setup, Speakers, bool) = receive(&mut input)?;
    let runtime = acknowledge(&mut output, Runtime::verified(&setup.bundle))?;
    let mut activity = acknowledge(
        &mut output,
        Activity::new(
            &runtime,
            setup.silero,
            setup.sortformer,
            if cpu { Backend::Cpu } else { setup.backend },
        ),
    )?;
    activity.speakers = previous;
    let mut samples = Vec::<f32>::new();
    while !input
        .fill_buf()
        .map_err(|_| SpeechError::ProcessLost)?
        .is_empty()
    {
        let (len, first, target, task): (usize, usize, usize, Work) = receive(&mut input)?;
        if len == 0
            || len > SAMPLE_RATE * 88
            || first > usize::MAX / 4
            || !(first..=first + len).contains(&target)
        {
            return Err(SpeechError::Window);
        }
        samples.resize(len, 0.0);
        input
            .read_exact(bytemuck::cast_slice_mut(&mut samples))
            .map_err(|_| SpeechError::ProcessLost)?;
        let detected = acknowledge(
            &mut output,
            match task {
                Work::Analyze(system) => activity.analyze(&samples, first, target, system),
                Work::Separate(voice) => activity.separate(
                    &samples,
                    first,
                    Detection {
                        voice,
                        core_end: target,
                        vad_ms: 0.,
                        separation_ms: 0.,
                        separation_backend: None,
                    },
                ),
            },
        )?;
        let previous = detected
            .separation_backend
            .is_some()
            .then_some(&activity.speakers);
        send(&mut output, &(detected, previous))?;
    }
    Ok(())
}

/// Call once at executable startup before initializing GUI and logging.
pub fn activity_worker() -> Option<Result<()>> {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == ARG)
        .then(serve)
}

struct Pipe {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Pipe {
    fn launch() -> Result<Self> {
        let exe = std::env::current_exe().map_err(crate::Error::Io)?;
        let child = command(&exe)
            .arg(ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(crate::Error::Io)?;
        Self::open(child)
    }

    fn open(child: Child) -> Result<Self> {
        let mut child = child;
        let output = BufReader::new(child.stdout.take().ok_or(SpeechError::ProcessLost)?);
        let input = child.stdin.take();
        Ok(Self {
            child,
            input,
            output,
        })
    }

    fn exchange<T>(
        &mut self,
        cancel: &AtomicBool,
        f: impl FnOnce(&mut ChildStdin, &mut BufReader<ChildStdout>) -> Result<T>,
    ) -> Result<T> {
        let input = self.input.as_mut().ok_or(SpeechError::ProcessLost)?;
        let child = &mut self.child;
        // A worker can be stuck while the producer is writing PCM as well as
        // while it waits for a reply. Closing the process releases both pipes.
        thread::scope(|scope| {
            let (done, pending) = mpsc::channel::<()>();
            scope.spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    pending.recv_timeout(Duration::from_millis(40))
                {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = child.kill();
                        break;
                    }
                }
            });
            let result = f(input, &mut self.output);
            drop(done);
            if cancel.load(Ordering::Relaxed) {
                Err(SpeechError::Canceled)
            } else {
                result
            }
        })
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.input.take();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(super) struct Remote {
    setup: Setup,
    worker: Option<Pipe>,
    previous: Speakers,
    cpu: bool,
    fallback: Option<PathBuf>,
}

fn replay_lost<T>(cancel: &AtomicBool, mut run: impl FnMut(bool) -> Result<T>) -> Result<T> {
    if cancel.load(Ordering::Relaxed) {
        return Err(SpeechError::Canceled);
    }
    match run(false) {
        Err(SpeechError::ProcessLost) if cancel.load(Ordering::Relaxed) => {
            Err(SpeechError::Canceled)
        }
        Err(SpeechError::ProcessLost) => run(true),
        other => other,
    }
}

impl Remote {
    fn new(setup: Setup, fallback: Option<PathBuf>) -> Self {
        Self {
            setup,
            worker: None,
            previous: Speakers::default(),
            cpu: false,
            fallback,
        }
    }
    fn analyze(
        &mut self,
        samples: &[f32],
        first: usize,
        target: usize,
        task: Work,
        cancel: &AtomicBool,
        mut launch: impl FnMut() -> Result<Pipe>,
    ) -> Result<Detection> {
        replay_lost(cancel, |restart| {
            if restart {
                self.worker = None;
                if let Some(bundle) = self.fallback.take() {
                    self.setup.bundle = bundle;
                    self.setup.backend = Backend::Vulkan;
                } else {
                    self.cpu = true;
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err(SpeechError::Canceled);
                }
            }
            if self.worker.is_none() {
                let open = launch().and_then(|mut pipe| {
                    pipe.exchange(cancel, |input, output| {
                        send(input, &(&self.setup, &self.previous, self.cpu))?;
                        status(output)?; // verified runtime
                        status(output) // detectors
                    })?;
                    Ok(pipe)
                });
                // A failed CUDA launch (including unavailable hardware) has
                // no usable state. Native errors after startup keep their code.
                self.worker = Some(match open {
                    Err(e) if self.fallback.is_some() && !matches!(e, SpeechError::Canceled) => {
                        return Err(SpeechError::ProcessLost);
                    }
                    other => other?,
                });
            }
            let pipe = self.worker.as_mut().ok_or(SpeechError::ProcessLost)?;
            let (detection, checkpoint): (Detection, Option<Speakers>) =
                pipe.exchange(cancel, |input, output| {
                    send(input, &(samples.len(), first, target, &task))?;
                    input
                        .write_all(bytemuck::cast_slice(samples))
                        .map_err(|_| SpeechError::ProcessLost)?;
                    status(output)?;
                    receive(output)
                })?;
            if let Some(previous) = checkpoint {
                self.previous = previous;
            }
            Ok(detection)
        })
    }
}

pub(super) enum Analyzer<'a> {
    Local(Box<Activity<'a>>),
    Remote {
        standard: Box<Remote>,
        speakers: Option<Box<Remote>>,
    },
}

impl<'a> Analyzer<'a> {
    pub fn new(
        runtime: &'a Runtime,
        models: Models,
        separate: bool,
        bundle: Option<PathBuf>,
        cuda_speakers: bool,
    ) -> Result<Self> {
        let silero = models.silero;
        let mut sortformer = models.sortformer.filter(|_| separate);
        let backend = speaker_backend(
            cfg!(windows),
            cuda_speakers && separate && bundle.is_some(),
            std::env::var("RESONA_DIARIZATION_BACKEND").ok().as_deref(),
        );
        if let Some(bundle) = bundle {
            let speakers = (backend == Backend::Cuda).then(|| {
                Box::new(Remote::new(
                    Setup {
                        bundle: runtime.bundle.clone(),
                        silero: None,
                        sortformer: sortformer.take(),
                        backend,
                    },
                    Some(bundle.clone()),
                ))
            });
            let standard = Box::new(Remote::new(
                Setup {
                    bundle,
                    silero,
                    sortformer,
                    backend: if speakers.is_some() {
                        Backend::Cpu
                    } else {
                        backend
                    },
                },
                None,
            ));
            Ok(Self::Remote { standard, speakers })
        } else {
            Ok(Self::Local(Box::new(Activity::new(
                runtime, silero, sortformer, backend,
            )?)))
        }
    }

    pub fn analyze(
        &mut self,
        samples: &[f32],
        first: usize,
        target: usize,
        system: bool,
        cancel: &AtomicBool,
    ) -> Result<Detection> {
        match self {
            Self::Local(activity) => activity.analyze(samples, first, target, system),
            Self::Remote { standard, speakers } => {
                let Some(speaker) = speakers else {
                    return standard.analyze(
                        samples,
                        first,
                        target,
                        Work::Analyze(system),
                        cancel,
                        Pipe::launch,
                    );
                };
                let detected = if standard.setup.silero.is_some() {
                    standard.analyze(
                        samples,
                        first,
                        target,
                        Work::Analyze(false),
                        cancel,
                        Pipe::launch,
                    )?
                } else {
                    detect_window(None, samples, first, target)?
                };
                if !system || detected.voice.is_empty() {
                    return Ok(detected);
                }
                let mut attributed = speaker.analyze(
                    samples,
                    first,
                    detected.core_end,
                    Work::Separate(detected.voice),
                    cancel,
                    Pipe::launch,
                )?;
                attributed.vad_ms = detected.vad_ms;
                Ok(attributed)
            }
        }
    }
}

#[cfg(test)]
mod tests;
