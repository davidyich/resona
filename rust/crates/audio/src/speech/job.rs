use super::{
    Backend, Decoder, ModelId, ModelStore, Result, Segment, Span, SpeechError, TinyAsr,
    activity::Region,
    native::{Device, Role, Runtime, Session},
    quiet_cut, samples_from_pcm,
    worker::Analyzer,
};
use crate::{Channel, Kind, PER_MS, SAMPLE_RATE as RATE, Track, millis, render_audio, sample};
use std::{
    ops::Range,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

const STEP: usize = RATE * 84;
const PHRASE: usize = RATE * 21;
const CONTEXT: usize = RATE * 2;
const SPEAKER_CONTEXT: usize = 5440;
const MAX_CORE: usize = RATE * 24;
const BATCH: usize = 12;
mod pool;

#[derive(Clone, Debug)]
pub struct Models {
    pub id: ModelId,
    pub speech: PathBuf,
    pub silero: Option<PathBuf>,
    pub sortformer: Option<PathBuf>,
}

#[derive(Clone, Copy)]
pub struct Recording<'a> {
    pub kind: Kind,
    pub duration: f64,
    pub tracks: &'a [Track],
}

/// A live dictation can advance only across complete phrase windows. The
/// offset is the actual VAD boundary, in samples, not a rounded timestamp.
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct DictationPass {
    pub through: usize,
    pub preparing: bool,
}

impl DictationPass {
    pub fn ready(self, duration: f64) -> bool {
        sample(duration).is_ok_and(|length| self.accepts(length, self.through))
    }

    fn accepts(self, length: usize, through: usize) -> bool {
        through < length && (!self.preparing || length - through >= PHRASE + CONTEXT)
    }
}

/// A cloud provider sees only an individual mono 16 kHz window. The same
/// local VAD, turn tracking and overlap ownership apply to either decoder.
pub trait CloudDecoder: Send {
    fn transcribe(&mut self, pcm: &[i16]) -> Result<Vec<Span>>;
}

type DeviceObserver<'a> = dyn Fn(Backend, &Device) + Send + Sync + 'a;

pub struct Recognizer<'a> {
    runtime: &'a Runtime,
    models: Models,
    policy: Backend,
    language: String,
    pool: pool::Pool<Session<'a>>,
    tinyasr: Option<TinyAsr>,
    observer: Option<Box<DeviceObserver<'a>>>,
    #[cfg(feature = "test-channel")]
    measurement: Option<super::Measurement>,
    pub stages: Stages,
    activity_bundle: Option<PathBuf>,
    dictation_activity: Option<Analyzer<'a>>,
    cloud: Option<&'a mut dyn CloudDecoder>,
}

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct Stages {
    pub flac: f64,
    pub vad: f64,
    pub separation: f64,
    pub separation_backend: Option<&'static str>,
    pub parallel: usize,
    pub asr: f64,
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(SpeechError::Canceled)
    } else {
        Ok(())
    }
}

struct Cut {
    input: Range<usize>,
    owned: Range<usize>,
    region: Region,
    second: Option<(Region, f64)>,
}

impl Cut {
    fn append(
        &self,
        spans: Vec<Span>,
        channel: Channel,
        first: usize,
        previous: &mut Option<Region>,
        output: &mut Vec<Segment>,
    ) {
        let offset = millis(first + self.input.start);
        for span in spans {
            let start = span.start as f64 + offset;
            let end = span.end as f64 + offset;
            let midpoint = (start + end) * 0.5 * PER_MS as f64;
            if midpoint < self.owned.start as f64 || midpoint >= self.owned.end as f64 {
                continue;
            }
            let turn = self
                .second
                .filter(|(r, _)| midpoint >= r.first as f64)
                .map_or(self.region, |(r, _)| r);
            let turn_start = turn.speaker.is_some()
                && previous.map_or(!turn.continues, |p| p.speaker != turn.speaker);
            output.push(Segment {
                text: span.text,
                start,
                end,
                channel,
                turn_start,
            });
            *previous = Some(turn);
        }
    }
}

