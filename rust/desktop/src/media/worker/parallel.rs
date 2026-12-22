//! Drive the production capture and follower loops from a shared fake helper.
//! The parent records through a microphone handoff. Its child receives neither
//! the system mix nor samples recorded after its stream has been closed.
use super::{Control, Device, Event, Follow, Input, Kind, Selection, Update, Worker, audio};
use audio::{
    Channel::{Mic, System},
    capture::{Packet, query::Application},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Pause,
    Stop,
    Lost,
}

struct Session {
    kind: Kind,
    end: End,
    control: Arc<Control>,
    child: Option<Follow>,
    step: usize,
    wall: f64,
    replacement: bool,
    stopping: bool,
}

impl Device for &mut Session {
    fn elapsed(&self) -> f64 {
        self.wall
    }

    fn stop(&mut self) {
        self.stopping = true;
    }

    fn switch(&mut self, input: Input) -> audio::Result<()> {
        assert!(!self.replacement);
        match self.kind {
            Kind::Meeting => assert_eq!(input.args(true), ["record", "both", "10,20", "USB"]),
            Kind::Note => assert_eq!(input.args(false), ["record", "mic", "0", "USB"]),
            Kind::Dictation => unreachable!(),
        }
        self.replacement = true;
        Ok(())
    }

    fn poll(&mut self, _: Duration) -> audio::Result<Option<Event>> {
        let packet = |channel, at, v| {
            Event::Audio(Packet {
                channel,
                at,
                pcm: vec![v; 320],
            })
        };
        let system = |at, v| (self.kind == Kind::Meeting).then(|| packet(System, at, v));
        self.step += 1;
        Ok(match self.step {
            1 => Some(Event::Ready { has_mic: true }),
            2 => {
                // Key-down predates the ready event, so the first sample is included.
                self.child = Some(Follow::attach(
                    &self.control,
                    Instant::now() - Duration::from_secs(1),
                )?);
                let mut next = Selection {
                    mic_id: "USB".into(),
                    ..Default::default()
                };
                if self.kind == Kind::Meeting {
                    next.apps = [10, 20]
                        .map(|pid| Application {
                            pid,
                            name: "Call".into(),
                        })
                        .into();
                }
                self.control.request(next)?;
                Some(packet(Mic, 0., 1))
            }
            3 => system(0., 9),
            4 => {
                assert!(self.replacement);
                self.wall = 20.;
                Some(Event::Ready { has_mic: true })
            }
            5 => {
                self.control.acknowledge_switch();
                Some(packet(Mic, 20., 2))
            }
            6 => system(20., 8),
            7 => {
                self.wall = 40.;
                match self.end {
                    End::Pause => self.control.toggle_pause(),
                    End::Stop => self.control.stop_at(Instant::now()),
                    End::Lost => return Err(audio::Error::Device("disconnected".into())),
                }
                None
            }
            8 if self.end == End::Pause => {
                assert!(Follow::attach(&self.control, Instant::now()).is_err());
                self.wall = 290.;
                self.control.toggle_pause();
                Some(packet(Mic, 150., 99))
            }
            9 if self.end == End::Pause => {
                // A fresh dictation is possible before the previous one finishes
                // writing its own FLAC. The first tap must not be reattached.
                drop(Follow::attach(&self.control, Instant::now())?);
                Some(packet(Mic, 290., 3))
            }
            10 if self.end == End::Pause => {
                self.control.stop_at(Instant::now());
                system(290., 7)
            }
            _ => {
                assert!(self.stopping);
                Some(Event::Closed)
            }
        })
    }
}

fn dictation_audio(output: async_channel::Receiver<Update>) -> Vec<i16> {
    let mut pcm = Vec::new();
    while let Ok(update) = output.try_recv() {
        if let Update::Track(track, bytes) = update {
            assert_eq!(track.channel, Mic);
            assert_eq!(track.start, pcm.len() as f64 / 16.);
            pcm.extend(audio::decode(&bytes, track.samples).unwrap());
        }
    }
    pcm
}

#[test]
fn parent_pause_stop_and_microphone_loss_finish_only_the_attached_dictation() {
    for kind in [Kind::Meeting, Kind::Note] {
        for end in [End::Pause, End::Stop, End::Lost] {
            let (sender, output) = async_channel::bounded(32);
            let control = Arc::new(Control::default());
            let mut session = Session {
                kind,
                end,
                control: control.clone(),
                child: None,
                step: 0,
                wall: 0.,
                replacement: false,
                stopping: false,
            };
            let result = Worker { sender, control }.record_stream(kind, true, &mut session);
            if end == End::Lost {
                assert!(matches!(result, Err(audio::Error::Device(_))));
            } else {
                assert!(!result.unwrap());
            }
            let mut mic = Vec::new();
            let mut system = Vec::new();
            let mut selected = false;
            while let Ok(update) = output.try_recv() {
                match update {
                    Update::Track(track, bytes) => {
                        let target = if track.channel == Mic {
                            &mut mic
                        } else {
                            &mut system
                        };
                        assert_eq!(track.start, 0.);
                        target.extend(audio::decode(&bytes, track.samples).unwrap());
                    }
                    Update::InputChanged(next) => {
                        assert_eq!(next.unwrap().mic_id, "USB");
                        selected = true;
                    }
                    _ => {}
                }
            }
            assert!(selected);
            let count = if end == End::Pause { 3 } else { 2 };
            assert_eq!(mic, [[1; 320], [2; 320], [3; 320]][..count].concat());
            if kind == Kind::Meeting {
                assert_eq!(system, [[9; 320], [8; 320], [7; 320]][..count].concat());
            } else {
                assert!(system.is_empty());
            }
            let (sender, utterance) = async_channel::bounded(8);
            let child = Worker {
                sender,
                control: Arc::default(),
            };
            // Only the parent has stopped. No simulated key-up is needed here.
            assert!(!session.child.take().unwrap().run(&child).unwrap());
            assert_eq!(dictation_audio(utterance), [[1; 320], [2; 320]].concat());
        }
    }
}

