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

fn live(kind: Kind, input: Option<Selection>) -> crate::media::Active {
    crate::media::Active {
        id: format!("{kind:?}"),
        control: Arc::default(),
        live: true,
        elapsed: 0.,
        submit: None,
        input,
        kind,
    }
}

#[test]
fn meeting_without_mic_and_dictation_have_independent_devices_and_controls() {
    use crate::media::{Media, Source};
    use std::sync::atomic::Ordering;
    for stop_meeting_first in [true, false] {
        let system = Selection {
            apps: vec![Application {
                pid: 19,
                name: "Synthetic call".into(),
            }],
            mic: false,
            mic_id: "one-off".into(),
        };
        let mut media = Media {
            active: Some(live(Kind::Meeting, Some(system.clone()))),
            ..Default::default()
        };
        let meeting = media.active.as_ref().unwrap().control.clone();
        meeting.ready.store(true, Ordering::Release);
        meeting.toggle_pause();
        let Source::Live(Kind::Dictation, selection) =
            media.dictation_source("USB", Instant::now()).unwrap()
        else {
            panic!("system capture cannot supply dictation");
        };
        assert_eq!(selection.input().args(false), ["record", "mic", "0", "USB"]);
        assert_eq!(media.active.as_ref().unwrap().input.as_ref(), Some(&system));
        assert_eq!(system.input().args(true), ["record", "system", "19"]);
        media.dictation = Some(live(Kind::Dictation, Some(selection)));
        assert!(media.attached_dictation().is_none());
        let dictation = media.dictation.as_ref().unwrap().control.clone();
        dictation.ready.store(true, Ordering::Release);
        assert!(!dictation.pause.load(Ordering::Acquire));
        meeting.toggle_pause();
        dictation.toggle_pause();
        assert!(!meeting.pause.load(Ordering::Acquire));
        dictation.toggle_pause();
        if stop_meeting_first {
            media.stop_primary();
            assert!(meeting.stopped_at().is_some() && dictation.stopped_at().is_none());
        } else {
            dictation.stop_at(Instant::now());
            assert!(meeting.stopped_at().is_none());
        }
    }
    let shared = Media {
        active: Some(live(Kind::Meeting, Some(Selection::default()))),
        dictation: Some(live(Kind::Dictation, None)),
        ..Default::default()
    };
    let meeting = &shared.active.as_ref().unwrap().control;
    meeting.mic.ready(0.);
    assert!(matches!(
        shared.dictation_source("USB", Instant::now()),
        Ok(Source::Follow(_))
    ));
    shared.stop_primary();
    assert!(meeting.stopped_at().is_some());
    assert_eq!(
        meeting.stopped_at(),
        shared.dictation.unwrap().control.stopped_at()
    );
}

