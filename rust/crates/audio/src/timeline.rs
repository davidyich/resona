use crate::{BLOCK, Channel, Error, Result, millis, sample};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub channel: Channel,
    pub name: String,
    pub start: f64,
    pub samples: usize,
}

impl Track {
    pub fn range(&self) -> Result<Range<usize>> {
        let serial = self
            .name
            .strip_prefix(self.channel.name())
            .and_then(|s| s.strip_prefix('-'))
            .and_then(|s| s.strip_suffix(".flac"));
        if !serial.is_some_and(|s| s.len() == 6 && s.bytes().all(|x| x.is_ascii_digit()))
            || self.start < 0.0
            || !(1..=BLOCK).contains(&self.samples)
        {
            return Err(Error::Track);
        }
        let start = sample(self.start)?;
        Ok(start..start + self.samples)
    }

    pub fn end_ms(&self) -> f64 {
        self.start + millis(self.samples)
    }
}

#[derive(Debug)]
pub struct Chunk {
    pub track: Track,
    pub pcm: Vec<i16>,
}

impl Chunk {
    /// Invoke on a worker. Persist the encoded bytes before publishing metadata.
    pub fn save(self, mut commit: impl FnMut(&Track, &[u8]) -> Result<()>) -> Result<Track> {
        let bytes = crate::encode(&self.pcm)?;
        commit(&self.track, &bytes)?;
        Ok(self.track)
    }
}

#[derive(Default)]
struct Stream {
    serial: usize,
    start: usize,
    pcm: Vec<i16>,
}

impl Stream {
    fn flush(&mut self, channel: Channel, chunks: &mut Vec<Chunk>) {
        if self.pcm.is_empty() {
            return;
        }
        let track = Track {
            channel,
            name: format!("{}-{:06}.flac", channel.name(), self.serial),
            start: millis(self.start),
            samples: self.pcm.len(),
        };
        chunks.push(Chunk {
            track,
            pcm: std::mem::take(&mut self.pcm),
        });
        self.serial += 1;
    }
}

#[derive(Default)]
pub struct Timeline {
    streams: [Stream; 2],
    duration: usize,
}

impl Timeline {
    pub fn duration(&self) -> f64 {
        millis(self.duration)
    }

    /// The two sources share a clock. Snap jitter below 10 ms, drop duplicated
    /// samples on overlaps, and leave real gaps sparse instead of storing zeros.
    pub fn add(&mut self, channel: Channel, at: f64, mut pcm: &[i16]) -> Result<Vec<Chunk>> {
        if !at.is_finite() {
            return Err(Error::Range);
        }
        let mut pos = sample(at.max(0.0))?;
        let mut chunks = Vec::new();
        let stream = &mut self.streams[channel as usize];
        if !stream.pcm.is_empty() {
            let expected = stream.start + stream.pcm.len();
            if pos.abs_diff(expected) < 160 {
                pos = expected;
            } else if pos > expected {
                stream.flush(channel, &mut chunks);
            } else {
                pcm = &pcm[(expected - pos).min(pcm.len())..];
                pos = expected;
            }
        }
        while !pcm.is_empty() {
            if stream.pcm.is_empty() {
                if stream.serial >= 1_000_000 {
                    return Err(Error::Track);
                }
                stream.start = pos;
            }
            let count = pcm.len().min(BLOCK - stream.pcm.len());
            stream.pcm.extend_from_slice(&pcm[..count]);
            pos += count;
            pcm = &pcm[count..];
            if stream.pcm.len() == BLOCK {
                stream.flush(channel, &mut chunks);
            }
        }
        self.duration = self.duration.max(pos);
        Ok(chunks)
    }

    pub fn finish(&mut self) -> Vec<Chunk> {
        let mut chunks = Vec::new();
        for channel in [Channel::Mic, Channel::System] {
            self.streams[channel as usize].flush(channel, &mut chunks);
        }
        chunks
    }
}