// The handover sequence from switch-input.test.ts plus a second, short
// pause/resume pair entirely inside one helper poll.
struct Switches {
    origin: Instant,
    now: u64,
    control: Arc<Control>,
    step: usize,
    attempts: usize,
    stopped: bool,
}

impl Device for Switches {
    fn elapsed(&self) -> f64 {
        self.now as f64
    }

    fn elapsed_at(&self, at: Instant) -> f64 {
        at.duration_since(self.origin).as_millis() as f64
    }

    fn stop(&mut self) {
        self.stopped = true;
    }

    fn switch(&mut self, input: Input) -> audio::Result<()> {
        self.attempts += 1;
        if self.attempts <= 2 {
            assert_eq!(input.args(true), ["record", "both", "10,20", "External"]);
        } else {
            assert_eq!(input.args(true), ["record", "system", "0"]);
        }
        Ok(())
    }

    fn poll(&mut self, _: Duration) -> audio::Result<Option<Event>> {
        let packet = |channel, at, value| {
            Event::Audio(Packet {
                channel,
                at,
                pcm: vec![value; 320],
            })
        };
        let overlap = |at, value| {
            Event::Audio(Packet {
                channel: System,
                at,
                pcm: [[99; 80].as_slice(), &[value; 320]].concat(),
            })
        };
        let at = |ms| self.origin + Duration::from_millis(ms);
        self.step += 1;
        Ok(Some(match self.step {
            1 => Event::Ready { has_mic: true },
            2 => packet(System, 0., 1),
            3 => packet(Mic, 0., 5),
            4 | 6 => {
                self.now = 20;
                if self.step == 6 {
                    self.control.acknowledge_switch();
                }
                self.control.request(Selection {
                    apps: [10, 20]
                        .map(|pid| Application {
                            pid,
                            name: "Call".into(),
                        })
                        .into(),
                    mic: true,
                    mic_id: "External".into(),
                })?;
                if self.step == 4 {
                    return Ok(None);
                }
                packet(Mic, 20., 6)
            }
            5 => Event::SwitchFailed("Device unavailable".into()),
            7 => {
                self.now = 40;
                Event::Ready { has_mic: true }
            }
            8 => {
                self.control.acknowledge_switch();
                packet(System, 20., 2)
            }
            9 => packet(System, 40., 3),
            10 => packet(Mic, 40., 7),
            11 => {
                self.now = 60;
                self.control.toggle_pause_at(at(60));
                self.control.request(Selection {
                    apps: vec![],
                    mic: false,
                    mic_id: "External".into(),
                })?;
                return Ok(None);
            }
            12 => {
                self.now = 160;
                Event::Ready { has_mic: false }
            }
            13 => {
                self.control.acknowledge_switch();
                packet(System, 160., 99)
            }
            14 => {
                self.control.toggle_pause_at(at(180));
                self.now = 195;
                overlap(175., 4)
            }
            15 => {
                self.control.toggle_pause_at(at(200));
                self.control.toggle_pause_at(at(210));
                self.now = 230;
                overlap(205., 8)
            }
            16 => {
                self.control.stop_at(at(230));
                return Ok(None);
            }
            _ => {
                assert!(self.stopped);
                assert_eq!(self.attempts, 3);
                Event::Closed
            }
        }))
    }
}

#[test]
fn meeting_keeps_both_tracks_after_retry_switch_while_paused_and_rapid_resume() {
    let (sender, events) = async_channel::bounded(32);
    let control = Arc::new(Control::default());
    let worker = Worker {
        sender,
        control: control.clone(),
    };
    let stream = Switches {
        origin: Instant::now(),
        now: 0,
        control,
        step: 0,
        attempts: 0,
        stopped: false,
    };
    worker.record_stream(Kind::Meeting, true, stream).unwrap();
    let mut system = Vec::new();
    let mut mic = Vec::new();
    let mut switches = Vec::new();
    let mut ticks = Vec::new();
    while let Ok(update) = events.try_recv() {
        match update {
            Update::Tick(state) => ticks.push(state),
            Update::InputChanged(result) => switches.push(result.ok().map(|s| s.mic)),
            Update::Track(track, bytes) => {
                let lane = if track.channel == System {
                    &mut system
                } else {
                    &mut mic
                };
                assert_eq!(track.start, lane.len() as f64 / 16.);
                lane.extend(audio::decode(&bytes, track.samples).unwrap());
            }
            _ => unreachable!(),
        }
    }
    assert_eq!(switches, [None, Some(true), Some(false)]);
    assert!(ticks.iter().any(|s| s.paused
        && s.has_mic
        && s.elapsed == 60.
        && s.mic > 0.
        && s.system > 0.));
    assert!(ticks.iter().any(|s| s.paused
        && !s.has_mic
        && s.elapsed == 60.
        && s.mic == 0.
        && s.system == 0.));
    let last = ticks.last().unwrap();
    assert!(!last.paused && !last.has_mic);
    assert_eq!(last.elapsed, 100.);
    assert_eq!(mic, [[5; 320], [6; 320], [7; 320]].concat());
    assert_eq!(
        system,
        [[1; 320], [2; 320], [3; 320], [4; 320], [8; 320]].concat()
    );
}
