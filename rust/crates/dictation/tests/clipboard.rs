#![cfg(all(windows, target_env = "msvc", target_arch = "x86_64"))]

use resona_dictation::{Event, Insertion, InsertionIssue, Keys, probe};
use std::{
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn receive(keys: &mut Keys, count: usize) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut result = Vec::new();
    while result.len() < count {
        result.extend(keys.poll());
        assert!(
            Instant::now() < deadline,
            "simulated worker timed out: {result:?}"
        );
        thread::sleep(Duration::from_millis(2));
    }
    result
}

fn build(fixture: &str, tmp: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mocks = root.join("tests/clipboard");
    let keys = root.join("../../../native/keys");
    // Only the in-memory implementations may resolve. Neither the helper
    // main function nor the OS input, clipboard and graphics libraries link.
    let output = find_msvc_tools::find("x86_64-pc-windows-msvc", "cl.exe")
        .expect("MSVC build tools")
        .current_dir(tmp)
        .args(["/nologo", "/std:c++17", "/EHsc", "/MT", "/UNDEBUG", "/I"])
        .arg(&mocks)
        .arg("/I")
        .arg(tmp)
        .arg("/I")
        .arg(keys)
        .arg(mocks.join(format!("{fixture}.cpp")))
        .args([
            "/link",
            "/NODEFAULTLIB:user32.lib",
            "/NODEFAULTLIB:ole32.lib",
            "/NODEFAULTLIB:gdi32.lib",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        Command::new(tmp.join(format!("{fixture}.exe")))
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn original_shortcut_state_machine_accepts_only_simulated_key_events() {
    let tmp = tempfile::tempdir().unwrap();
    // Include only the state transitions. No entry point, input listener,
    // insertion implementation or Windows SDK import is compiled here.
    let source = include_str!("../../../../native/keys/Keys.cpp");
    let code = |from: &str, until: &str| {
        let start = source.find(from).unwrap();
        &source[start..start + source[start..].find(until).unwrap()]
    };
    let body = format!(
        "{}\n{}",
        code("std::map<int,Target> targets", "bool insert("),
        code("void readKeys(", "int main("),
    );
    std::fs::write(tmp.path().join("shortcut.inc"), body).unwrap();
    build("shortcut", tmp.path());
}

#[test]
fn original_insertion_targets_only_the_simulated_field_and_preserves_a_new_copy() {
    let tmp = tempfile::tempdir().unwrap();
    build("insertion", tmp.path());
}

#[test]
fn original_helper_restores_rich_data_without_overwriting_a_later_copy() {
    let tmp = tempfile::tempdir().unwrap();
    build("board", tmp.path());
    let fixture = tmp.path().join("board.exe");
    assert_eq!(probe(&fixture, false), None);
    let mut keys = Keys::new(fixture);
    keys.configure(true, "Control+Meta", "Alt+KeyD").unwrap();
    let mut events = receive(&mut keys, 3).into_iter();
    assert_eq!(events.next(), Some(Event::Ready));
    let Some(Event::Down(target)) = events.next() else {
        panic!("missing insertion target")
    };
    assert_eq!(events.next(), Some(Event::Up(None)));
    keys.insert(target, Insertion::Instant, "synthetic")
        .unwrap();
    assert_eq!(receive(&mut keys, 1), [Event::Miss(InsertionIssue::Focus)]);
    keys.capture().unwrap();
    assert_eq!(
        receive(&mut keys, 2),
        [Event::Captured(Some("Alt+KeyD".into())), Event::Closed]
    );
    assert!(!keys.ready());
}
