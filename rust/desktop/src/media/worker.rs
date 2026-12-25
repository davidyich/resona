use super::follow::{Follow, Microphone};
use super::sources::Selection;
use async_channel::Sender;
use resona_audio::{
    self as audio, CaptureState, Kind, Recorder, Track,
    capture::{Capture, Event, Input, TrackWriter},
    import,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Control {
    pub stop: AtomicBool,
    pub pause: AtomicBool,
    pauses: Mutex<Vec<Instant>>,
    pub mic: Microphone,
    pub ready: AtomicBool,
    pub keep: AtomicBool,
    pub quiet_minutes: AtomicU32,
    pub switching: AtomicBool,
    next: Mutex<Option<Selection>>,
    end: Mutex<Option<Instant>>,
}

impl Control {
    pub fn stop_at(&self, at: Instant) {
        self.end.lock().unwrap().get_or_insert(at);
        self.stop.store(true, Ordering::Release);
    }
    pub fn stopped_at(&self) -> Option<Instant> {
        *self.end.lock().unwrap()
    }

    pub fn toggle_pause(&self) {
        self.toggle_pause_at(Instant::now());
    }

    fn toggle_pause_at(&self, at: Instant) {
        let mut pauses = self.pauses.lock().unwrap();
        if self.ready.load(Ordering::Acquire) && !self.stop.load(Ordering::Acquire) {
            // Several key presses can arrive during a single helper poll.
            pauses.push(at);
            self.pause.fetch_xor(true, Ordering::AcqRel);
        }
    }

    pub fn take_pauses(&self) -> Vec<Instant> {
        std::mem::take(&mut *self.pauses.lock().unwrap())
    }

    pub fn request(&self, next: Selection) -> audio::Result<()> {
        if !self.ready.load(Ordering::Acquire)
            || self.stop.load(Ordering::Acquire)
            || self.switching.swap(true, Ordering::AcqRel)
        {
            return Err(audio::Error::Unavailable);
        }
        *self.next.lock().unwrap() = Some(next);
        Ok(())
    }

    pub fn take_request(&self) -> Option<Selection> {
        self.next.lock().unwrap().take()
    }

    pub fn acknowledge_switch(&self) {
        self.switching.store(false, Ordering::Release);
    }
}

pub(super) enum Update {
    Track(Track, Vec<u8>),
    Tick(CaptureState),
    InputChanged(audio::Result<Selection>),
    Done(audio::Result<bool>),
}

pub(super) enum Source {
    File(PathBuf),
    Live(Kind, Selection),
    Follow(Follow),
}

pub(crate) fn helper(name: &str) -> audio::Result<PathBuf> {
    #[cfg(test)]
    if name == "ffmpeg" {
        return Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../native/bin/ffmpeg")
            .with_extension(std::env::consts::EXE_EXTENSION));
    }
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or(audio::Error::Unavailable)?;
    let dir = if cfg!(target_os = "macos") {
        dir.parent()
            .ok_or(audio::Error::Unavailable)?
            .join("Resources/bin")
    } else {
        dir.join("bin")
    };
    let path = dir
        .join(name)
        .with_extension(std::env::consts::EXE_EXTENSION);
    if path.is_file() {
        Ok(path)
    } else {
        Err(audio::Error::Unavailable)
    }
}

pub(super) struct Worker {
    pub control: Arc<Control>,
    pub sender: Sender<Update>,
}

impl Worker {
    pub fn run(self, source: Source) {
        let result = match source {
            Source::File(path) => self.file(&path),
            Source::Live(kind, input) => self.live(kind, input),
            Source::Follow(follow) => follow.run(&self),
        };
        self.control.mic.close();
        drop(self.sender.send_blocking(Update::Done(result)));
    }

    pub fn writer(&self) -> audio::Result<TrackWriter> {
        let sender = self.sender.clone();
        TrackWriter::new(move |t, b| {
            sender
                .send_blocking(Update::Track(t.clone(), b.to_vec()))
                .map_err(|_| audio::Error::Canceled)
        })
    }

    pub fn tick(&self, recorder: &mut Recorder, elapsed: f64) {
        if self.control.keep.swap(false, Ordering::AcqRel) {
            recorder.keep();
        }
        let quiet_minutes = if self.control.stop.load(Ordering::Acquire) {
            0
        } else {
            self.control.quiet_minutes.load(Ordering::Acquire)
        };
        let _ = self
            .sender
            .try_send(Update::Tick(recorder.tick(elapsed, quiet_minutes)));
    }

