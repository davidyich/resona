use super::worker::{Control, Worker};
use resona_audio::{self as audio, Channel, Kind, MicrophoneWindow, Recorder};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};

type Packet = (f64, Vec<i16>);
struct Sink {
    tx: SyncSender<Packet>,
    overloaded: Arc<AtomicBool>,
}

struct Live {
    origin: Instant,
    sink: Option<Sink>,
}

#[derive(Default)]
pub(super) struct Microphone(Mutex<Option<Live>>);

impl Microphone {
    pub fn ready(&self, elapsed: f64) {
        let origin = Instant::now() - Duration::from_secs_f64(elapsed / 1000.);
        // A microphone-to-microphone handover retains a running child tap.
        self.0
            .lock()
            .unwrap()
            .get_or_insert(Live { origin, sink: None });
    }
    pub fn close(&self) {
        self.0.lock().unwrap().take();
    }
    pub fn push(&self, at: f64, samples: &[i16]) {
        let mut current = self.0.lock().unwrap();
        let Some(live) = current.as_mut() else { return };
        let Some(sink) = &live.sink else { return };
        if let Err(error) = sink.tx.try_send((at, samples.to_vec())) {
            if matches!(error, mpsc::TrySendError::Full(_)) {
                sink.overloaded.store(true, Ordering::Release);
            }
            live.sink = None;
        }
    }
}

pub(super) struct Follow {
    parent: Arc<Control>,
    rx: Receiver<Packet>,
    overloaded: Arc<AtomicBool>,
    start: Instant,
    offset: f64,
}

impl Follow {
    pub fn attach(parent: &Arc<Control>, start: Instant) -> audio::Result<Self> {
        let mut current = parent.mic.0.lock().unwrap();
        let live = current.as_mut().ok_or(audio::Error::Unavailable)?;
        if parent.stop.load(Ordering::Acquire)
            || parent.switching.load(Ordering::Acquire)
            || parent.pause.load(Ordering::Acquire)
            || live.sink.is_some()
        {
            return Err(audio::Error::Unavailable);
        }
        let offset = start.saturating_duration_since(live.origin).as_secs_f64() * 1000.;
        let (tx, rx) = mpsc::sync_channel(32);
        let overloaded = Arc::new(AtomicBool::new(false));
        live.sink = Some(Sink {
            tx,
            overloaded: overloaded.clone(),
        });
        Ok(Self {
            parent: Arc::clone(parent),
            rx,
            overloaded,
            start,
            offset,
        })
    }

    pub fn run(self, worker: &Worker) -> audio::Result<bool> {
        let mut recorder = Recorder::new(Kind::Dictation, true);
        let mut window = MicrophoneWindow::new(self.offset);
        let mut writer = worker.writer()?;
        let mut last = Instant::now();
        worker.control.ready.store(true, Ordering::Release);
        worker.tick(&mut recorder, 0.);
        loop {
            writer.check()?;
            let packet = self.rx.recv_timeout(Duration::from_millis(25));
            let elapsed = self.start.elapsed().as_secs_f64() * 1000.;
            if let Some(end) = worker.control.stopped_at() {
                window.stop(end.saturating_duration_since(self.start).as_secs_f64() * 1000.);
            }
            for at in worker.control.take_pauses() {
                let at = at.saturating_duration_since(self.start).as_secs_f64() * 1000.;
                recorder.toggle_pause(at);
                if !recorder.state().paused {
                    window.resume(at);
                }
                worker.tick(&mut recorder, elapsed);
            }
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                worker.tick(&mut recorder, elapsed);
            }
            match packet {
                Ok((at, pcm)) => {
                    if let Some((at, samples)) = window.push(at, &pcm) {
                        for chunk in recorder.push(Channel::Mic, at, samples)? {
                            writer.push(chunk)?;
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if window.closed(self.offset + elapsed) || worker.sender.is_closed() {
                break;
            }
        }
        writer.finish(recorder.finish(true))?;
        if self.overloaded.load(Ordering::Acquire) {
            return Err(audio::Error::Overloaded);
        }
        Ok(false)
    }
}

impl Drop for Follow {
    fn drop(&mut self) {
        if let Some(live) = self.parent.mic.0.lock().unwrap().as_mut()
            && live
                .sink
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(&s.overloaded, &self.overloaded))
        {
            live.sink = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::worker::Update;
    use super::*;
    #[test]
    fn a_stalled_dictation_releases_its_tap_without_stopping_or_detaching_the_next_one() {
        let parent = Arc::new(Control::default());
        let start = Instant::now();
        parent.mic.ready(0.);
        let slow = Follow::attach(&parent, start).unwrap();
        for i in 0..33 {
            parent.mic.push(f64::from(i * 10), &[5; 160]);
        }
        let next = Follow::attach(&parent, start).unwrap();
        let (sender, rx) = async_channel::bounded(8);
        let worker = Worker {
            control: Arc::default(),
            sender,
        };
        assert!(matches!(slow.run(&worker), Err(audio::Error::Overloaded)));
        assert!(!parent.stop.load(Ordering::Acquire));
        parent.mic.push(330., &[6; 160]);
        parent.mic.close();
        next.run(&worker).unwrap();
        let mut chunks = vec![];
        while let Ok(update) = rx.try_recv() {
            if let Update::Track(track, bytes) = update {
                chunks.push(audio::decode(&bytes, track.samples).unwrap());
            }
        }
        assert_eq!(chunks, [vec![5; 32 * 160], vec![6; 160]]);
    }

    #[test]
    fn concurrent_dictation_clips_late_packets_and_does_not_stop_the_meeting() {
        let parent = Arc::new(Control::default());
        let start = Instant::now();
        assert!(Follow::attach(&parent, start).is_err());
        *parent.mic.0.lock().unwrap() = Some(Live {
            origin: start - Duration::from_millis(80),
            sink: None,
        });
        let follow = Follow::attach(&parent, start).unwrap();
        assert!(Follow::attach(&parent, start).is_err());
        let control = Arc::new(Control::default());
        control.stop_at(start + Duration::from_millis(15));
        let (sender, rx) = async_channel::bounded(8);
        let worker = Worker { control, sender };
        parent.mic.push(70., &[1; 320]);
        parent.mic.push(90., &[2; 320]);
        follow.run(&worker).unwrap();
        let mut samples = Vec::new();
        while let Ok(update) = rx.try_recv() {
            if let Update::Track(track, bytes) = update {
                assert_eq!(track.channel, Channel::Mic);
                samples.extend(audio::decode(&bytes, track.samples).unwrap());
            }
        }
        assert_eq!(samples, [&[1; 160][..], &[2; 80][..]].concat());
        assert!(!parent.stop.load(Ordering::Acquire));
        assert!(Follow::attach(&parent, Instant::now()).is_ok());
        parent.mic.close();
        assert!(Follow::attach(&parent, Instant::now()).is_err());
    }
}