struct Prepared {
    channel: Channel,
    core: Range<usize>,
    first: usize,
    samples: Vec<f32>,
    cuts: Vec<Cut>,
}

// A short final dictation pass has no second window to prepare. Running
// Silero on the decoder's thread avoids starting a worker and handing off
// its PCM buffer. Keep the same preparation, callback and error path.
fn pipeline<T: Send>(
    single: bool,
    lookahead: bool,
    cancel: &AtomicBool,
    prepare: impl FnOnce(&mut dyn FnMut(Prepared) -> Result<()>) -> Result<T> + Send,
    mut consume: impl FnMut(Prepared) -> Result<()>,
) -> Result<T> {
    if single {
        let result = prepare(&mut consume);
        check(cancel)?;
        return result;
    }
    let (tx, rx) = mpsc::sync_channel(usize::from(lookahead));
    thread::scope(|scope| {
        let producer = scope.spawn(move || {
            prepare(&mut |item| tx.send(item).map_err(|_| SpeechError::ProcessLost))
        });
        // Drop the receiver before joining: a failed batch may have left
        // the producer blocked publishing the following window.
        let result = rx.into_iter().try_for_each(consume);
        let preparation = producer.join().map_err(|_| SpeechError::ProcessLost)?;
        check(cancel)?;
        result?;
        preparation
    })
}

pub(super) fn boundary(voice: &[Region], first: usize, target: usize, samples: &[f32]) -> usize {
    let end = first + samples.len();
    if target == end || voice.is_empty() {
        return target;
    }
    let earliest = target.saturating_sub(3 * RATE);
    let latest = end.min(target + RATE);
    let mut previous = first;
    let mut best: Option<usize> = None;
    for region in voice.iter().chain(std::iter::once(&Region::new(end, end))) {
        let from = earliest.max(previous);
        let to = latest.min(region.first);
        if to > from {
            let cut = target.clamp(from, to);
            if best.is_none_or(|b| cut.abs_diff(target) < b.abs_diff(target)) {
                best = Some(cut);
            }
        }
        previous = region.end;
    }
    best.unwrap_or_else(|| first + quiet_cut(samples, target - first, RATE))
}

fn cuts(
    samples: &[f32],
    first: usize,
    core: Range<usize>,
    voice: Vec<Region>,
    dictation: bool,
    pair_turns: bool,
) -> Vec<Cut> {
    let mut regions = Vec::new();
    for mut region in voice {
        while !dictation && region.end - region.first > MAX_CORE {
            let end = first + quiet_cut(samples, region.first + MAX_CORE - first, RATE);
            regions.push(Region { end, ..region });
            region.first = end;
        }
        regions.push(region);
    }
    let mut cuts = Vec::new();
    let mut i = 0;
    while i < regions.len() {
        let region = regions[i];
        let mut owned = core.start.max(region.first)..core.end.min(region.end);
        i += 1;
        if owned.is_empty() {
            continue;
        }
        let prev = if i > 1 && regions[i - 2].end == region.first {
            SPEAKER_CONTEXT
        } else {
            0
        };
        let second = regions.get(i).copied().filter(|r| {
            pair_turns
                && region.speaker.is_some()
                && r.speaker.is_some()
                && region.speaker != r.speaker
                && region.end == r.first
                && region.first >= core.start
                && r.end <= core.end
                && (region.end - region.first).min(r.end - r.first) < RATE
                && r.end - region.first <= MAX_CORE
        });
        if let Some(second) = second {
            i += 1;
            owned.end = second.end;
        }
        let last = second.unwrap_or(region);
        let next = if regions.get(i).is_some_and(|r| r.first == last.end) {
            SPEAKER_CONTEXT
        } else {
            0
        };
        let before = if owned.start == core.start {
            CONTEXT
        } else {
            prev
        };
        let after = if owned.end == core.end { CONTEXT } else { next };
        let input = if dictation {
            owned.clone()
        } else {
            owned
                .start
                .saturating_sub(before)
                .max(first)
                .max(region.first.saturating_sub(prev))
                ..(owned.end + after)
                    .min(first + samples.len())
                    .min(last.end + next)
        };
        let input = input.start - first..input.end - first;
        if samples[input.clone()].iter().any(|&v| v != 0.0) {
            cuts.push(Cut {
                second: second.map(|r| (r, millis(r.first - (first + input.start)))),
                input,
                owned,
                region,
            });
        }
    }
    cuts
}

