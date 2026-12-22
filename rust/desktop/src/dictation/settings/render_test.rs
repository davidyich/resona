//! Only simulated GPUI events. No system registrations or keyboard hook.
use super::{Bindings, Editing};
use crate::{
    Language, Page, Palette, Resona,
    compact::render_test::{click, hidden},
    settings::Tab,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{App, Context, Div, Entity, KeyDownEvent, Keystroke, Window, prelude::*, px};

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    let group = if app.profile.library.settings()["meetingsEnabled"] == true {
        app.dictation_settings(cx)
    } else {
        app.dictation_bindings(cx)
    };
    group.w(app.main_width() - px(50.))
}

fn press(
    root: &Entity<Resona>,
    key: &'static str,
    held: bool,
    win: &mut Window,
    cx: &mut App,
) -> bool {
    let event = KeyDownEvent {
        keystroke: Keystroke::parse(key).unwrap(),
        is_held: held,
        prefer_character_input: false,
    };
    root.update(cx, |app, cx| app.dictation_key(&event, win, cx))
}

#[test]
#[ignore = "hidden GPUI host, synthetic key events only, listener disabled"]
fn hidden_shortcut_fields() -> Result<()> {
    hidden(render, exercise)
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| {
        app.page = Page::Settings;
        app.settings_tab = Tab::System;
        app.save_setting(
            serde_json::json!({"listen":false,"meetingKeys":{"start":"Control+Alt+Shift+F11"}}),
            cx,
        );
    });
    for (lang, dark, glass) in [
        (Language::En, false, true),
        (Language::Ru, true, false),
        (Language::En, true, true),
        (Language::Ru, false, false),
    ] {
        for width in [720., 480., 380.] {
            root.update(cx, |app, cx| {
                app.lang = lang;
                let p = Palette::new(dark);
                app.palette = if glass { p.with_glass() } else { p };
                app.profile.size.width = px(width);
                cx.notify();
            });
            win.refresh();
            win.draw(cx).clear(cx);
            let app = root.read(cx);
            for (name, i) in [
                ("listen-switch", 1),
                ("start-keys", 0),
                ("start-keys", 1),
                ("pause-keys", 0),
                ("stop-keys", 0),
            ] {
                let b = app.appearance.observed_bounds(name, i).context(name)?;
                ensure!(
                    b.size.height == px(34.) && b.right() <= px(width - 50.),
                    "{width} {name} {b:?}"
                );
            }
            ensure!(app.appearance.observed_bounds("hold-keys", 0).is_none());
        }
    }
    let activate = |name, win: &mut Window, cx: &mut App| {
        let b = root
            .read(cx)
            .appearance
            .observed_bounds(name, 0)
            .unwrap()
            .center();
        click(b.x.into(), b.y.into(), win, cx);
    };
    activate("start-keys", win, cx);
    ensure!(root.read(cx).dictation.editing == Some(Editing::Meeting(0)));
    ensure!(press(root, "ctrl-f2", true, win, cx));
    ensure!(root.read(cx).dictation.editing.is_some());
    ensure!(press(root, "ctrl-f2", false, win, cx));
    let settings = root.read(cx).profile.library.settings();
    ensure!(Bindings::read(settings).meeting[0] == "Control+Alt+Shift+F11");
    ensure!(root.read(cx).displayed_bindings().meeting[0] == "Control+F2");
    ensure!(settings["listen"] == false && !root.read(cx).shortcut_ready());
    win.refresh();
    win.draw(cx).clear(cx);
    activate("pause-keys", win, cx);
    ensure!(press(root, "ctrl-f2", false, win, cx));
    root.update(cx, |app, cx| {
        assert!(app.provider_dirty(cx));
        app.save_provider(cx);
        assert!(app.error.take().is_some());
        assert!(app.provider_dirty(cx));
        assert_eq!(
            Bindings::read(app.profile.library.settings()).meeting[0],
            "Control+Alt+Shift+F11"
        );
        assert_eq!(
            Bindings::read(app.profile.library.settings()).meeting[1],
            ""
        );
    });
    win.refresh();
    win.draw(cx).clear(cx);
    activate("pause-keys", win, cx);
    ensure!(press(root, "delete", false, win, cx));
    root.update(cx, |app, cx| {
        app.save_provider(cx);
        assert!(!app.provider_dirty(cx));
        assert!(app.error.is_none());
        let keys = Bindings::read(app.profile.library.settings());
        assert_eq!(keys.meeting[0], "Control+F2");
        assert_eq!(keys.meeting[1], "");
    });
    win.refresh();
    win.draw(cx).clear(cx);
    activate("start-keys", win, cx);
    ensure!(press(root, "ctrl-f6", false, win, cx));
    activate("pause-keys", win, cx);
    root.update(cx, |app, cx| {
        app.fixture_cleanup("openai", true, cx);
        app.stage_voice_mic("unsaved-device", cx);
        assert!(app.dictation.editing.is_some());
        assert!(app.voice_dirty() && app.cleanup_dirty(cx));
        app.discard_voice_changes(cx);
        assert!(app.dictation.editing.is_none());
        assert!(!app.voice_dirty() && !app.cleanup_dirty(cx));
        assert_eq!(app.displayed_bindings().meeting[0], "Control+F2");
        assert_ne!(app.voice_mic_id(), "unsaved-device");
    });
    root.update(cx, |app, cx| {
        app.save_setting(
            serde_json::json!({"meetingsEnabled":false,"voiceNotesEnabled":true}),
            cx,
        );
    });
    win.refresh();
    win.draw(cx).clear(cx);
    for name in ["hold-keys", "free-keys"] {
        let field = root
            .read(cx)
            .appearance
            .observed_bounds(name, 0)
            .context(name)?;
        ensure!(field.size.height == px(34.) && field.size.width >= px(118.));
    }
    activate("hold-keys", win, cx);
    ensure!(root.read(cx).dictation.editing == Some(Editing::Hold));
    ensure!(!press(root, "tab", false, win, cx));
    ensure!(root.read(cx).dictation.editing.is_none());
    activate("free-keys", win, cx);
    ensure!(root.read(cx).dictation.editing == Some(Editing::HandsFree));
    click(3., 3., win, cx);
    ensure!(root.read(cx).dictation.editing.is_none());
    ensure!(root.read(cx).profile.library.settings()["listen"] == false);
    Ok(())
}