    fn file(&self, path: &Path) -> audio::Result<bool> {
        let result = import::ingest(&helper("ffmpeg")?, path, &self.control.stop, |t, b| {
            self.sender
                .send_blocking(Update::Track(t.clone(), b.to_vec()))
                .map_err(|_| audio::Error::Canceled)
        })?;
        Ok(result.incomplete_audio)
    }

    fn live(&self, kind: Kind, input: Selection) -> audio::Result<bool> {
        if cfg!(test) {
            return Err(audio::Error::Unavailable);
        }
        let device = Capture::start(&helper("capture")?, kind, input.input())?;
        self.record_stream(kind, input.mic, device)
    }

    fn finish_switch(&self, result: audio::Result<Selection>) -> audio::Result<()> {
        // The helper has switched, but the UI may still be applying earlier
        // track updates. Keep the picker closed until it knows the new input.
        self.sender
            .send_blocking(Update::InputChanged(result))
            .map_err(|_| audio::Error::Canceled)
    }

    fn record_stream(&self, kind: Kind, mic: bool, mut device: impl Device) -> audio::Result<bool> {
        let mut recorder = Recorder::new(kind, mic);
        let mut writer = self.writer()?;
        let mut changing = None;
        let mut stopping = false;
        let mut last = Instant::now();
        let mut ready = false;
        let result = loop {
            writer.check()?;
            if self.control.stop.load(Ordering::Acquire) && !stopping {
                stopping = true;
                device.stop();
            }
            if !stopping
                && ready
                && changing.is_none()
                && let Some(next) = self.control.take_request()
            {
                match device.switch(next.input()) {
                    Ok(()) => changing = Some(next),
                    Err(e) => self.finish_switch(Err(e))?,
                }
            }
            if ready && last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                if self.sender.is_closed() {
                    return Err(audio::Error::Canceled);
                }
                self.tick(&mut recorder, device.elapsed());
            }
            let event = device.poll(Duration::from_millis(35));
            if ready {
                for at in self.control.take_pauses() {
                    recorder.toggle_pause(device.elapsed_at(at));
                    self.tick(&mut recorder, device.elapsed());
                }
            }
            match event {
                Err(e) => break Err(e),
                Ok(Some(Event::Closed)) => break Ok(()),
                Ok(Some(Event::Ready { has_mic })) => {
                    ready = true;
                    recorder.switched(has_mic);
                    if has_mic && kind != Kind::Dictation {
                        self.control.mic.ready(device.elapsed());
                    } else {
                        self.control.mic.close();
                    }
                    self.control.ready.store(true, Ordering::Release);
                    if let Some(next) = changing.take() {
                        self.finish_switch(Ok(next))?;
                    }
                    self.tick(&mut recorder, device.elapsed());
                }
                Ok(Some(Event::SwitchFailed(reason))) => {
                    changing = None;
                    self.finish_switch(Err(audio::Error::Device(reason)))?;
                }
                Ok(Some(Event::Audio(packet))) => {
                    // Dictation has its own key-down, key-up and pause window on the
                    // helper clock. Only the main recorder removes its paused time.
                    if packet.channel == audio::Channel::Mic
                        && kind != Kind::Dictation
                        && recorder.state().has_mic
                    {
                        self.control.mic.push(packet.at, &packet.pcm);
                    }
                    for chunk in recorder.push(packet.channel, packet.at, &packet.pcm)? {
                        writer.push(chunk)?;
                    }
                }
                Ok(None) => {}
            }
        };
        self.control.mic.close();
        let saved = writer.finish(recorder.finish(stopping));
        result?;
        saved?;
        Ok(false)
    }
}

// Keep the recorder loop identical for the native helper and synthetic streams.
trait Device {
    fn elapsed(&self) -> f64;
    fn elapsed_at(&self, _at: Instant) -> f64 {
        self.elapsed()
    }
    fn stop(&mut self);
    fn switch(&mut self, input: Input) -> audio::Result<()>;
    fn poll(&mut self, timeout: Duration) -> audio::Result<Option<Event>>;
}

impl Device for Capture {
    fn elapsed(&self) -> f64 {
        Capture::elapsed(self)
    }
    fn elapsed_at(&self, at: Instant) -> f64 {
        Capture::elapsed_at(self, at)
    }
    fn stop(&mut self) {
        Capture::stop(self)
    }
    fn switch(&mut self, input: Input) -> audio::Result<()> {
        Capture::switch(self, input)
    }
    fn poll(&mut self, timeout: Duration) -> audio::Result<Option<Event>> {
        Capture::poll(self, timeout)
    }
}