impl<'a> Recognizer<'a> {
    pub fn new(runtime: &'a Runtime, models: Models, policy: Backend, language: &str) -> Self {
        Self {
            runtime,
            models,
            policy,
            language: language.into(),
            pool: pool::Pool::new(thread::available_parallelism().map_or(1, |n| n.get())),
            tinyasr: None,
            observer: None,
            #[cfg(feature = "test-channel")]
            measurement: None,
            stages: Stages::default(),
            activity_bundle: None,
            dictation_activity: None,
            cloud: None,
        }
    }

    pub fn cloud(
        runtime: &'a Runtime,
        store: &ModelStore,
        silence: bool,
        separate: bool,
        decoder: &'a mut dyn CloudDecoder,
    ) -> Result<Self> {
        let models = Models {
            id: ModelId::Openai,
            speech: PathBuf::new(),
            silero: if silence {
                store.resolve(ModelId::Silero)?
            } else {
                None
            },
            sortformer: if separate {
                store.resolve(ModelId::Sortformer)?
            } else {
                None
            },
        };
        let mut engine = Self::new(runtime, models, Backend::Cpu, "auto");
        engine.cloud = Some(decoder);
        Ok(engine)
    }

    /// Requires activity_worker() in the host's entry point.
    pub fn set_activity_bundle(&mut self, bundle: PathBuf) {
        self.dictation_activity = None;
        self.activity_bundle = Some(bundle);
    }

    pub fn device(&self) -> Option<&Device> {
        self.pool.first().map(Session::device)
    }
    /// Report a device only after the backend has loaded the actual model.
    /// A failed accelerator may change it before the end of this recording.
    pub fn on_device(&mut self, observer: impl Fn(Backend, &Device) + Send + Sync + 'a) {
        self.observer = Some(Box::new(observer));
    }
    #[cfg(feature = "test-channel")]
    pub fn measure_meeting(&mut self, requested: Backend) {
        if self.models.id == ModelId::Gigaam4 {
            self.measurement = Some(super::Measurement::new(requested));
        }
    }
    #[cfg(feature = "test-channel")]
    pub fn take_measurement(&mut self) -> Option<super::Measurement> {
        self.measurement
            .take()
            .filter(|stats| !stats.devices.is_empty())
    }
    /// Actual number of live recognition sessions, for benchmark diagnostics.
    pub fn session_count(&self) -> usize {
        self.pool.len() + usize::from(self.tinyasr.is_some())
    }
    pub fn backend(&self) -> Option<String> {
        if self.tinyasr.is_some() {
            return Some("CPU".into());
        }
        self.pool.first().map(Session::backend)
    }

    pub fn timings(&self) -> (f64, f64) {
        self.pool.timings()
    }

    pub fn warm(&mut self) -> Result<()> {
        self.ensure(self.policy, 1, &AtomicBool::new(false))
    }

