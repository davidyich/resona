use super::{Shared, Source, pump};
use crate::{Error, Result};
use cpal::{
    Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{sync::Arc, time::Duration};

pub(super) fn drive(shared: &Arc<Shared>, source: &mut Source) -> Result<()> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or(Error::Unavailable)?;
    let supported = device.default_output_config().map_err(device_error)?;
    let fmt = supported.sample_format();
    let config = supported.config();
    let hz = config.sample_rate.0 as usize;
    if config.channels == 0 || !(8000..=768000).contains(&hz) {
        return Err(Error::Unavailable);
    }
    let stream = match fmt {
        SampleFormat::I8 => build::<i8>,
        SampleFormat::I16 => build::<i16>,
        SampleFormat::I24 => build::<cpal::I24>,
        SampleFormat::I32 => build::<i32>,
        SampleFormat::I64 => build::<i64>,
        SampleFormat::U8 => build::<u8>,
        SampleFormat::U16 => build::<u16>,
        SampleFormat::U32 => build::<u32>,
        SampleFormat::U64 => build::<u64>,
        SampleFormat::F32 => build::<f32>,
        SampleFormat::F64 => build::<f64>,
        _ => return Err(Error::Unavailable),
    }(&device, &config, shared)?;
    stream.play().map_err(device_error)?;
    pump(shared, source, hz)?;
    // The device still owns the final output buffer when the clock reaches
    // duration. Give it time to drain before closing the stream.
    let transport = shared.lock();
    if transport.eof && transport.queue.is_empty() {
        let delay = transport.drain;
        drop(
            shared
                .changed
                .wait_timeout_while(transport, delay, |t| t.eof)
                .unwrap(),
        );
    }
    Ok(())
}

fn device_error(error: impl ToString) -> Error {
    Error::Device(error.to_string())
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    shared: &Arc<Shared>,
) -> Result<Stream> {
    let sink = Arc::clone(shared);
    let errors = Arc::clone(shared);
    let channels = config.channels as usize;
    let hz = config.sample_rate.0 as usize;
    device
        .build_output_stream(
            config,
            move |data: &mut [T], info| {
                let stamp = info.timestamp();
                let delay = stamp
                    .playback
                    .duration_since(&stamp.callback)
                    .unwrap_or_default();
                write(&sink, channels, hz, data, delay);
            },
            move |error| errors.fail(error.to_string()),
            None,
        )
        .map_err(device_error)
}

// Never wait for disk, UI or decoder. If a buffer underruns, insert silence
// without skipping any of the recording or advancing its clock.
pub(super) fn write<T: Sample + FromSample<f32>>(
    shared: &Shared,
    channels: usize,
    hz: usize,
    out: &mut [T],
    delay: Duration,
) {
    out.fill(T::EQUILIBRIUM);
    let Ok(mut transport) = shared.inner.try_lock() else {
        return;
    };
    if !transport.state.playing {
        return;
    }
    let frames = (out.len() / channels).min(transport.queue.len());
    for (frame, sample) in out
        .chunks_exact_mut(channels)
        .zip(transport.queue.drain(..frames))
    {
        frame.fill(T::from_sample(sample));
    }
    if transport.eof && transport.queue.is_empty() {
        transport.drain = delay + Duration::from_secs_f64(frames as f64 / hz as f64);
        transport.state.position = transport.state.duration;
        transport.state.playing = false;
    } else {
        let state = &mut transport.state;
        state.position =
            (state.position + 1000.0 * frames as f64 * state.rate / hz as f64).min(state.duration);
    }
    shared.changed.notify_one();
}
