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
fn hands_free_stop_keeps_the_field_from_the_second_shortcut() {
    let mut sim = Sim::new();
    sim.send("ready");
    sim.send("toggle 1");
    sim.send("toggle 2");
    let mut events = sim.keys.poll().into_iter();
    assert_eq!(events.next(), Some(Event::Ready));
    assert!(matches!(
        events.next().unwrap().action(None),
        Action::Start {
            hands_free: true,
            ..
        }
    ));
    let Action::Stop(Some(target)) = events.next().unwrap().action(Some(true)) else {
        panic!("lost the stop field");
    };
    sim.keys.insert(target, Insertion::Instant, "text").unwrap();
    assert_eq!(sim.read(), "2 instant dGV4dA==\n");
}

#[test]
fn release_selects_a_field_only_when_it_finishes_a_hold() {
    let mut sim = Sim::new();
    let _ = sim.target(1);
    for (serial, hands_free) in [(2, true), (3, false)] {
        sim.send(&format!("up {serial}"));
        let action = sim.keys.poll().pop().unwrap().action(Some(hands_free));
        if hands_free {
            assert_eq!(action, Action::Ignore);
        } else {
            assert!(matches!(action, Action::Stop(Some(t)) if t.id == serial));
        }
    }
}

#[test]
fn overlay_stop_confirms_a_click_only_to_the_original_helper() {
    let mut sim = Sim::new();
    let target = sim.target(1);
    sim.keys.overlay_stop(&target).unwrap();
    assert_eq!(sim.read(), format!("overlay 1 {}\n", std::process::id()));
    let mut other = Sim::new();
    let _ = other.target(1);
    assert!(other.keys.overlay_stop(&target).is_err());
    assert!(other.output.try_recv().is_err());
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
    assert!(
        matches!(Event::Down(sim.target(3)).action(Some(true)), Action::Stop(Some(t)) if t.id == 3)
    );
    assert!(
        matches!(Event::Toggle(sim.target(4)).action(Some(true)), Action::Stop(Some(t)) if t.id == 4)
    );
    assert_eq!(Event::Up(None).action(Some(false)), Action::Stop(None));
    assert_eq!(Event::Closed.action(Some(true)), Action::Stop(None));
    assert_eq!(Event::Cancel.action(Some(false)), Action::Stop(None));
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
fn delivery_receipts_match_the_stop_target_and_helper_generation() {
    let mut sim = Sim::new();
    let target = sim.target(12);
    let receipt = sim.keys.insert(target, Insertion::Instant, "x").unwrap();
    sim.read();
    sim.send("delivery 0 sent");
    sim.send("delivery 12 invalid");
    sim.send("delivery 12 sent extra");
    assert!(sim.keys.poll().is_empty());
    sim.send("delivery 12 sent");
    assert_eq!(sim.keys.poll(), [Event::Delivery(receipt, Ok(()))]);
    for (reason, issue) in [
        ("focus", InsertionIssue::Focus),
        ("modifier", InsertionIssue::Modifier),
        ("clipboard", InsertionIssue::Clipboard),
        ("delivery", InsertionIssue::Delivery),
    ] {
        sim.send(&format!("delivery 12 {reason}"));
        assert_eq!(sim.keys.poll(), [Event::Delivery(receipt, Err(issue))]);
    }
    let mut restarted = Sim::new();
    let _ = restarted.target(12);
    restarted.send("delivery 12 sent");
    assert_ne!(restarted.keys.poll(), [Event::Delivery(receipt, Ok(()))]);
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
        for (msg, issue) in [
            ("miss", InsertionIssue::Focus),
            ("miss focus", InsertionIssue::Focus),
            ("miss modifier", InsertionIssue::Modifier),
            ("miss clipboard", InsertionIssue::Clipboard),
            ("miss delivery", InsertionIssue::Delivery),
        ] {
            sim.send(msg);
            assert_eq!(sim.keys.poll(), [Event::Miss(issue)]);
        }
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