    fn ensure(&mut self, backend: Backend, count: usize, cancel: &AtomicBool) -> Result<()> {
        if !self.models.id.supports_language(&self.language) {
            return Err(SpeechError::Language);
        }
        if self.models.id == ModelId::Tinyasr {
            check(cancel)?;
            if self.tinyasr.is_none() {
                self.tinyasr = Some(TinyAsr::load(&self.models.speech, &self.language)?);
            }
            return Ok(());
        }
        if self.models.id == ModelId::Openai {
            return Err(SpeechError::Model);
        }
        self.pool.prepare(
            self.models.id,
            backend,
            count,
            cancel,
            || {
                let constrained = backend == Backend::Cuda
                    && self
                        .runtime
                        .devices()?
                        .into_iter()
                        .filter(|d| d.gpu && d.kind.eq_ignore_ascii_case("cuda"))
                        .max_by_key(|d| (d.dedicated, d.free, d.total))
                        .is_some_and(|d| pool::constrained(&d));
                let mut session = self
                    .runtime
                    .load(
                        &self.models.speech,
                        Role::Speech,
                        backend,
                        constrained.then_some(1),
                    )
                    .or_else(|e| {
                        if backend == Backend::Auto {
                            self.runtime
                                .load(&self.models.speech, Role::Speech, Backend::Cpu, None)
                        } else {
                            Err(e)
                        }
                    })?;
                if self.models.id != ModelId::Gigaam {
                    session.language(&self.language)?;
                }
                if let Some(observer) = &self.observer {
                    observer(backend, session.device());
                }
                Ok(session)
            },
            |threads| {
                let mut session =
                    self.runtime
                        .load(&self.models.speech, Role::Speech, backend, Some(threads))?;
                if self.models.id != ModelId::Gigaam {
                    session.language(&self.language)?;
                }
                Ok(session)
            },
        )
    }

