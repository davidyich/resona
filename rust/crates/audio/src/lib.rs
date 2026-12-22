//! Mono s16 PCM at 16 kHz. Times crossing the library boundary are in
//! milliseconds. Indexing and overlap calculations use individual samples.
pub mod capture;
mod codec;
pub mod import;
pub mod playback;
mod power;
mod recorder;
pub mod speech;
mod timeline;

pub use codec::{decode, encode, render_audio, wav_header, wav_range};
pub use power::SleepBlocker;
pub use recorder::{CaptureState, Completion, MicrophoneWindow, Recorder};
use serde::{Deserialize, Serialize};
pub use timeline::{Chunk, Timeline, Track};

pub const SAMPLE_RATE: usize = 16_000;
pub const BLOCK: usize = 30 * SAMPLE_RATE;
const PER_MS: usize = SAMPLE_RATE / 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Meeting,
    Note,
    Dictation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Mic,
    System,
}

impl Channel {
    fn name(self) -> &'static str {
        match self {
            Self::Mic => "mic",
            Self::System => "system",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid audio chunk size")]
    ChunkSize,
    #[error("Damaged audio chunk")]
    Damaged,
    #[error("Could not encode audio")]
    Encoder,
    #[error("Invalid audio range")]
    Range,
    #[error("Invalid track metadata")]
    Track,
    #[error("Could not receive audio")]
    Packet,
    #[error("No audio received or the recording was interrupted")]
    Interrupted,
    #[error("Missing tracks. Available audio was saved.")]
    MissingTracks,
    #[error("Recording unavailable")]
    Unavailable,
    #[error("Could not save audio fast enough. Recording stopped.")]
    Overloaded,
    #[error("Audio source did not respond")]
    Timeout,
    #[error("{0}")]
    Device(String),
    #[error("Operation canceled")]
    Canceled,
    #[error("Audio storage failed: {0}")]
    Storage(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

fn sample(at: f64) -> Result<usize> {
    let value = (at * PER_MS as f64).round();
    if !value.is_finite() || !(0.0..=9_007_199_254_740_991.0).contains(&value) {
        return Err(Error::Range);
    }
    Ok(value as usize)
}

fn millis(samples: usize) -> f64 {
    samples as f64 / PER_MS as f64
}

pub fn peak(samples: &[i16]) -> u16 {
    samples.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0)
}

pub fn pcm_from_le(bytes: &[u8]) -> Result<Vec<i16>> {
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(Error::Packet);
    }
    Ok(pairs.iter().copied().map(i16::from_le_bytes).collect())
}
