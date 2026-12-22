use crate::{BLOCK, Channel, Error, Result, SAMPLE_RATE, Track};
use flacenc::{
    bitsink::ByteSink,
    component::BitRepr,
    config::Encoder,
    error::{SourceError, Verified, Verify},
    source::{Fill, Source},
};
use std::{ops::Range, sync::LazyLock};

static ENCODER: LazyLock<Verified<Encoder>> = LazyLock::new(|| {
    let mut settings = Encoder::default();
    settings.subframe_coding.use_lpc = false;
    settings
        .into_verified()
        .expect("static FLAC encoder configuration")
});

// Borrow native PCM directly. MemSource would make two full i32 copies.
struct Pcm<'a>(&'a [i16]);

impl Source for Pcm<'_> {
    fn channels(&self) -> usize {
        1
    }
    fn bits_per_sample(&self) -> usize {
        16
    }
    fn sample_rate(&self) -> usize {
        SAMPLE_RATE
    }
    fn len_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
    fn read_samples<F: Fill>(
        &mut self,
        n: usize,
        dest: &mut F,
    ) -> std::result::Result<usize, SourceError> {
        let (block, tail) = self.0.split_at(n.min(self.0.len()));
        #[cfg(target_endian = "little")]
        dest.fill_le_bytes(bytemuck::cast_slice(block), 2)?;
        #[cfg(target_endian = "big")]
        dest.fill_interleaved(&block.iter().copied().map(i32::from).collect::<Vec<_>>())?;
        self.0 = tail;
        Ok(block.len())
    }
}

pub fn encode(pcm: &[i16]) -> Result<Vec<u8>> {
    if !(1..=BLOCK).contains(&pcm.len()) {
        return Err(Error::ChunkSize);
    }
    let block = ENCODER.block_size;
    let mut stream = flacenc::encode_with_fixed_block_size(&ENCODER, Pcm(pcm), block)
        .map_err(|_| Error::Encoder)?;
    stream
        .stream_info_mut()
        .set_block_sizes(block, block)
        .map_err(|_| Error::Encoder)?;
    let mut sink = ByteSink::with_capacity(pcm.len() * 8);
    stream.write(&mut sink).map_err(|_| Error::Encoder)?;
    Ok(sink.into_inner())
}

pub fn decode(flac: &[u8], samples: usize) -> Result<Vec<i16>> {
    if !(1..=BLOCK).contains(&samples) {
        return Err(Error::ChunkSize);
    }
    let mut reader = claxon::FlacReader::new(flac).map_err(|_| Error::Damaged)?;
    let info = reader.streaminfo();
    if info.channels != 1
        || info.bits_per_sample != 16
        || info.sample_rate as usize != SAMPLE_RATE
        || info.samples.is_some_and(|n| n != samples as u64)
    {
        return Err(Error::Damaged);
    }
    let mut out = Vec::with_capacity(samples);
    let mut buffer = Vec::new();
    let mut blocks = reader.blocks();
    while let Some(block) = blocks
        .read_next_or_eof(buffer)
        .map_err(|_| Error::Damaged)?
    {
        let n = block.duration() as usize;
        if block.channels() != 1 || out.len() + n > samples {
            return Err(Error::Damaged);
        }
        buffer = block.into_buffer();
        out.extend(buffer[..n].iter().map(|&v| v as i16));
    }
    if out.len() != samples {
        return Err(Error::Damaged);
    }
    Ok(out)
}

/// Only read intersecting FLACs, preserving offsets and saturating in track order.
pub fn render_audio(
    tracks: &[Track],
    range: Range<usize>,
    channel: Option<Channel>,
    mut load: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<Vec<i16>> {
    if range.start > range.end {
        return Err(Error::Range);
    }
    let mut out = vec![0i16; range.len()];
    for track in tracks {
        if channel.is_some_and(|c| track.channel != c) {
            continue;
        }
        let source = track.range()?;
        let left = source.start.max(range.start);
        let right = source.end.min(range.end);
        if left >= right {
            continue;
        }
        let pcm = decode(&load(&track.name)?, track.samples)?;
        let dest = &mut out[left - range.start..right - range.start];
        for (sum, &sample) in dest.iter_mut().zip(&pcm[left - source.start..]) {
            *sum = sum.saturating_add(sample);
        }
    }
    Ok(out)
}

pub fn wav_header(samples: usize) -> Result<[u8; 44]> {
    let size = u32::try_from(samples)
        .ok()
        .and_then(|s| s.checked_mul(2))
        .filter(|s| *s <= u32::MAX - 36)
        .ok_or(Error::Range)?;
    let mut header = [0; 44];
    header[..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&(36 + size).to_le_bytes());
    header[8..16].copy_from_slice(b"WAVEfmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20] = 1;
    header[22] = 1;
    header[24..28].copy_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    header[28..32].copy_from_slice(&(2 * SAMPLE_RATE as u32).to_le_bytes());
    header[32] = 2;
    header[34] = 16;
    header[36..40].copy_from_slice(b"data");
    header[40..].copy_from_slice(&size.to_le_bytes());
    Ok(header)
}

/// Seek by WAV bytes, including odd offsets into PCM or the RIFF header.
pub fn wav_range(
    tracks: &[Track],
    samples: usize,
    bytes: Range<usize>,
    channel: Option<Channel>,
    load: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let header = wav_header(samples)?;
    let end = bytes.end.min(header.len() + samples * 2);
    if end <= bytes.start {
        return Err(Error::Range);
    }
    let mut out = Vec::with_capacity(end - bytes.start);
    if bytes.start < header.len() {
        out.extend_from_slice(&header[bytes.start..end.min(header.len())]);
    }
    if end > header.len() {
        let offset = bytes.start.saturating_sub(header.len());
        let range = offset / 2..(end - header.len()).div_ceil(2);
        let data = render_audio(tracks, range, channel, load)?;
        let count = end - bytes.start - out.len();
        out.extend(
            data.into_iter()
                .flat_map(i16::to_le_bytes)
                .skip(offset % 2)
                .take(count),
        );
    }
    Ok(out)
}