    fn batch(
        &mut self,
        backend: Backend,
        samples: &[f32],
        group: &[Cut],
        trim: bool,
        cancel: &AtomicBool,
    ) -> Result<Vec<Vec<Span>>> {
        check(cancel)?;
        self.ensure(backend, group.len(), cancel)?;
        if let Some(decoder) = &mut self.tinyasr {
            let [cut] = group else {
                return Err(SpeechError::Window);
            };
            let result = decoder.run(&samples[cut.input.clone()]);
            if result.is_err() {
                self.tinyasr = None;
            }
            return Ok(vec![result?.segments]);
        }
        #[cfg(feature = "test-channel")]
        let measurement = self.measurement.as_ref();
        let decode = |session: &mut Session<'_>, cut: &Cut| {
            check(cancel)?;
            let spans = session.transcribe(
                &samples[cut.input.clone()],
                trim,
                cut.second.map(|(_, ms)| ms),
                cancel,
            )?;
            #[cfg(feature = "test-channel")]
            if let Some(stats) = measurement {
                stats.sample();
            }
            Ok::<_, SpeechError>(spans)
        };
        self.pool.decode(group, decode)
    }

    /// The caller loads FLAC by manifest name (including encrypted stores).
    /// Keep at most one queued and one in-progress window ahead. No partial transcript
    /// escapes a cancellation, failed recognition or a failed audio read.
    pub fn recognize(
        &mut self,
        entry: Recording<'_>,
        load: impl FnMut(&str) -> crate::Result<Vec<u8>> + Send,
        cancel: &AtomicBool,
        progress: impl FnMut(f64),
    ) -> Result<Vec<Segment>> {
        self.recognize_pass(entry, DictationPass::default(), load, cancel, progress)
            .map(|(_, segments)| segments)
    }

    /// Decode only new audio after a previous pass. Callers must associate
    /// the returned offset and segments with the same model and track list.
    pub fn recognize_pass(
        &mut self,
        entry: Recording<'_>,
        pass: DictationPass,
        mut load: impl FnMut(&str) -> crate::Result<Vec<u8>> + Send,
        cancel: &AtomicBool,
        mut progress: impl FnMut(f64),
    ) -> Result<(usize, Vec<Segment>)> {
        check(cancel)?;
        if !self.models.id.supports(entry.kind) {
            return Err(SpeechError::Model);
        }
        let length = sample(entry.duration)?;
        let mut channels = Vec::new();
        for track in entry.tracks {
            track.range()?;
            if !channels.contains(&track.channel) {
                channels.push(track.channel);
            }
        }
        let meeting = entry.kind != Kind::Dictation;
        #[cfg(feature = "test-channel")]
        if !meeting {
            self.measurement = None;
        }
        let dictating = !meeting && channels == [Channel::Mic];
        if pass.through > length || (!dictating && (pass.preparing || pass.through > 0)) {
            return Err(SpeechError::Window);
        }
        progress(pass.through as f64 / length.max(1) as f64);
        if channels.is_empty() || length == 0 {
            progress(1.0);
            return Ok((0, vec![]));
        }
        let accelerate = self.models.id == ModelId::Gigaam4 && !dictating;
        let overlap = accelerate && length > STEP;
        let keep_pauses = matches!(self.models.id, ModelId::Parakeet | ModelId::Tinyasr);
        let separate =
            meeting && channels.contains(&Channel::System) && self.models.sortformer.is_some();
        let weight = |channel| {
            if separate && channel == Channel::System {
                2
            } else {
                1
            }
        };
        if separate && overlap {
            channels.sort_by_key(|&c| weight(c));
        }
        let total = length * channels.iter().map(|&c| weight(c)).sum::<usize>();
        let span = if dictating { PHRASE } else { STEP };
        let size = if cfg!(windows) && meeting && overlap {
            BATCH
        } else {
            1
        };
        let runtime = self.runtime;
        let models = self.models.clone();
        let activity_bundle = self.activity_bundle.clone();
        let cuda_speakers = overlap && self.policy == Backend::Cuda;
        let resident = self.dictation_activity.take().filter(|_| dictating);
        let mut backend = self.policy;
        let mut completed = pass.through;
        let mut output = Vec::new();
        // A system window can take longer than a microphone window to prepare
        // because only it runs Sortformer. Buffer one result to absorb that
        // variation without loading the complete recording into memory.
        let lookahead = separate && overlap && channels.len() > 1;
        let single = dictating && length - pass.through <= span;
        self.stages = Stages::default();
        let (stages, resident) = pipeline(
            single,
            lookahead,
            cancel,
            move |publish| {
                let mut stats = Stages::default();
                let mut activity = match resident {
                    Some(activity) => activity,
                    None => {
                        Analyzer::new(runtime, models, separate, activity_bundle, cuda_speakers)?
                    }
                };
                let mut cursors: Vec<_> = channels
                    .into_iter()
                    .map(|channel| {
                        let mut tracks: Vec<_> = entry
                            .tracks
                            .iter()
                            .filter(|t| t.channel == channel)
                            .cloned()
                            .collect();
                        tracks.sort_by(|a, b| a.start.total_cmp(&b.start));
                        (channel, tracks, pass.through)
                    })
                    .collect();
                loop {
                    check(cancel)?;
                    let Some((channel, tracks, through)) = cursors
                        .iter_mut()
                        .filter(|(_, _, p)| pass.accepts(length, *p))
                        .min_by_key(|(_, _, p)| if overlap { *p } else { 0 })
                    else {
                        break;
                    };
                    let first = through.saturating_sub(CONTEXT);
                    let target = length.min(*through + span);
                    let end = length.min(target + CONTEXT);
                    let start = Instant::now();
                    let pcm = render_audio(tracks, first..end, Some(*channel), |name| {
                        if cancel.load(Ordering::Relaxed) {
                            return Err(crate::Error::Canceled);
                        }
                        load(name)
                    })?;
                    let samples = samples_from_pcm(&pcm);
                    drop(pcm);
                    stats.flac += start.elapsed().as_secs_f64() * 1000.0;
                    let detected = activity.analyze(
                        &samples,
                        first,
                        target,
                        *channel == Channel::System,
                        cancel,
                    )?;
                    stats.vad += detected.vad_ms;
                    stats.separation += detected.separation_ms;
                    if let Some(backend) = detected.separation_backend {
                        stats.separation_backend = Some(match backend {
                            Backend::Cuda => "CUDA",
                            Backend::Vulkan => "Vulkan",
                            _ => "CPU",
                        });
                    }
                    let core = *through..detected.core_end;
                    check(cancel)?;
                    let mut voice = detected.voice;
                    if dictating && keep_pauses {
                        merge_pauses(&mut voice);
                    }
                    let cuts = cuts(
                        &samples,
                        first,
                        core.clone(),
                        voice,
                        dictating,
                        cfg!(windows) && overlap,
                    );
                    *through = core.end;
                    publish(Prepared {
                        channel: *channel,
                        core,
                        first,
                        samples,
                        cuts,
                    })?;
                }
                Ok((stats, dictating.then_some(activity)))
            },
            |prepared| {
                check(cancel)?;
                let Prepared {
                    channel,
                    core,
                    first,
                    samples,
                    cuts,
                } = prepared;
                let units = weight(channel);
                let work = (core.len() * units) as f64;
                let fraction = if !accelerate {
                    0.0
                } else if units == 2 {
                    0.6
                } else {
                    0.15
                };
                progress((completed as f64 + work * fraction) / total as f64);
                let mut previous: Option<Region> = None;
                for group in cuts.chunks(size) {
                    let start = Instant::now();
                    let results = if let Some(cloud) = self.cloud.as_mut() {
                        // Never replay a billable request on a local fallback.
                        check(cancel)?;
                        let [cut] = group else {
                            return Err(SpeechError::Window);
                        };
                        let pcm: Vec<i16> = samples[cut.input.clone()]
                            .iter()
                            .map(|&s| (s * 32768.) as i16)
                            .collect();
                        vec![cloud.transcribe(&pcm)?]
                    } else {
                        backend.retry(|lane| {
                            #[cfg(feature = "test-channel")]
                            let before = self.measurement.as_ref().map(|_| self.timings());
                            let spans =
                                self.batch(lane, &samples, group, accelerate && meeting, cancel)?;
                            #[cfg(feature = "test-channel")]
                            if let Some(before) = before {
                                let after = self.timings();
                                if let (Some(stats), Some(session)) =
                                    (&mut self.measurement, self.pool.first())
                                {
                                    stats.record(session.device(), lane, before, after);
                                }
                            }
                            self.stages.parallel = self
                                .stages
                                .parallel
                                .max(self.session_count().min(group.len()));
                            Ok(spans)
                        })?
                    };
                    self.stages.asr += start.elapsed().as_secs_f64() * 1000.0;
                    check(cancel)?;
                    for (cut, spans) in group.iter().zip(results) {
                        let owned = (cut.owned.end - core.start) * units;
                        progress(
                            (completed as f64 + work * fraction + owned as f64 * (1.0 - fraction))
                                / total as f64,
                        );
                        cut.append(spans, channel, first, &mut previous, &mut output);
                    }
                }
                completed += core.len() * units;
                progress(completed as f64 / total as f64);

                Ok(())
            },
        )?;
        self.dictation_activity = resident;
        self.stages = Stages {
            asr: self.stages.asr,
            parallel: self.stages.parallel,
            ..stages
        };
        #[cfg(feature = "test-channel")]
        if let Some(measured) = &mut self.measurement {
            measured.vad_ms += stages.vad;
            measured.separation_ms += stages.separation;
            measured.separation_backend = stages.separation_backend;
            measured.parallel = self.stages.parallel;
            measured.recognize_ms += self.stages.asr;
        }
        output.sort_by(|a, b| {
            a.start
                .total_cmp(&b.start)
                .then_with(|| a.end.total_cmp(&b.end))
        });
        Ok((if dictating { completed } else { 0 }, output))
    }
}

