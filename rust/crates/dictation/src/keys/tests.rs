use super::*;
use std::sync::mpsc::{Receiver, SyncSender};

struct Sim {
    keys: Keys,
    input: SyncSender<String>,
    output: Receiver<(Zeroizing<String>, bool)>,
}

impl Sim {
    fn new() -> Self {
        let (worker, input, output) = Worker::simulated();
        let mut keys = Keys::new(PathBuf::new());
        keys.worker = Some(worker);
        keys.configure(true, "Control+KeyD", "Alt+KeyD").unwrap();
        let sim = Self {
            keys,
            input,
            output,
        };
        let code = if cfg!(target_os = "macos") { 2 } else { 32 };
        assert_eq!(sim.read(), format!("listen {code} 2 {code} 1\n"));
        sim
    }
    fn send(&self, line: &str) {
        self.input.send(line.into()).unwrap();
    }
    fn read(&self) -> String {
        self.output.try_recv().unwrap().0.to_string()
    }
    fn target(&mut self, serial: u32) -> Target {
        if !self.keys.ready() {
            self.send("ready");
            assert_eq!(self.keys.poll(), [Event::Ready]);
        }
        self.send(&format!("down {serial}"));
        let Event::Down(target) = self.keys.poll().pop().unwrap() else {
            panic!()
        };
        target
    }
}

#[test]
fn hold_can_become_hands_free_and_either_binding_finishes_it() {
    let mut sim = Sim::new();
    let Action::Start {
        hands_free: false, ..
    } = Event::Down(sim.target(1)).action(None)
    else {
        panic!()
    };
    sim.send("toggle 2");
    sim.send("up");
    let mut events = sim.keys.poll().into_iter();
    assert_eq!(
        events.next().unwrap().action(Some(false)),
        Action::HandsFree
    );
    assert_eq!(events.next().unwrap().action(Some(true)), Action::Ignore);
    assert_eq!(Event::Down(sim.target(3)).action(Some(true)), Action::Stop);
    assert_eq!(
        Event::Toggle(sim.target(4)).action(Some(true)),
        Action::Stop
    );
    assert_eq!(Event::Up.action(Some(false)), Action::Stop);
    assert_eq!(Event::Closed.action(Some(true)), Action::Stop);
    assert_eq!(Event::Cancel.action(Some(false)), Action::Stop);
}

#[test]
fn only_the_current_capture_can_complete_and_timeout_cancels_the_native_session() {
    let mut sim = Sim::new();
    sim.keys.capture().unwrap();
    assert_eq!(sim.read(), format!("capture 1 {}\n", std::process::id()));
    sim.send("shortcut 7 cancel");
    assert!(sim.keys.poll().is_empty());
    let (code, mask) = PLATFORM.native("Alt+KeyD").unwrap();
    sim.send(&format!("shortcut 1 {code} {mask}"));
    assert_eq!(sim.keys.poll(), [Event::Captured(Some("Alt+KeyD".into()))]);
    sim.keys.capture().unwrap();
    assert_eq!(sim.read(), format!("capture 2 {}\n", std::process::id()));
    sim.keys.capture.as_mut().unwrap().deadline = Instant::now();
    sim.send("shortcut 2 32 1");
    assert_eq!(sim.keys.poll(), [Event::Captured(None)]);
    assert_eq!(sim.read(), "capture off\n");
    sim.keys.capture().unwrap();
    sim.send("denied input");
    assert_eq!(
        sim.keys.poll(),
        [Event::Captured(None), Event::Denied(Issue::Input)]
    );
    drop(sim.input);
    assert_eq!(sim.keys.poll(), [Event::Closed]);
    assert_eq!(sim.keys.issue(), Some(Issue::Input));
}

#[test]
fn insert_is_single_line_utf8_bound_to_one_helper_and_backpressured() {
    for mode in [Insertion::Instant, Insertion::Animated] {
        let mut sim = Sim::new();
        let target = sim.target(1);
        let text = "Привет\nнабор 🦀\r\nlisten off";
        sim.keys.insert(target, mode, text).unwrap();
        let line = sim.read();
        assert_eq!(line.lines().count(), 1);
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        assert_eq!(fields[0], "1");
        assert_eq!(
            fields[1],
            if mode == Insertion::Instant {
                "instant"
            } else {
                "animated"
            }
        );
        assert_eq!(STANDARD.decode(fields[2]).unwrap(), text.as_bytes());
        let target = sim.target(2);
        assert!(matches!(
            sim.keys.insert(target, mode, "busy"),
            Err(Error::Miss)
        ));
        sim.send("miss");
        assert_eq!(sim.keys.poll(), [Event::Miss]);
        let old = sim.target(3);
        let mut restarted = Sim::new();
        let _ = restarted.target(3);
        assert!(matches!(
            restarted.keys.insert(old, mode, text),
            Err(Error::Miss)
        ));
        assert!(restarted.output.try_recv().is_err());
    }
}

#[test]
fn stable_priority_disables_test_listening_and_rejects_an_old_target() {
    let mut sim = Sim::new();
    let target = sim.target(12);
    sim.keys.reserve(true).unwrap();
    assert!(!sim.keys.ready());
    assert!(sim.keys.capture().is_err());
    sim.keys
        .configure(true, "Control+KeyQ", "Control+KeyW")
        .unwrap();
    assert!(sim.keys.worker.is_none());
    assert!(matches!(
        sim.keys.insert(target, Insertion::Instant, "old"),
        Err(Error::Miss)
    ));
    assert!(sim.input.send("down 1".into()).is_err());
    sim.keys.configure(false, "", "").unwrap();
    sim.keys.reserve(false).unwrap();
    assert!(sim.keys.worker.is_none());
}
