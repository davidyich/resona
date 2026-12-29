//! Local recognition in source sample coordinates. A decoder owns one native
//! model and one session. Never use overlapping calls on the same session.
use crate::{Channel, Kind, PER_MS, SAMPLE_RATE};
use serde::{Deserialize, Serialize};
use std::ops::Range;
mod activity;
mod bundle;
#[cfg(all(windows, target_arch = "x86_64"))]
pub mod cuda;
mod job;
mod models;
pub mod native;
#[cfg(feature = "test-channel")]
mod performance;
mod trash;
mod worker;
pub use job::{CloudDecoder, DictationPass, Models, Recognizer, Recording, Stages};
pub use models::{ModelId, ModelInfo, ModelSpec, ModelStore};
#[cfg(feature = "test-channel")]
pub use performance::Measurement;
pub use trash::recycle_directory;
pub use worker::activity_worker;
pub use worker::tinyasr::TinyAsr;

const FRAME: usize = SAMPLE_RATE / 25;
const MAX_INPUT: usize = SAMPLE_RATE * 300;

#[derive(Debug, thiserror::Error)]
pub enum SpeechError {
    #[error("Invalid speech window")]
    Window,
    #[error("Local transcription did not complete")]
    Truncated,
    #[error("Recognition canceled")]
    Canceled,
    #[error("{0}")]
    Cloud(String),
    #[error("Speech worker exited")]
    ProcessLost,
    #[error("Speech analysis failed: {0}")]
    Activity(String),
    #[error("Speech backend unavailable")]
    Unavailable,
    #[error("Incompatible transcribe.cpp ABI")]
    Abi,
    #[error("Invalid speech model path")]
    Path,
    #[error("Unsupported model for this operation")]
    Model,
    #[error("Speech model is not installed ({0})")]
    Missing(&'static str),
    #[error("Model download did not match its expected SHA-256 and size")]
    Checksum,
    #[error("The selected model does not support this speech language")]
    Language,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("Native inference failed ({0})")]
    Native(i32),
    #[error(transparent)]
    Load(#[from] libloading::Error),
    #[error(transparent)]
    Audio(#[from] crate::Error),
}

pub type Result<T> = std::result::Result<T, SpeechError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Auto,
    Cpu,
    Vulkan,
    Cuda,
}

impl Backend {
    pub fn gigaam4(kind: Kind, windows: bool, cuda: bool, requested: Option<Self>) -> Self {
        match requested {
            Some(backend @ (Self::Cpu | Self::Auto)) => backend,
            _ if !windows => Self::Auto,
            _ if kind == Kind::Dictation => Self::Cpu,
            _ if cuda && requested != Some(Self::Vulkan) => Self::Cuda,
            _ => Self::Vulkan,
        }
    }