// Keep short pauses in one dictation context. Long gaps and overlapping
// regions stay separate. This never merges across the caller's 21 s window.
fn merge_pauses(regions: &mut Vec<Region>) {
    regions.dedup_by(|current, previous| {
        if current.first >= previous.end && current.first - previous.end <= RATE {
            previous.end = current.end;
            true
        } else {
            false
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_short_turns_share_context_only_within_the_same_window() {
        let samples = vec![1.; RATE * 28];
        let speaker = |first, end, id| Region {
            first,
            end,
            speaker: Some(id),
            continues: false,
        };
        let regions = vec![
            speaker(RATE, 3 * RATE, 0),
            speaker(3 * RATE, 5 * RATE, 1),
            speaker(5 * RATE, 5 * RATE + RATE / 2, 2),
            speaker(5 * RATE + RATE / 2, 7 * RATE, 3),
        ];
        let parts = cuts(&samples, 0, 0..8 * RATE, regions.clone(), false, true);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1].owned, 3 * RATE..5 * RATE + RATE / 2);
        assert_eq!(
            parts[1].input,
            3 * RATE - SPEAKER_CONTEXT..5 * RATE + RATE / 2 + SPEAKER_CONTEXT
        );
        assert_eq!(parts[1].second, Some((regions[2], 2340.)));
        assert_eq!(
            cuts(&samples, 0, 0..8 * RATE, regions.clone(), false, false).len(),
            4
        );
        assert_eq!(
            cuts(&samples, 0, 0..5 * RATE + 1, regions, false, true).len(),
            3
        );
        for pair in [
            [speaker(0, RATE, 0), speaker(RATE, 2 * RATE, 1)],
            [speaker(0, RATE / 2, 0), speaker(RATE / 2 + 1, 2 * RATE, 1)],
            [speaker(0, RATE / 2, 0), speaker(RATE / 2, 2 * RATE, 0)],
            [speaker(0, RATE / 2, 0), speaker(RATE / 2, MAX_CORE + 1, 1)],
            [Region::new(0, RATE / 2), speaker(RATE / 2, 2 * RATE, 1)],
        ] {
            assert_eq!(
                cuts(&samples, 0, 0..samples.len(), pair.into(), false, true).len(),
                2
            );
        }
    }

    #[test]
    fn midword_boundary_keeps_whole_words_punctuation_and_trimmed_input_offset() {
        let phrase = "Здравствуйте!\u{00a0}Доброе утро.";
        let result = |words| {
            let mut out = vec![];
            super::super::append(
                &mut out,
                super::super::Prediction {
                    text: phrase.into(),
                    tokens: vec![300..1000, 1140..1520, 1520..3200],
                    word_starts: words,
                    ..Default::default()
                },
                RATE..5 * RATE,
                Some(1700.5),
            );
            out
        };
        assert_eq!(
            result(vec![300, 1140, 1520]),
            [
                Span {
                    start: 1300,
                    end: 1701,
                    text: "Здравствуйте!".into()
                },
                Span {
                    start: 2140,
                    end: 4200,
                    text: "Доброе утро.".into()
                },
            ]
        );
        for words in [
            vec![],
            vec![300, 1140],
            vec![300, 1520, 1140],
            vec![300, 1140, 3200],
            vec![300, 400, 550],
        ] {
            assert_eq!(
                result(words),
                [Span {
                    start: 1300,
                    end: 4200,
                    text: phrase.into()
                }]
            );
        }
    }

    #[test]
    fn parakeet_merges_only_short_non_overlapping_gaps() {
        let mut voice = vec![
            Region::new(0, 17152),
            Region::new(22272, 63286),
            Region::new(64000, 68000),
            Region::new(67000, 70000),
            Region::new(90000, 120000),
        ];
        merge_pauses(&mut voice);
        assert_eq!(
            voice,
            [
                Region::new(0, 68000),
                Region::new(67000, 70000),
                Region::new(90000, 120000)
            ]
        );
    }
}
