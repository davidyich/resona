use std::mem::MaybeUninit;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{ptr, slice};
use std::sync::LazyLock;

use claxon::FlacReader;
use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::config::Encoder;
use flacenc::error::{SourceError, Verified, Verify};
use flacenc::source::{Fill, Source};

const SAMPLE_RATE: u32 = 16_000;
const INVALID_ARGUMENT: i32 = -1;
const OUTPUT_TOO_SMALL: i32 = -2;
const INVALID_FLAC: i32 = -3;
const CODEC_FAILURE: i32 = -4;

static ENCODER: LazyLock<Verified<Encoder>> = LazyLock::new(|| {
    let mut settings = Encoder::default();
    // Fixed predictors retain lossless compression and avoid the LPC analysis pass.
    settings.subframe_coding.use_lpc = false;
    settings
        .into_verified()
        .expect("static FLAC encoder configuration")
});

struct PcmSource<'a>(&'a [u8]);

impl Source for PcmSource<'_> {
    fn channels(&self) -> usize {
        1
    }

    fn bits_per_sample(&self) -> usize {
        16
    }

    fn sample_rate(&self) -> usize {
        SAMPLE_RATE as usize
    }

    fn read_samples<F: Fill>(
        &mut self,
        block_size: usize,
        destination: &mut F,
    ) -> Result<usize, SourceError> {
        let bytes = self.0.len().min(block_size * 2);
        let (block, rest) = self.0.split_at(bytes);
        destination.fill_le_bytes(block, 2)?;
        self.0 = rest;
        Ok(bytes / 2)
    }

    fn len_hint(&self) -> Option<usize> {
        Some(self.0.len() / 2)
    }
}

fn encode(input: &[u8], output: &mut [MaybeUninit<u8>]) -> Result<usize, i32> {
    let block_size = ENCODER.block_size;
    let mut stream = flacenc::encode_with_fixed_block_size(&ENCODER, PcmSource(input), block_size)
        .map_err(|_| CODEC_FAILURE)?;
    // Fixed-block streams report the nominal block size even when their last frame is shorter.
    stream
        .stream_info_mut()
        .set_block_sizes(block_size, block_size)
        .map_err(|_| CODEC_FAILURE)?;
    let mut sink = ByteSink::with_capacity(input.len() * 8);
    stream.write(&mut sink).map_err(|_| CODEC_FAILURE)?;
    let encoded = sink.as_slice();
    let destination = output.get_mut(..encoded.len()).ok_or(OUTPUT_TOO_SMALL)?;
    // SAFETY: the encoder owns the source and capacity has been checked.
    unsafe { ptr::copy_nonoverlapping(encoded.as_ptr(), destination.as_mut_ptr().cast(), encoded.len()) };
    Ok(encoded.len())
}

fn decode(input: &[u8], output: &mut [MaybeUninit<u8>]) -> Result<usize, i32> {
    let mut reader = FlacReader::new(input).map_err(|_| INVALID_FLAC)?;
    let info = reader.streaminfo();
    if info.sample_rate != SAMPLE_RATE || info.channels != 1 || info.bits_per_sample != 16 {
        return Err(INVALID_FLAC);
    }
    if info.samples.is_some_and(|samples| samples > (output.len() / 2) as u64) {
        return Err(OUTPUT_TOO_SMALL);
    }

    let mut offset = 0;
    let mut buffer = Vec::new();
    let mut blocks = reader.blocks();
    while let Some(block) = blocks.read_next_or_eof(buffer).map_err(|_| INVALID_FLAC)? {
        if block.channels() != 1 {
            return Err(INVALID_FLAC);
        }
        let count = block.duration() as usize;
        let end = offset + count * 2;
        let destination = output.get_mut(offset..end).ok_or(OUTPUT_TOO_SMALL)?;
        let decoded = block.into_buffer();
        for (pair, &sample) in destination.chunks_exact_mut(2).zip(&decoded[..count]) {
            let [low, high] = (sample as i16).to_le_bytes();
            pair[0].write(low);
            pair[1].write(high);
        }
        offset = end;
        buffer = decoded;
    }
    if info.samples.is_some_and(|expected| expected != (offset / 2) as u64) {
        return Err(INVALID_FLAC);
    }
    Ok(offset)
}

fn samples(pcm: &[u8]) -> impl Iterator<Item = i16> {
    pcm.chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
}