    /// Keep a failed accelerator off the rest of this job. The callback
    /// replays the *same* batch after shutting down its previous worker.
    pub fn retry<T>(&mut self, mut run: impl FnMut(Self) -> Result<T>) -> Result<T> {
        let mut first = true;
        loop {
            let error = match run(*self) {
                Ok(value) => return Ok(value),
                Err(err @ (SpeechError::Canceled | SpeechError::Window)) => return Err(err),
                Err(err) => err,
            };
            *self = match *self {
                Self::Cuda => Self::Vulkan,
                Self::Vulkan => Self::Cpu,
                _ if first && matches!(error, SpeechError::ProcessLost) => Self::Cpu,
                _ => return Err(error),
            };
            first = false;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub text: String,
    #[serde(serialize_with = "json_ms")]
    pub start: f64,
    #[serde(serialize_with = "json_ms")]
    pub end: f64,
    pub channel: Channel,
    #[serde(
        rename = "turnStart",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub turn_start: bool,
}

// Match JSON.stringify for whole milliseconds as well as sub-sample offsets.
fn json_ms<S: serde::Serializer>(ms: &f64, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    if ms.fract() == 0.0 {
        serializer.serialize_i64(*ms as i64)
    } else {
        serializer.serialize_f64(*ms)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Prediction {
    pub text: String,
    pub segments: Vec<Span>,
    pub tokens: Vec<Range<i64>>,
    /// Valid SentencePiece word starts relative to this decoder input.
    pub word_starts: Vec<i64>,
}

pub trait Decoder {
    fn max_audio_ms(&self) -> usize {
        28_000
    }
    fn run(&mut self, samples: &[f32]) -> Result<Prediction>;
}

pub fn samples_from_pcm(pcm: &[i16]) -> Vec<f32> {
    pcm.iter().map(|&s| f32::from(s) / 32768.0).collect()
}

/// Preserve a 25 ms analysis frame before the first nonzero sample and
/// a 250 ms trailing margin. Return absolute indices for timestamp recovery.
pub fn gigaam_window(samples: &[f32], range: Range<usize>) -> Option<Range<usize>> {
    let slice = samples.get(range.clone())?;
    let first = slice.iter().position(|&s| s != 0.0)?;
    let end = slice.iter().rposition(|&s| s != 0.0)? + 1;
    Some(
        range.start + first.saturating_sub(SAMPLE_RATE / 40)
            ..range.start + slice.len().min(end + SAMPLE_RATE / 4),
    )
}

fn quiet_cut(samples: &[f32], target: usize, search: usize) -> usize {
    let mut best = target;
    let mut energy = f64::INFINITY;
    for offset in (FRAME..=target.min(search)).step_by(FRAME) {
        let start = target - offset;
        let level: f64 = samples[start..start + FRAME]
            .iter()
            .map(|&x| f64::from(x).powi(2))
            .sum();
        if level < energy {
            energy = level;
            best = start + FRAME / 2;
        }
    }
    best
}

fn window_end(samples: &[f32], start: usize, limit: usize) -> usize {
    let end = samples.len().min(start + limit);
    if end == samples.len() || limit < SAMPLE_RATE * 4 {
        end
    } else {
        quiet_cut(samples, end, SAMPLE_RATE * 2)
    }
}

// Preserve punctuation and normalized spellings. A word belongs to the turn
// in which it starts, even if the speaker boundary bisects that word.
fn split_turn(span: &mut Span, words: &[i64], cut: f64) -> Option<Span> {
    if cut <= span.start as f64
        || cut >= span.end as f64
        || words.len() < 2
        || words[0] < span.start
        || words.last()? >= &span.end
        || !words.is_sorted()
    {
        return None;
    }
    let index = words.partition_point(|&ms| (ms as f64) < cut);
    if index == 0 || index == words.len() {
        return None;
    }
    let mut count = 0;
    let mut at = 0;
    let mut space = true;
    let whitespace = |c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}');
    for (byte, c) in span.text.char_indices() {
        let next = whitespace(c);
        if space && !next {
            if count == index {
                at = byte;
            }
            count += 1;
        }
        space = next;
    }
    if count != words.len() {
        return None;
    }
    let tail = Span {
        start: words[index],
        end: span.end,
        text: span.text.split_off(at),
    };
    span.text
        .truncate(span.text.trim_end_matches(whitespace).len());
    span.end = cut.round() as i64;
    Some(tail)
}

fn append(out: &mut Vec<Span>, result: Prediction, range: Range<usize>, turn: Option<f64>) {
    let ms = |sample| ((sample + PER_MS / 2) / PER_MS) as i64;
    let offset = ms(range.start);
    let end = ms(range.end);
    let before = out.len();
    let timed = |start: i64, stop: i64, text: &str| Span {
        start: end.min(offset.saturating_add(start)),
        end: end.min(offset.saturating_add(stop)),
        text: text.trim().into(),
    };
    for seg in result.segments {
        if seg.start >= 0 && seg.end > seg.start && !seg.text.trim().is_empty() {
            out.push(timed(seg.start, seg.end, &seg.text));
        }
    }
    if before == out.len() && !result.text.trim().is_empty() {
        let mut first = i64::MAX;
        let mut last = -1;
        for token in result.tokens {
            if token.start >= 0 && token.end > token.start {
                first = first.min(token.start);
                last = last.max(token.end);
            }
        }
        let mut span = if last < 0 {
            timed(0, end - offset, &result.text)
        } else {
            timed(first, last, &result.text)
        };
        let tail = turn.and_then(|cut| {
            let mut starts = result.word_starts;
            for start in &mut starts {
                *start = start.saturating_add(offset);
            }
            split_turn(&mut span, &starts, cut)
        });
        out.push(span);
        out.extend(tail);
    }
}

fn decode_part(
    decoder: &mut impl Decoder,
    samples: &[f32],
    range: Range<usize>,
    trim: bool,
    turn: Option<f64>,
    depth: usize,
    out: &mut Vec<Span>,
) -> Result<()> {
    let range = if trim {
        let Some(range) = gigaam_window(samples, range) else {
            return Ok(());
        };
        range
    } else {
        if samples[range.clone()].iter().all(|&s| s == 0.0) {
            return Ok(());
        }
        range
    };
    match decoder.run(&samples[range.clone()]) {
        Ok(prediction) => append(out, prediction, range, turn),
        Err(SpeechError::Truncated) if depth < 3 && range.len() >= 4 * SAMPLE_RATE => {
            // Discard the partial output. Keep successful neighboring passages.
            let cut = window_end(samples, range.start, range.len() / 2);
            decode_part(
                decoder,
                samples,
                range.start..cut,
                trim,
                turn,
                depth + 1,
                out,
            )?;
            decode_part(decoder, samples, cut..range.end, trim, turn, depth + 1, out)?;
        }
        Err(err) => return Err(err),
    }
    Ok(())
}

pub fn decode_window(
    decoder: &mut impl Decoder,
    pcm: &[i16],
    gigaam4_meeting: bool,
) -> Result<Vec<Span>> {
    if pcm.len() > MAX_INPUT {
        return Err(SpeechError::Window);
    }
    let samples = samples_from_pcm(pcm);
    decode_samples(decoder, &samples, gigaam4_meeting, None)
}

fn decode_samples(
    decoder: &mut impl Decoder,
    samples: &[f32],
    gigaam4_meeting: bool,
    turn: Option<f64>,
) -> Result<Vec<Span>> {
    let limit = match decoder.max_audio_ms() {
        0 => 28_000,
        n => n.min(28_000),
    } * PER_MS;
    let mut start = 0;
    let mut result = Vec::new();
    while start < samples.len() {
        let end = window_end(samples, start, limit);
        decode_part(
            decoder,
            samples,
            start..end,
            gigaam4_meeting,
            turn,
            0,
            &mut result,
        )?;
        start = end;
    }
    Ok(result)
}
