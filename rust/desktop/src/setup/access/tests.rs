use super::{
    Field, Guide, Issue, Language, Probe, Signal,
    macos::{Action, Prompts, Repair},
};
use resona_audio::capture::query::Access;

#[test]
fn recording_checks_only_the_requested_inputs() {
    let mut guide = Guide::default();
    assert!(!guide.inputs_available(true, false, "A"));
    assert!(!guide.inputs_available(false, true, "A"));
    guide.access.granted = [false, true];
    assert!(guide.inputs_available(false, true, "A"));
    assert!(!guide.inputs_available(true, true, "A"));
    guide.finish_probe(
        "A".into(),
        Some(Probe {
            mic: true,
            mic_signal: false,
            system: true,
            system_signal: true,
        }),
    );
    assert!(guide.inputs_available(true, true, "A"));
    assert!(!guide.inputs_available(true, true, "B"));
    guide.access.granted = [true, false];
    guide.system = Signal::Missing;
    assert!(guide.inputs_available(true, false, "B"));
    assert!(!guide.inputs_available(true, true, "B"));
}

#[test]
fn permissions_require_an_explicit_action_per_service() {
    use Action::{Pane, Request};
    let mut prompts = Prompts::default();
    let mut state = Access {
        mic: "not-determined".into(),
        system: false,
    };
    for issue in [
        None,
        Some(Issue::Input),
        Some(Issue::Accessibility),
        Some(Issue::Failed),
    ] {
        assert_eq!(prompts.decide(None, Some(&state), issue), Action::None);
    }
    assert_eq!(prompts.decide(Some(Field::Mic), None, None), Action::None);
    assert_eq!(
        prompts.decide(Some(Field::Mic), Some(&state), None),
        Request
    );
    state.mic = "denied".into();
    assert_eq!(
        prompts.decide(Some(Field::Mic), Some(&state), None),
        Pane("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
    );
    for (field, issue, url) in [
        (
            Field::System,
            None,
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        ),
        (
            Field::Keys,
            Some(Issue::Input),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent",
        ),
        (
            Field::Keys,
            Some(Issue::Accessibility),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        ),
    ] {
        assert_eq!(prompts.decide(Some(field), Some(&state), issue), Request);
        assert_eq!(prompts.decide(Some(field), Some(&state), issue), Pane(url));
    }
    state.mic = "granted".into();
    state.system = true;
    for field in [Field::Mic, Field::System, Field::Keys] {
        assert_eq!(
            prompts.decide(Some(field), Some(&state), None),
            Action::None
        );
    }
    assert_eq!(
        prompts.decide(Some(Field::Keys), None, Some(Issue::Failed)),
        Action::None
    );
}

#[test]
fn repair_requires_the_same_currently_denied_service() {
    let mut audio = Access {
        mic: "denied".into(),
        system: false,
    };
    for (field, issue, denied, service) in [
        (Field::Mic, None, Repair::Mic, "Microphone"),
        (Field::System, None, Repair::System, "ScreenCapture"),
        (
            Field::Keys,
            Some(Issue::Input),
            Repair::Input,
            "ListenEvent",
        ),
        (
            Field::Keys,
            Some(Issue::Accessibility),
            Repair::Accessibility,
            "Accessibility",
        ),
    ] {
        let target = Repair::missing(field, Some(&audio), issue);
        assert_eq!(target, Some(denied));
        assert_eq!(target.map(Repair::service), Some(service));
        assert_eq!(Repair::missing(field, None, Some(Issue::Failed)), None);
    }
    audio.mic = "restricted".into();
    audio.system = true;
    assert_eq!(Repair::missing(Field::Mic, Some(&audio), None), None);
    assert_eq!(Repair::missing(Field::System, Some(&audio), None), None);
}

#[test]
fn check_distinguishes_silence_from_a_missing_device_and_ignores_stale_signals() {
    let mut guide = Guide::default();
    for (voice, music, expected) in [
        (false, false, "No app audio"),
        (false, true, "No voice"),
        (true, false, "No app audio"),
        (true, true, "Both sources"),
    ] {
        guide.access.checking = true;
        guide.finish_probe(
            "A".into(),
            Some(Probe {
                mic: true,
                mic_signal: voice,
                system: true,
                system_signal: music,
            }),
        );
        assert!(!guide.access.checking);
        assert!(guide.message(Language::En, "A").starts_with(expected));
        assert_eq!(guide.observed("B"), (Signal::Idle, guide.system));
        assert!(guide.message(Language::Ru, "B").starts_with("Скажите"));
    }
    guide.finish_probe("A".into(), None);
    assert_eq!(guide.observed("A"), (Signal::Missing, Signal::Missing));
    assert!(guide.message(Language::Ru, "A").starts_with("Проверьте"));
}

#[cfg(windows)]
pub(in crate::setup) fn exercise(
    root: &gpui::Entity<crate::Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    use crate::settings::Tab;
    use anyhow::{Context as _, ensure};
    use gpui::px;
    use serde_json::json;
    let original = root.read(cx).mic_id().to_owned();
    for lang in [Language::Ru, Language::En] {
        for theme in ["light", "dark"] {
            root.update(cx, |app, cx| {
                app.lang = lang;
                app.open_settings(Tab::System, cx);
                app.save_setting(json!({"theme":theme}), cx);
                app.guide.finish_probe(original.clone(), None);
                app.guide.observed_pane = None;
                app.focus.focus(win, cx);
            });
            win.draw(cx).clear(cx);
            let observed = &root.read(cx).appearance;
            for (row, last, height) in [
                ("device-heading", 1, 34.),
                ("access-mic", 2, 34.),
                ("access-system", 2, 34.),
                ("access-keys", 2, 34.),
                ("device-picker", 1, 34.),
                ("device-check", 1, 34.),
            ] {
                let label = observed
                    .observed_bounds(row, last - 1)
                    .context("missing device text")?;
                let right = observed
                    .observed_bounds(row, last)
                    .context("missing device action")?;
                ensure!(
                    label.right() <= right.left()
                        && label.size.width > px(0.)
                        && right.right() <= win.viewport_size().width
                        && (right.size.height - px(height)).abs() <= px(1.),
                    "misaligned device row {row}: {label:?} vs {right:?}"
                );
            }
            let point = observed.observed_bounds("access-mic", 2).unwrap().center();
            ensure!(
                point.y > px(90.) && point.y < win.viewport_size().height,
                "device row is not visible at {point:?}"
            );
            super::super::render_test::click(point.x.into(), point.y.into(), win, cx);
            ensure!(
                root.read(cx).guide.observed_pane == Some("ms-settings:privacy-microphone"),
                "inactive device action at {point:?}"
            );
            root.update(cx, |app, cx| {
                app.guide.finish_probe(
                    original.clone(),
                    Some(Probe {
                        mic: true,
                        mic_signal: true,
                        system: true,
                        system_signal: false,
                    }),
                );
                cx.notify();
            });
            win.draw(cx).clear(cx);
            root.update(cx, |app, cx| app.choose_microphone("test-device", cx));
            ensure!(
                root.read(cx).mic_id() == "test-device" && root.read(cx).guide.mic == Signal::Idle
            );
            ensure!(
                !root
                    .read(cx)
                    .profile
                    .path()
                    .join("setupGuide.json")
                    .exists()
            );
            root.update(cx, |app, cx| app.choose_microphone(&original, cx));
            root.update(cx, |app, cx| app.open_settings(Tab::Voice, cx));
            win.draw(cx).clear(cx);
            root.update(cx, |app, cx| app.choose_microphone("draft-device", cx));
            ensure!(
                root.read(cx).voice_mic_id() == "draft-device"
                    && root.read(cx).mic_id() == original
                    && root.read(cx).provider_dirty(cx),
                "Voice changed the saved microphone before Apply"
            );
            root.update(cx, |app, cx| app.choose_microphone(&original, cx));
        }
    }
    Ok(())
}
