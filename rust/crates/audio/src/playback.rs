//! Native playback of sparse Resona tracks. Times at the public boundary are
//! milliseconds. Only play/toggle can open an output device, on a worker.
mod device;
mod render;
mod source;

use crate::{Channel, Error, Result, Track, sample};
use render::Renderer;
use source::Source;
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::Duration,
};

pub const RATES: [f64; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub position: f64,
    pub duration: f64,
    pub rate: f64,
    /// None selects the mix of all available channels.
    pub channel: Option<Channel>,
    pub playing: bool,
    pub error: Option<String>,
}

struct Transport {
    state: State,
    revision: u64,
    queue: VecDeque<f32>,
    eof: bool,
    drain: Duration,
    active: bool,
}

impl Transport {
    fn reset(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.queue.clear();
        self.eof = false;
        self.drain = Duration::ZERO;
    }

    fn fail(&mut self, message: String) {
        self.state.playing = false;
        self.state.error = Some(message);
        self.reset();
    }
}

struct Shared {
    inner: Mutex<Transport>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Transport> {
        self.inner.lock().unwrap()
    }

    fn fail(&self, message: String) {
        let mut transport = self.lock();
        if transport.state.playing {
            transport.fail(message);
        }
        self.changed.notify_one();
    }
}

type Driver = fn(&Arc<Shared>, &mut Source) -> Result<()>;

pub struct Player {
    shared: Arc<Shared>,
    source: Arc<Mutex<Source>>,
    channels: [bool; 2],
    driver: Driver,
}

impl Player {
    /// The loader reads an authenticated FLAC by its manifest name. Nothing
    /// is read while constructing, selecting a channel or seeking while paused.
    pub fn new(
        tracks: Vec<Track>,
        duration: f64,
        initial_at: f64,
        load: impl FnMut(&str) -> Result<Vec<u8>> + Send + 'static,
    ) -> Result<Self> {
        let end = sample(duration)?;
        if end == 0 || tracks.is_empty() {
            return Err(Error::Unavailable);
        }
        if !initial_at.is_finite() {
            return Err(Error::Range);
        }
        let mut channels = [false; 2];
        for track in &tracks {
            channels[track.channel as usize] = true;
        }
        let source = Source::new(tracks, end, Box::new(load))?;
        let state = State {
            position: initial_at.clamp(0.0, duration),
            duration,
            rate: 1.0,
            channel: None,
            playing: false,
            error: None,
        };
        Ok(Self {
            channels,
            source: Arc::new(Mutex::new(source)),
            shared: Arc::new(Shared {
                inner: Mutex::new(Transport {
                    state,
                    revision: 0,
                    queue: VecDeque::new(),
                    eof: false,
                    drain: Duration::ZERO,
                    active: false,
                }),
                changed: Condvar::new(),
            }),
            driver: device::drive,
        })
    }

    pub fn state(&self) -> State {
        self.shared.lock().state.clone()
    }

    /// Use the real decoder and ring buffer, with an explicit in-memory sink
    /// instead of opening the system output from desktop integration tests.
    #[cfg(feature = "test-output")]
    pub fn into_test_output(mut self) -> Self {
        self.driver = |shared, source| pump(shared, source, crate::SAMPLE_RATE);
        self
    }

    #[cfg(feature = "test-output")]
    pub fn read_test_frames(&self, out: &mut [i16]) {
        device::write(&self.shared, 1, crate::SAMPLE_RATE, out, Duration::ZERO);
    }

    pub fn play(&self) {
        self.set_playing(Some(true));
    }

    pub fn pause(&self) {
        self.set_playing(Some(false));
    }

    pub fn toggle(&self) {
        self.set_playing(None);
    }

    fn set_playing(&self, value: Option<bool>) {
        let mut transport = self.shared.lock();
        let playing = value.unwrap_or(!transport.state.playing);
        if transport.state.playing == playing {
            return;
        }
        transport.state.playing = playing;
        transport.reset();
        if playing {
            transport.state.error = None;
            if transport.state.position >= transport.state.duration {
                transport.state.position = 0.0;
            }
            if !transport.active {
                let shared = Arc::clone(&self.shared);
                let source = Arc::clone(&self.source);
                let driver = self.driver;
                transport.active = true;
                if let Err(error) = thread::Builder::new()
                    .name("audio-output".into())
                    .spawn(move || worker(shared, source, driver))
                {
                    transport.active = false;
                    transport.fail(error.to_string());
                }
            }
        }
        self.shared.changed.notify_one();
    }

    pub fn seek(&self, ms: f64) {
        if !ms.is_finite() {
            return;
        }
        let mut transport = self.shared.lock();
        transport.state.position = ms.clamp(0.0, transport.state.duration);
        if transport.state.position >= transport.state.duration {
            transport.state.playing = false;
        }
        transport.reset();
        self.shared.changed.notify_one();
    }

    pub fn set_rate(&self, rate: f64) {
        let mut transport = self.shared.lock();
        if RATES.contains(&rate) && rate != transport.state.rate {
            transport.state.rate = rate;
            transport.reset();
            self.shared.changed.notify_one();
        }
    }

    pub fn select(&self, channel: Option<Channel>) {
        let channel = channel.filter(|&c| self.channels[c as usize]);
        let mut transport = self.shared.lock();
        if transport.state.channel != channel {
            transport.state.channel = channel;
            transport.state.error = None;
            transport.reset();
            self.shared.changed.notify_one();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.pause();
    }
}

fn worker(shared: Arc<Shared>, source: Arc<Mutex<Source>>, driver: Driver) {
    let mut source = source.lock().unwrap();
    loop {
        let mut transport = shared.lock();
        if !transport.state.playing {
            transport.active = false;
            drop(transport);
            source.release();
            return;
        }
        drop(transport);
        if let Err(error) = driver(&shared, &mut source) {
            shared.fail(error.to_string());
        }
    }
}

// Keep about 200 ms ahead of the device. Never hold the transport lock
// during file I/O, FLAC decoding, time stretching or resampling. A seek or
// track change also invalidates a read that has not yet finished.
fn pump(shared: &Shared, source: &mut Source, hz: usize) -> Result<()> {
    let mut buffer = Vec::with_capacity(hz / 50);
    shared.lock().queue.reserve(hz / 5 + hz / 50);
    let mut renderer = None;
    let mut revision = None;
    loop {
        let transport = shared.lock();
        let transport = shared
            .changed
            .wait_while(transport, |t| {
                t.state.playing && (t.eof || t.queue.len() >= hz / 5)
            })
            .unwrap();
        if !transport.state.playing {
            return Ok(());
        }
        let changed = revision != Some(transport.revision);
        revision = Some(transport.revision);
        let state = &transport.state;
        let (position, duration, channel, rate) =
            (state.position, state.duration, state.channel, state.rate);
        drop(transport);
        if changed {
            renderer = Some(Renderer::new(
                sample(position)?,
                sample(duration)?,
                channel,
                rate,
                hz,
            ));
        }
        let output = renderer.as_mut().unwrap();
        let result = output.render(source, &mut buffer);
        let mut transport = shared.lock();
        if revision != Some(transport.revision) {
            continue;
        }
        if let Err(error) = result {
            transport.fail(error.to_string());
            return Ok(());
        }
        transport.queue.extend(buffer.iter().copied());
        transport.eof = output.finished();
    }
}

#[cfg(test)]
mod tests;