fn range_end(address: usize, len: usize) -> Option<usize> {
    (len <= i32::MAX as usize).then_some(())?;
    address.checked_add(len)
}

fn disjoint(left: usize, left_len: usize, right: usize, right_len: usize) -> bool {
    match (range_end(left, left_len), range_end(right, right_len)) {
        (Some(left_end), Some(right_end)) => left_end <= right || right_end <= left,
        _ => false,
    }
}

/// # Safety
/// The input must be initialized and readable. The output must be writable.
/// Both buffers must remain allocated for their declared lengths throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn resona_encode(
    pcm: *const u8,
    byte_len: u32,
    out: *mut u8,
    capacity: u32,
) -> i32 {
    if byte_len == 0 || !byte_len.is_multiple_of(2) {
        return INVALID_ARGUMENT;
    }
    // SAFETY: applies the same buffer requirements as this public entry point.
    unsafe { codec(pcm, byte_len, out, capacity, encode) }
}

/// # Safety
/// The input must be initialized and readable. The output must be writable.
/// Both buffers must remain allocated for their declared lengths throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn resona_decode(
    flac: *const u8,
    byte_len: u32,
    out: *mut u8,
    capacity: u32,
) -> i32 {
    if byte_len == 0 {
        return INVALID_ARGUMENT;
    }
    // SAFETY: applies the same buffer requirements as this public entry point.
    unsafe { codec(flac, byte_len, out, capacity, decode) }
}

unsafe fn codec(
    input: *const u8,
    byte_len: u32,
    out: *mut u8,
    capacity: u32,
    operation: fn(&[u8], &mut [MaybeUninit<u8>]) -> Result<usize, i32>,
) -> i32 {
    let len = byte_len as usize;
    let capacity = capacity as usize;
    if input.is_null() || out.is_null() || !disjoint(input.addr(), len, out.addr(), capacity) {
        return INVALID_ARGUMENT;
    }
    // SAFETY: checked for null, address arithmetic and aliasing. Allocation
    // and initialization are the caller's responsibility.
    let input = unsafe { slice::from_raw_parts(input, len) };
    let output = unsafe { slice::from_raw_parts_mut(out.cast(), capacity) };
    match catch_unwind(AssertUnwindSafe(|| operation(input, output))) {
        Ok(Ok(written)) => written as i32,
        Ok(Err(error)) => error,
        Err(_) => CODEC_FAILURE,
    }
}

/// # Safety
/// The caller must provide two readable buffers of `byte_len` bytes.
/// `target` must be writable and may be the same buffer as `pcm`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn resona_mix(target: *mut u8, pcm: *const u8, byte_len: u32) -> i32 {
    if byte_len == 0 {
        return 0;
    }
    let len = byte_len as usize;
    let same = target.cast_const() == pcm;
    if !byte_len.is_multiple_of(2)
        || target.is_null()
        || pcm.is_null()
        || range_end(target.addr(), len).is_none()
        || (!same && !disjoint(target.addr(), len, pcm.addr(), len))
    {
        return INVALID_ARGUMENT;
    }

    // SAFETY: checked for a valid range and no partial overlap with the input.
    let target = unsafe { slice::from_raw_parts_mut(target, len) };
    if same {
        for pair in target.chunks_exact_mut(2) {
            let value = i16::from_le_bytes([pair[0], pair[1]]);
            pair.copy_from_slice(&value.saturating_add(value).to_le_bytes());
        }
    } else {
        let input = unsafe { slice::from_raw_parts(pcm, len) };
        for (pair, source) in target.chunks_exact_mut(2).zip(samples(input)) {
            let value = i16::from_le_bytes([pair[0], pair[1]]);
            pair.copy_from_slice(&value.saturating_add(source).to_le_bytes());
        }
    }
    0
}

/// # Safety
/// The caller must provide `byte_len` readable bytes at `pcm`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn resona_peak(pcm: *const u8, byte_len: u32) -> i32 {
    if byte_len == 0 {
        return 0;
    }
    let len = byte_len as usize;
    if pcm.is_null() || !byte_len.is_multiple_of(2) || range_end(pcm.addr(), len).is_none() {
        return INVALID_ARGUMENT;
    }
    let input = unsafe { slice::from_raw_parts(pcm, len) };
    i32::from(samples(input).map(i16::unsigned_abs).max().unwrap_or(0))
}