#[test]
fn parallel_helpers_keep_system_and_dictation_audio_in_separate_flac_tracks() {
    struct Stream {
        input: std::sync::mpsc::Receiver<Option<Event>>,
        stopped: bool,
    }
    impl Device for Stream {
        fn elapsed(&self) -> f64 {
            0.
        }
        fn stop(&mut self) {
            self.stopped = true;
        }
        fn switch(&mut self, _: Input) -> audio::Result<()> {
            unreachable!()
        }
        fn poll(&mut self, _: Duration) -> audio::Result<Option<Event>> {
            let event = self.input.recv_timeout(Duration::from_secs(5)).unwrap();
            if matches!(event, Some(Event::Closed)) {
                assert!(self.stopped);
            }
            Ok(event)
        }
    }
    std::thread::scope(|scope| {
        let start = |kind, mic| {
            let (send, input) = std::sync::mpsc::channel();
            let (sender, events) = async_channel::bounded(16);
            let worker = Worker {
                sender,
                control: Arc::default(),
            };
            let control = worker.control.clone();
            let handle = scope.spawn(move || {
                worker.record_stream(
                    kind,
                    mic,
                    Stream {
                        input,
                        stopped: false,
                    },
                )
            });
            send.send(Some(Event::Ready { has_mic: mic })).unwrap();
            let frames = send.clone();
            let finish = move || {
                control.stop_at(Instant::now());
                // Wake a pending poll before the helper confirms shutdown.
                send.send(None).unwrap();
                send.send(Some(Event::Closed)).unwrap();
                handle.join().unwrap().unwrap();
            };
            (frames, events, finish)
        };
        let (call, meeting, first) = start(Kind::Meeting, false);
        let (voice, dictation, second) = start(Kind::Dictation, true);
        let packet = |channel, at, value| {
            Some(Event::Audio(Packet {
                channel,
                at,
                pcm: vec![value; 320],
            }))
        };
        call.send(packet(System, 0., 111)).unwrap();
        voice.send(packet(Mic, 0., 777)).unwrap();
        call.send(packet(System, 20., 112)).unwrap();
        first();
        voice.send(packet(Mic, 20., 778)).unwrap();
        second();
        let mut system = Vec::new();
        while let Ok(update) = meeting.try_recv() {
            if let Update::Track(track, bytes) = update {
                assert_eq!(track.channel, System);
                system.extend(audio::decode(&bytes, track.samples).unwrap());
            }
        }
        assert_eq!(system, [[111; 320], [112; 320]].concat());
        assert_eq!(
            dictation_audio(dictation),
            [[777; 320], [778; 320]].concat()
        );
    });
}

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
                // Pausing the parent must not tear down the active dictation.
                assert!(Follow::attach(&self.control, Instant::now()).is_err());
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
fn parent_pause_keeps_dictation_but_stop_and_microphone_loss_end_it() {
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
            if end == End::Pause {
                let mut packets = vec![];
                while let Ok(update) = utterance.try_recv() {
                    if let Update::Track(track, bytes) = update {
                        assert_eq!(track.channel, Mic);
                        packets.push((track.start, audio::decode(&bytes, track.samples).unwrap()));
                    }
                }
                assert_eq!(
                    packets,
                    vec![
                        (0., [[1; 320], [2; 320]].concat()),
                        (150., vec![99; 320]),
                        (290., vec![3; 320])
                    ]
                );
            } else {
                assert_eq!(dictation_audio(utterance), [[1; 320], [2; 320]].concat());
            }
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

#[test]
fn paused_note_and_meeting_route_only_mic_to_the_dictation() {
    struct Paused {
        step: usize,
        now: f64,
        control: Arc<Control>,
        child: Option<Follow>,
        kind: Kind,
    }
    impl Device for &mut Paused {
        fn elapsed(&self) -> f64 {
            self.now
        }
        fn stop(&mut self) {}
        fn switch(&mut self, _: Input) -> audio::Result<()> {
            unreachable!()
        }
        fn poll(&mut self, _: Duration) -> audio::Result<Option<Event>> {
            let frame = |channel, at, value| {
                Event::Audio(Packet {
                    channel,
                    at,
                    pcm: vec![value; 320],
                })
            };
            self.step += 1;
            Ok(match self.step {
                1 => Some(Event::Ready { has_mic: true }),
                2 => Some(frame(Mic, 0., 1)),
                3 => (self.kind == Kind::Meeting).then(|| frame(System, 0., 2)),
                4 => {
                    self.now = 20.;
                    self.control.toggle_pause();
                    None
                }
                5 => {
                    let key = Instant::now() - Duration::from_secs(1);
                    self.child = Some(Follow::attach(&self.control, key)?);
                    assert!(Follow::attach(&self.control, key).is_err());
                    Some(frame(Mic, 20., 3))
                }
                6 => (self.kind == Kind::Meeting).then(|| frame(System, 20., 99)),
                7 => Some(frame(Mic, 40., 4)),
                8 => {
                    self.now = 60.;
                    self.control.toggle_pause();
                    None
                }
                9 => Some(frame(Mic, 60., 5)),
                10 => (self.kind == Kind::Meeting).then(|| frame(System, 60., 6)),
                11 => {
                    self.control.stop_at(Instant::now());
                    None
                }
                _ => Some(Event::Closed),
            })
        }
    }
    for kind in [Kind::Note, Kind::Meeting] {
        let control = Arc::new(Control::default());
        let mut device = Paused {
            step: 0,
            now: 0.,
            control: control.clone(),
            child: None,
            kind,
        };
        let (sender, output) = async_channel::bounded(32);
        Worker { sender, control }
            .record_stream(kind, true, &mut device)
            .unwrap();
        let mut main = [vec![], vec![]];
        while let Ok(update) = output.try_recv() {
            if let Update::Track(track, bytes) = update {
                main[track.channel as usize].extend(audio::decode(&bytes, track.samples).unwrap());
            }
        }
        assert_eq!(main[0], [[1; 320], [5; 320]].concat());
        if kind == Kind::Meeting {
            assert_eq!(main[1], [[2; 320], [6; 320]].concat());
        }
        let (sender, output) = async_channel::bounded(8);
        let child = Worker {
            sender,
            control: Arc::default(),
        };
        device.child.take().unwrap().run(&child).unwrap();
        let mut voice = vec![];
        while let Ok(update) = output.try_recv() {
            if let Update::Track(track, bytes) = update {
                assert_eq!(track.channel, Mic);
                assert_eq!(track.start, 20.);
                voice.extend(audio::decode(&bytes, track.samples).unwrap());
            }
        }
        assert_eq!(voice, [[3; 320], [4; 320], [5; 320]].concat());
    }
}
