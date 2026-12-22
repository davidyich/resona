use super::*;
use Platform::{Mac, Windows};
use serde_json::json;

#[test]
fn all_native_shortcut_masks_match_the_beta16_tables() {
    use sha2::{Digest, Sha256};
    // Independent output of desktop/dictation.ts at e13bdc59: nativeCaptureKeys
    // followed by shortcutFromNative for every code (-1 first) and mask 0..31.
    for (platform, expected) in [
        (
            Windows,
            "68eb70c5178a8a43fa5635decc5bd4ed7d3ae9f3fd6b18249c713b7b14abdcf8",
        ),
        (
            Mac,
            "2a08716113b376e2397ee22184acfb14fcbe86a4f6ca14ccf66ac2fa8ddaa730",
        ),
    ] {
        let mut rows = platform.capture_args().to_vec();
        let keys = rows[0].clone();
        for code in std::iter::once(-1).chain(keys.split(',').map(|s| s.parse().unwrap())) {
            for mask in 0..32 {
                rows.push(platform.shortcut(code, mask).unwrap_or_default());
            }
        }
        assert_eq!(format!("{:x}", Sha256::digest(rows.join("\n"))), expected);
    }
}

#[test]
fn legacy_defaults_are_migrated_once_without_clobbering_a_custom_shortcut() {
    for old in [
        json!(""),
        json!(null),
        json!("Fn"),
        json!("Alt+KeyD"),
        json!("F8"),
        json!(8),
    ] {
        assert_eq!(Windows.initial_hold(&old, false), "Control+Meta");
    }
    assert_eq!(Windows.initial_hold(&json!(9), false), "F9");
    assert_eq!(Windows.initial_hold(&json!("F8"), true), "F8");
    assert_eq!(Windows.initial_hold(&json!("Alt+KeyD"), true), "Alt+KeyD");
    assert_eq!(Mac.initial_hold(&json!(8), false), "Fn");
    assert_eq!(
        Mac.initial_hands_free(&json!(null), "Fn+Space", &[]),
        "Fn+Enter"
    );
    assert_eq!(
        Windows.initial_hands_free(&json!(null), "Control+Meta", &["Alt+D"]),
        "Control+Alt+KeyD"
    );
    assert_eq!(
        Windows.initial_hands_free(&json!(null), "Alt+KeyD", &["Control+Alt+D"]),
        "Control+Shift+KeyD"
    );
    assert!(collide("Meta+KeyJ", "Fn", &["Command+J"]));
    assert!(collide("Control+KeyD", "Alt+KeyD", &["Control+D"]));
    assert!(!collide("Fn", "Fn+Space", &["Alt+J", "", ""]));
}

#[test]
fn physical_keys_are_layout_independent_without_claiming_plain_typing() {
    assert_eq!(
        Windows.meeting_key("KeyD", 3).as_deref(),
        Some("Control+Alt+D")
    );
    assert_eq!(
        Mac.meeting_key("Space", 12).as_deref(),
        Some("Command+Shift+Space")
    );
    assert_eq!(Windows.meeting_key("KeyJ", 8), None);
    assert_eq!(Mac.meeting_key("F9", 4), None);
    for key in ["ControlLeft", "ControlRight", "MetaLeft", "MetaRight"] {
        assert_eq!(Windows.from_key(key, 6).as_deref(), Some("Control+Meta"));
        assert_eq!(Windows.from_key(key, 7), None);
    }
    assert_eq!(Windows.native("Control+Meta"), Some((-1, 6)));
    assert_eq!(Mac.native("Control+Meta"), None);
    assert_eq!(Windows.native("Alt+KeyD"), Some((0x20, 1)));
    assert_eq!(
        Windows.shortcut(0x20, 3).as_deref(),
        Some("Control+Alt+KeyD")
    );
    assert_eq!(Mac.native("Fn"), Some((63, 0)));
    assert_eq!(Mac.native("Fn+Space"), Some((49, 16)));
    assert_eq!(
        Mac.label("Meta+Alt+Space", "Пробел"),
        "Cmd + Option + Пробел"
    );
    assert_eq!(
        Windows.label("Control+NumpadAdd", "Space"),
        "Ctrl + Num Add"
    );
    assert_eq!(
        Windows.normalize("Shift+Alt+KeyA").as_deref(),
        Some("Alt+Shift+KeyA")
    );
    for key in [
        "KeyD",
        "Shift+KeyD",
        "Shift+Digit1",
        "Shift+Numpad6",
        "Control+Control+KeyD",
        "Fn+KeyD",
        "F21",
        "Control+NumpadEqual",
        "Meta",
    ] {
        assert_eq!(Windows.normalize(key), None);
    }
    for platform in [Windows, Mac] {
        let [all, functions, typing] = platform.capture_args();
        assert_eq!(functions.split(',').count(), 20);
        assert!(typing.split(',').count() > 60);
        for code in all.split(',').map(|c| c.parse::<i16>().unwrap()) {
            let mask = if platform == Mac && code == 63 { 0 } else { 2 };
            let normalized = platform.shortcut(code, mask).unwrap();
            assert_eq!(platform.native(&normalized), Some((code, mask)));
        }
    }
}

#[test]
fn only_an_explicit_permission_denial_selects_a_privacy_pane() {
    assert_eq!(probe_issue("ready\r\n", Some(0)), None);
    assert_eq!(probe_issue("denied input\n", Some(2)), Some(Issue::Input));
    assert_eq!(
        probe_issue("denied accessibility", Some(2)),
        Some(Issue::Accessibility)
    );
    for (text, code) in [
        ("", None),
        ("denied input\nready", Some(2)),
        ("ready", Some(2)),
        ("denied accessibility", None),
    ] {
        assert_eq!(probe_issue(text, code), Some(Issue::Failed));
    }
    assert_eq!(key_privacy_pane("26.4"), PrivacyPane::Accessibility);
    assert_eq!(key_privacy_pane("27.2.1"), PrivacyPane::Device);
    assert_eq!(key_privacy_pane("27.3"), PrivacyPane::Privacy);
    assert_eq!(key_privacy_pane("28.0"), PrivacyPane::Privacy);
}