#[cfg(test)]
mod parallel;

#[cfg(test)]
mod tests {
    use super::*;
    use audio::{Channel, capture::Packet};

    #[test]
    fn reminders_observe_live_threshold_edits_and_never_appear_while_stopping() {
        let (sender, events) = async_channel::bounded(8);
        let control = Arc::new(Control::default());
        let worker = Worker {
            sender,
            control: control.clone(),
        };
        let mut recorder = Recorder::new(Kind::Meeting, true);
        let mut tick = |elapsed| {
            worker.tick(&mut recorder, elapsed);
            let Update::Tick(state) = events.try_recv().unwrap() else {
                unreachable!()
            };
            state.quiet
        };
        control.quiet_minutes.store(15, Ordering::Release);
        assert_eq!(tick(120_000.), None);
        control.quiet_minutes.store(2, Ordering::Release);
        assert_eq!(tick(120_100.), Some(2));
        control.keep.store(true, Ordering::Release);
        assert_eq!(tick(120_200.), None);
        assert_eq!(tick(240_500.), Some(2));
        control.quiet_minutes.store(0, Ordering::Release);
        assert_eq!(tick(240_600.), None);
        control.quiet_minutes.store(2, Ordering::Release);
        assert_eq!(tick(240_700.), Some(2));
        control.stop_at(Instant::now());
        assert_eq!(tick(240_800.), None);
    }

    struct Stream {
        control: Arc<Control>,
        step: usize,
        stopped: bool,
        attempts: usize,
    }
    impl Device for Stream {
        fn elapsed(&self) -> f64 {
            self.step as f64 * 10.
        }
        fn stop(&mut self) {
            self.stopped = true;
        }
        fn switch(&mut self, input: Input) -> audio::Result<()> {
            self.attempts += 1;
            assert_eq!(
                input.mic_id,
                if self.attempts == 1 {
                    "device unavailable"
                } else {
                    "replacement"
                }
            );
            Ok(())
        }
        fn poll(&mut self, _: Duration) -> audio::Result<Option<Event>> {
            let packet = |at, v| {
                Event::Audio(Packet {
                    channel: Channel::Mic,
                    at,
                    pcm: vec![v; 160],
                })
            };
            self.step += 1;
            Ok(Some(match self.step {
                1 => Event::Ready { has_mic: true },
                2 => {
                    self.control.request(Selection {
                        mic_id: "device unavailable".into(),
                        ..Default::default()
                    })?;
                    assert!(self.control.request(Selection::default()).is_err());
                    packet(0., 1)
                }
                3 => Event::SwitchFailed("unavailable".into()),
                4 => {
                    // The UI can retry only once it has seen the failure.
                    assert!(self.control.request(Selection::default()).is_err());
                    self.control.acknowledge_switch();
                    self.control.request(Selection {
                        mic_id: "replacement".into(),
                        ..Default::default()
                    })?;
                    packet(10., 2)
                }
                5 => Event::Ready { has_mic: true },
                6 => {
                    assert!(self.control.request(Selection::default()).is_err());
                    self.control.acknowledge_switch();
                    self.control.stop_at(Instant::now());
                    packet(20., 3)
                }
                _ => {
                    assert!(self.stopped);
                    assert_eq!(self.attempts, 2);
                    assert!(self.control.request(Selection::default()).is_err());
                    Event::Closed
                }
            }))
        }
    }

    #[test]
    fn failed_switch_keeps_the_old_stream_and_accepts_a_retry_without_missing_audio() {
        let (sender, output) = async_channel::bounded(12);
        let control = Arc::new(Control::default());
        assert!(control.request(Selection::default()).is_err());
        let worker = Worker {
            sender,
            control: control.clone(),
        };
        worker
            .record_stream(
                Kind::Note,
                true,
                Stream {
                    control,
                    step: 0,
                    stopped: false,
                    attempts: 0,
                },
            )
            .unwrap();
        let mut samples = Vec::new();
        let mut events = Vec::new();
        while let Ok(update) = output.try_recv() {
            match update {
                Update::Track(track, bytes) => {
                    samples.extend(audio::decode(&bytes, track.samples).unwrap())
                }
                Update::InputChanged(result) => events.push(result.ok().map(|s| s.mic_id)),
                _ => {}
            }
        }
        assert_eq!(events, [None, Some("replacement".into())]);
        assert_eq!(samples, [[1; 160], [2; 160], [3; 160]].concat());
    }
}
