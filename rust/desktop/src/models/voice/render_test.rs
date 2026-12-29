use super::{Change, Menu, checked_languages};
use crate::{Language, Palette, Resona, settings::Tab};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Context, Div, Entity, KeyUpEvent, Keystroke, PlatformInput, ScrollDelta, ScrollEvent,
    ScrollHandle, Window, div, point, prelude::*, px,
};
use resona_audio::{Kind, speech::ModelId};
use serde_json::json;

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    let width = app.main_width() - crate::settings::inset(app.main_width()) * 2.;
    div().size_full().child(
        div()
            .id("test-voice")
            .w(width)
            .h_full()
            .pl(px(12.))
            .pr(px(22.))
            .overflow_y_scroll()
            .child(app.voice(cx)),
    )
}

fn check_layout(app: &Resona) -> Result<()> {
    let right = app.main_width() - crate::settings::inset(app.main_width()) * 2. - px(22.);
    for (name, i) in [
        ("voice-mic", 0),
        ("voice-language", 0),
        ("voice-dictation", 0),
        ("voice-meeting", 0),
        ("voice-insertion", 0),
        ("voice-cloud", 0),
        ("voice-key", 0),
        ("voice-key", 1),
        ("voice-auto", 1),
        ("voice-reminder", 0),
        ("tinyasr-actions", 0),
        ("tinyasr-actions", 2),
        ("silero-actions", 0),
        ("silero-actions", 1),
        ("silero-actions", 2),
        ("sortformer-actions", 0),
        ("sortformer-actions", 1),
        ("sortformer-actions", 2),
    ] {
        let b = app.appearance.observed_bounds(name, i).context(name)?;
        ensure!(
            b.size.height == px(34.) && b.right() <= right + px(1.) && b.left() >= px(11.),
            "{name} {i} {:?} expected right <= {right:?}",
            b
        );
        if i > 0 {
            let prev = app.appearance.observed_bounds(name, i - 1).context(name)?;
            ensure!(
                prev.bottom() <= b.top() || prev.right() <= b.left(),
                "{name} {prev:?} {b:?}"
            );
        }
    }
    Ok(())
}

fn press(key: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
    let keystroke = Keystroke::parse(key)?;
    ensure!(win.dispatch_keystroke(keystroke.clone(), cx), "{key}");
    win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    redraw(win, cx);
    Ok(())
}

fn redraw(win: &mut Window, cx: &mut App) {
    win.refresh();
    win.draw(cx).clear(cx);
}

fn check_visible_option(scroll: &ScrollHandle, index: usize) -> Result<()> {
    let viewport = scroll.bounds();
    let mut option = scroll.bounds_for_item(index).context("missing option")?;
    option.origin += scroll.offset();
    ensure!(
        option.top() >= viewport.top() - px(1.) && option.bottom() <= viewport.bottom() + px(1.),
        "option {index} is clipped: {option:?} in {viewport:?}"
    );
    Ok(())
}

fn check_language_summaries(app: &Resona, win: &mut Window) -> Result<()> {
    let languages = super::controls::speech_languages(app.lang);
    let field = app
        .appearance
        .observed_bounds("voice-language", 0)
        .context("language trigger")?;
    // Both insets, the gap and the chevron in the voice picker.
    let room = field.size.width - px(2. * 11. + 7. + 14.);
    for mask in 1..1 << languages.len() {
        let (codes, labels): (Vec<_>, Vec<_>) = languages
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, entry)| (mask & (1 << i) != 0).then_some(entry))
            .unzip();
        let value = super::controls::language_summary(&codes.join(","), &labels.join(", ").into());
        let mut run = gpui::TextStyle::default().to_run(value.len());
        run.font = gpui::font(crate::style::FONT);
        let line = win
            .text_system()
            .shape_line(value.clone(), px(13.), &[run], None);
        ensure!(
            line.width <= room,
            "{value}: {:?} exceeds {room:?}",
            line.width
        );
    }
    Ok(())
}

fn center_picker(
    root: &Entity<Resona>,
    name: &'static str,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let viewport = win.viewport_size();
    let center = root
        .read(cx)
        .appearance
        .observed_bounds(name, 0)
        .context(name)?
        .center();
    let offset = center.y - viewport.height / 2.;
    if offset.abs() > px(1.) {
        win.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: point(center.x, viewport.height / 2.),
                delta: ScrollDelta::Pixels(point(px(0.), -offset)),
                ..Default::default()
            }),
            cx,
        );
        redraw(win, cx);
    }
    Ok(())
}

fn check_speech_picker(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    center_picker(root, "voice-language", win, cx)?;
    let app = root.read(cx);
    check_language_summaries(app, win)?;
    let trigger = app.models.panel.menu_trigger(Menu::Language, cx).clone();
    let saved = app.profile.library.settings()["language"].clone();
    ensure!(checked_languages(&app.voice_values()) == "ru,en,uk");
    trigger.focus(win, cx);
    redraw(win, cx);
    press("down", win, cx)?;
    let scroll = &root.read(cx).models.panel.menu_cursor.scroll;
    ensure!(scroll.bounds().size.width <= px(232.));
    for i in 0..=super::LANGUAGES.len() {
        let row = scroll.bounds_for_item(i).context("speech language row")?;
        ensure!(row.size.height == px(34.), "language {i} wrapped: {row:?}");
    }
    press("home", win, cx)?;
    for (key, expected) in [
        ("space", "en,uk"),
        ("enter", "ru,en,uk"),
        ("down", "ru,en,uk"),
        ("space", "ru,uk"),
        ("down", "ru,uk"),
        ("enter", "ru"),
        ("home", "ru"),
        ("space", "ru"),
    ] {
        press(key, win, cx)?;
        let app = root.read(cx);
        ensure!(app.models.panel.menu == Some(Menu::Language));
        let cursor = &app.models.panel.menu_cursor;
        check_visible_option(&cursor.scroll, cursor.index)?;
        ensure!(checked_languages(&app.voice_values()) == expected);
        ensure!(app.profile.library.settings()["language"] == saved);
    }
    let scroll = root.read(cx).models.panel.menu_cursor.scroll.clone();
    check_visible_option(&scroll, 1)?;
    let english = scroll
        .bounds_for_item(1)
        .context("English option")?
        .center()
        + scroll.offset();
    crate::compact::render_test::click(english.x.into(), english.y.into(), win, cx);
    let app = root.read(cx);
    ensure!(app.models.panel.menu == Some(Menu::Language));
    ensure!(checked_languages(&app.voice_values()) == "ru,en");
    press("escape", win, cx)?;
    let app = root.read(cx);
    ensure!(app.models.panel.menu.is_none() && trigger.is_focused(win));
    ensure!(app.voice_value("language") == "ru,en");
    ensure!(app.profile.library.settings()["language"] == saved);
    press("down", win, cx)?;
    press("end", win, cx)?;
    let cursor = &root.read(cx).models.panel.menu_cursor;
    ensure!(cursor.index == super::LANGUAGES.len());
    check_visible_option(&cursor.scroll, cursor.index)?;
    ensure!(cursor.scroll.max_offset().x <= px(1.));
    let bounds = cursor.scroll.bounds();
    let size = win.viewport_size();
    ensure!(bounds.left() >= px(11.) && bounds.right() <= size.width - px(11.));
    ensure!(bounds.top() >= px(11.) && bounds.bottom() <= size.height - px(11.));
    win.dispatch_keystroke(Keystroke::parse("tab")?, cx);
    redraw(win, cx);
    let app = root.read(cx);
    ensure!(app.models.panel.menu.is_none());
    ensure!(app.voice_value("language") == "ru,en");
    ensure!(super::model_choices(&app.voice_values(), Kind::Dictation).contains(&ModelId::Tinyasr));
    Ok(())
}

fn check_meeting_picker(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    center_picker(root, "voice-meeting", win, cx)?;
    let get_trigger_bounds = |cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds("voice-meeting", 0)
            .context("meeting trigger")
    };
    let viewport = win.viewport_size();
    let trigger_bounds = get_trigger_bounds(cx)?;
    let app = root.read(cx);
    let trigger = app.models.panel.menu_trigger(Menu::Meeting, cx).clone();
    trigger.focus(win, cx);
    redraw(win, cx);
    let choices = super::model_choices(&root.read(cx).voice_values(), Kind::Meeting);
    let selected = choices
        .iter()
        .position(|&id| id == ModelId::Gigaam4)
        .context("GigaAM v4 option")?;
    let download = choices
        .iter()
        .position(|&id| id == ModelId::WhisperSmall)
        .context("Whisper Small option")?;

    press("down", win, cx)?;
    let app = root.read(cx);
    let state = app
        .models
        .panel
        .menu
        .as_ref()
        .context("arrow did not open list")?;
    let scroll = app.models.panel.menu_cursor.scroll.clone();
    ensure!(*state == Menu::Meeting && app.models.panel.menu_cursor.index == selected);
    ensure!(app.voice_value("meeting") == "gigaam4" && app.models.panel.confirm.is_none());
    ensure!(
        get_trigger_bounds(cx)? == trigger_bounds,
        "opening list moved trigger"
    );
    let panel = scroll.bounds();
    ensure!(panel.left() >= px(11.) && panel.right() <= viewport.width - px(11.));
    ensure!(panel.top() >= px(11.) && panel.bottom() <= viewport.height - px(11.));
    let gap = if panel.top() > trigger_bounds.bottom() {
        panel.top() - trigger_bounds.bottom()
    } else {
        trigger_bounds.top() - panel.bottom()
    };
    ensure!((gap - px(5.)).abs() <= px(1.), "picker gap: {gap:?}");
    ensure!(
        scroll.max_offset().y > px(0.),
        "meeting list must overflow in the narrow host: {panel:?} {trigger_bounds:?} {viewport:?} last {:?}",
        scroll.bounds_for_item(choices.len())
    );
    let (track, _) = app
        .models
        .panel
        .menu_cursor
        .indicator
        .painted_geometry()
        .context("missing model scrollbar")?;
    ensure!(track.right() == panel.right());
    check_visible_option(&scroll, selected)?;

    press("end", win, cx)?;
    ensure!(root.read(cx).models.panel.menu_cursor.index == choices.len());
    ensure!(scroll.offset().y < px(0.));
    check_visible_option(&scroll, choices.len())?;
    press("home", win, cx)?;
    ensure!(root.read(cx).models.panel.menu_cursor.index == 0);
    check_visible_option(&scroll, 0)?;
    press("escape", win, cx)?;
    ensure!(root.read(cx).models.panel.menu.is_none() && trigger.is_focused(win));
    ensure!(root.read(cx).voice_value("meeting") == "gigaam4");

    press("up", win, cx)?;
    press("home", win, cx)?;
    for _ in 0..download {
        press("down", win, cx)?;
    }
    press("enter", win, cx)?;
    let app = root.read(cx);
    ensure!(app.models.panel.menu.is_none() && trigger.is_focused(win));
    ensure!(matches!(
        app.models.panel.confirm,
        Some(Change::Download(Kind::Meeting, ModelId::WhisperSmall))
    ));
    ensure!(app.voice_value("meeting") == "gigaam4" && app.models.loading.is_empty());
    press("escape", win, cx)?;
    ensure!(root.read(cx).models.panel.confirm.is_none() && trigger.is_focused(win));

    press("down", win, cx)?;
    press("end", win, cx)?;
    press("space", win, cx)?;
    let app = root.read(cx);
    ensure!(app.models.panel.menu.is_none() && trigger.is_focused(win));
    ensure!(app.voice_value("meeting") == "openai");
    ensure!(app.profile.library.settings()["meeting"] == "gigaam4");
    Ok(())
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| {
        app.open_settings(Tab::Voice, cx);
        app.models.fixture_installed(ModelId::Gigaam4);
        app.models.fixture_installed(ModelId::Parakeet);
        app.models.fixture_installed(ModelId::Tinyasr);
        app.models.fixture_installed(ModelId::Silero);
        app.models.fixture_installed(ModelId::Sortformer);
        app.models.panel.probe = Some((ModelId::Gigaam4, Default::default()));
        for dictation in [false, true] {
            if dictation {
                app.capture_dictation(None, true, cx);
            } else {
                app.tray_record(false, cx);
            }
            assert!(!app.busy());
            assert_eq!(
                app.error.take().as_deref(),
                Some("Wait for the sound check to finish.")
            );
        }
        app.models.panel.probe = None;
        // Upgrade from the previous Test with a single Telegram language.
        app.save_setting(json!({"dictation":"tinyasr","tinyasrLanguages":"ru","language":"auto","meeting":"gigaam4","dictationChosen":true}),cx);
        assert_eq!(checked_languages(&app.voice_values()), "ru");
        app.voice_choose(Menu::Language, "en", cx);
        let pair = app.voice_values();
        assert_eq!(checked_languages(&pair), "ru,en");
        assert_eq!(pair["dictation"], "tinyasr");
        assert_eq!(pair["tinyasrLanguages"], "inherit");
        assert!(app.voice_patch(cx).is_ok() && app.models.panel.confirm.is_none());
        app.discard_voice_changes(cx);
        assert_eq!(checked_languages(&app.voice_values()), "ru");
        app.save_setting(
            json!({"meeting":"gigaam4","dictation":"parakeet","tinyasrLanguages":"inherit","keys":{"test-only":"keep"}}),
            cx,
        );
        app.voice_choose(Menu::Language, "zh", cx);
        assert_eq!(app.voice_value("meeting"), "whisperTurbo");
        assert_eq!(app.voice_value("dictation"), "cohereNano");
        assert!(app.models.loading.is_empty() && app.voice_patch(cx).is_err());
        app.discard_voice_changes(cx);
    });
    redraw(win, cx);
    ensure!(
        root.read(cx)
            .appearance
            .observed_bounds("voice-language", 0)
            .is_some()
    );
    for (lang, dark) in Language::ALL
        .into_iter()
        .flat_map(|lang| [(lang, false), (lang, true)])
    {
        root.update(cx, |app, cx| {
            app.save_setting(json!({"dictation":"parakeet","language":"auto"}), cx);
            app.lang = lang;
            let palette = Palette::new(dark);
            app.palette = if lang == Language::En {
                palette.with_glass()
            } else {
                palette
            };
            app.refresh_provider(cx);
            app.stage_voice_mic("fixture-microphone", cx);
            app.set_voice_model(ModelId::Gigaam4, Kind::Meeting, cx);
            let prefs = app.voice_values();
            assert_eq!(checked_languages(&prefs), "auto");
            let default_models = super::model_choices(&prefs, Kind::Dictation);
            assert_eq!(
                default_models.contains(&ModelId::Tinyasr),
                matches!(lang, Language::Ru | Language::En)
            );
            if !default_models.contains(&ModelId::Tinyasr) {
                for code in ["ru", "en", "uk"] {
                    app.voice_choose(Menu::Language, code, cx);
                }
            }
            app.profile.size.width = px(380.);
            cx.notify();
        });
        redraw(win, cx);
        center_picker(root, "voice-dictation", win, cx)?;
        let trigger = root
            .read(cx)
            .models
            .panel
            .menu_trigger(Menu::Dictation, cx)
            .clone();
        trigger.focus(win, cx);
        redraw(win, cx);
        let index = super::model_choices(&root.read(cx).voice_values(), Kind::Dictation)
            .iter()
            .position(|&id| id == ModelId::Tinyasr)
            .context("TinyASR option")?;
        press("down", win, cx)?;
        press("home", win, cx)?;
        for _ in 0..index {
            press("down", win, cx)?;
        }
        let app = root.read(cx);
        let cursor = &app.models.panel.menu_cursor;
        ensure!(cursor.index == index);
        check_visible_option(&cursor.scroll, cursor.index)?;
        press("enter", win, cx)?;
        ensure!(root.read(cx).voice_value("dictation") == "tinyasr");
        check_speech_picker(root, win, cx)?;
        check_meeting_picker(root, win, cx)?;
        root.update(cx, |app, cx| {
            app.voice_choose(Menu::Cloud, "gpt-transcribe", cx);
            app.voice_choose(Menu::Reminder, "10", cx);
            app.voice_choose(Menu::Insertion, "animated", cx);
            app.refresh_voice(cx);
        });
        for width in [720., 565., 480., 380.] {
            root.update(cx, |app, cx| {
                app.profile.size.width = px(width);
                app.models.panel.menu = None;
                cx.notify();
            });
            redraw(win, cx);
            check_layout(root.read(cx))?;
        }
        ensure!(root.read(cx).voice_dirty());
        ensure!(root.read(cx).profile.library.settings()["meeting"] == "gigaam4");
        root.update(cx, |app, cx| {
            app.provider
                .as_mut()
                .unwrap()
                .fixture_key("openai", "mock-token", cx);
            app.save_provider(cx);
            assert!(!app.voice_dirty());
            assert!(app.error.is_none(), "{:?}", app.error);
        });
        let prefs = root.read(cx).profile.library.settings();
        ensure!(prefs["micId"] == "fixture-microphone");
        ensure!(prefs["dictation"] == "tinyasr" && prefs["dictationChosen"] == true);
        ensure!(prefs["language"] == "ru,en");
        ensure!(
            prefs["meeting"] == "openai"
                && prefs["meetingChosen"] == true
                && prefs["cloudModel"] == "gpt-transcribe"
        );
        ensure!(prefs["quietMinutes"] == 10 && prefs["dictationInsertion"] == "animated");
        root.update(cx, |app, cx| {
            assert_eq!(
                app.profile.library.settings()["keys"]["openai"],
                "mock-token"
            );
            app.provider.as_mut().unwrap().fixture_key("openai", "", cx);
            assert!(app.voice_patch(cx).is_err());
            app.voice_choose(Menu::Meeting, "gigaam4", cx);
            app.stage_voice_mic("", cx);
            app.save_provider(cx);
            assert!(!app.voice_dirty());
            assert!(app.provider_key("openai", cx).is_empty());
            assert!(app.models.loading.is_empty() && app.models.panel.probe.is_none());
            assert_eq!(app.profile.library.settings()["keys"]["test-only"], "keep");
            app.voice_choose(Menu::Language, "zh", cx);
            assert!(matches!(
                app.models.panel.confirm,
                Some(Change::Download(Kind::Dictation, ModelId::WhisperTurbo))
            ));
            assert!(app.voice_patch(cx).is_err() && app.models.loading.is_empty());
            assert_eq!(app.voice_value("language"), "ru,en,zh");
            assert_eq!(app.profile.library.settings()["dictation"], "tinyasr");
            app.voice_choose(Menu::Language, "zh", cx);
            assert_eq!(app.voice_value("dictation"), "tinyasr");
            assert!(!app.voice_dirty());
        });
    }
    Ok(())
}

#[test]
#[ignore = "hidden GPUI host with a missing model and simulated native notification activation"]
fn hidden_missing_dictation_model() -> Result<()> {
    let mut clicked = false;
    crate::compact::render_test::hidden_steps(
        |app, cx| {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(app.settings_tabs(px(480.), cx))
                .child(
                    div()
                        .id("test-voice-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&app.voice_scroll())
                        .child(app.settings(cx)),
                )
        },
        move |owner, win, cx| {
            if win.viewport_size().width > px(490.) {
                return Ok(false);
            }
            if !clicked {
                owner.update(cx, |app, cx| -> Result<()> {
                    app.save_setting(json!({"dictation":"gigaam4","language":"ru"}), cx);
                    ensure!(
                        app.profile
                            .model_store()
                            .resolve(ModelId::Gigaam4)?
                            .is_none()
                    );
                    ensure!(!app.models.missing_dictation_model);
                    app.capture_dictation(None, false, cx);
                    ensure!(!app.busy() && app.models.missing_dictation_model);
                    let notice = app
                        .windows
                        .model_notification()
                        .context("missing model alert")?;
                    ensure!(
                        notice.body == "Choose and download a dictation model in Voice settings."
                    );
                    // Closing a notification or restarting does not acknowledge the problem.
                    app.clear_model_notice();
                    app.models.missing_dictation_model = false;
                    app.open_settings(Tab::System, cx);
                    ensure!(app.models.missing_dictation_model);
                    app.capture_dictation(None, true, cx);
                    (app.windows
                        .model_notification()
                        .context("second gesture")?
                        .activate)();
                    Ok(())
                })?;
                clicked = true;
                redraw(win, cx);
                return Ok(false);
            }
            if owner.read(cx).settings_tab != Tab::Voice {
                return Ok(false);
            }
            redraw(win, cx);
            let app = owner.read(cx);
            ensure!(app.models.panel.menu == Some(Menu::Dictation));
            ensure!(
                app.models
                    .panel
                    .menu_trigger(Menu::Dictation, cx)
                    .is_focused(win)
            );
            ensure!(app.models.loading.is_empty() && !app.voice_dirty());
            let picker = app
                .appearance
                .observed_bounds("voice-dictation", 0)
                .context("picker")?;
            let viewport = app.voice_scroll().bounds();
            if picker.top() < viewport.top() || picker.bottom() > viewport.bottom() {
                return Ok(false);
            }
            let id = ModelId::Gigaam4;
            let spec = id.spec().unwrap();
            std::fs::create_dir_all(app.profile.models())?;
            let file = app.profile.models().join(&spec.filename);
            std::fs::write(&file, b"GGUF")?;
            std::fs::File::options()
                .write(true)
                .open(file)?
                .set_len(spec.bytes)?;
            owner.update(cx, |app, _| app.refresh_models());
            let app = owner.read(cx);
            ensure!(
                !app.models.missing_dictation_model && app.windows.model_notification().is_none()
            );
            ensure!(
                !app.profile
                    .path()
                    .join(crate::models::DICTATION_HINT)
                    .exists()
            );
            Ok(true)
        },
    )
}

#[test]
#[ignore = "uses the hidden GPUI host and in-memory model availability"]
fn hidden_voice_settings() -> Result<()> {
    crate::compact::render_test::hidden_steps(render, |owner, win, cx| {
        // The first Win32 frame may still report the full desktop size.
        if win.viewport_size().height > px(430.) || win.viewport_size().width > px(490.) {
            return Ok(false);
        }
        exercise(owner, win, cx)?;
        Ok(true)
    })
}

#[test]
#[ignore = "hidden GPUI, isolated GigaAM v4 fixture required, all transfer sources local"]
fn hidden_retry_download_and_share_install() -> Result<()> {
    use crate::compact::render_test::{click, hidden_steps};
    use std::{
        fs,
        path::Path,
        sync::{atomic::Ordering, mpsc},
        time::Duration,
    };

    const BOTH: ModelId = ModelId::Gigaam4;
    const OTHER: ModelId = ModelId::Parakeet;
    let model_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.artifacts/models")
        .join(&BOTH.spec().unwrap().filename);
    ensure!(model_path.is_file(), "missing isolated GigaAM v4 fixture");
    let mut resume = None::<mpsc::Sender<()>>;
    let mut installation = None::<mpsc::Sender<()>>;
    let mut stage = 0;
    hidden_steps(render, move |root, win, cx| {
        let ready = root.update(cx, |app, cx| -> Result<bool> {
            if stage == 0 {
                app.profile.library.update_settings(json!({
                    "language":"ru",
                    "dictation": OTHER.as_str(), "dictationChosen":true,
                    "meeting":"whisperSmall", "meetingChosen":true
                }))?;
                app.open_settings(Tab::Voice, cx);
                app.profile.size.width = px(480.);
                app.begin_download(
                    BOTH,
                    Some(Kind::Meeting),
                    |store, id, job| job.save(store, id, b"broken".as_slice()),
                    cx,
                );
                stage = 1;
                return Ok(false);
            }
            if stage < 7 {
                ensure!(app.profile.library.settings()["meeting"] == "whisperSmall");
                ensure!(app.profile.library.settings()["dictation"] == OTHER.as_str());
            }
            match stage {
                1 if app.models.loading.is_empty() => {
                    ensure!(app.error.take().is_some() && !app.voice_dirty());
                    ensure!(fs::read_dir(app.profile.models())?.next().is_none());
                    let source = fs::File::open(&model_path)?;
                    let (tx, rx) = mpsc::channel();
                    installation = Some(tx);
                    app.begin_download(
                        BOTH,
                        Some(Kind::Meeting),
                        move |store, id, job| {
                            rx.recv_timeout(Duration::from_secs(8))?;
                            job.save(store, id, source)
                        },
                        cx,
                    );
                    let (tx, rx) = mpsc::channel();
                    resume = Some(tx);
                    app.begin_download(
                        OTHER,
                        Some(Kind::Dictation),
                        move |store, id, job| {
                            job.publish(0.5, 725_500.);
                            rx.recv_timeout(Duration::from_secs(8))?;
                            job.save(store, id, b"cancelled".as_slice())
                        },
                        cx,
                    );
                    ensure!(app.models.loading.len() == 2);
                    stage = 2;
                }
                2 if app
                    .models
                    .transfer(OTHER)
                    .is_some_and(|t| t.job.percent() == 50) =>
                {
                    stage = 3;
                }
                4 => {
                    let other = &app
                        .models
                        .transfer(OTHER)
                        .context("missing other transfer")?
                        .job;
                    ensure!(other.cancel.load(Ordering::Acquire), "cancel click missed");
                    ensure!(
                        !app.models
                            .transfer(BOTH)
                            .unwrap()
                            .job
                            .cancel
                            .load(Ordering::Acquire)
                    );
                    resume.take().unwrap().send(())?;
                    stage = 5;
                }
                5 if app.models.transfer(OTHER).is_none() => {
                    ensure!(app.error.is_none());
                    ensure!(
                        app.profile.model_store().resolve(OTHER)?.is_none() && !app.voice_dirty()
                    );
                    // Both pickers request the same in-flight model. The other
                    // draft edit must survive installation and the joint save.
                    app.voice_choose(Menu::Dictation, BOTH.as_str(), cx);
                    app.stage_voice_mic("offline-device", cx);
                    ensure!(app.models.panel.confirm.is_none() && app.models.loading.len() == 1);
                    ensure!(app.models.transfer(BOTH).unwrap().choose.len() == 2);
                    installation.take().unwrap().send(())?;
                    stage = 6;
                }
                6 if app.models.loading.is_empty() => {
                    ensure!(app.error.is_none(), "transfer failed: {:?}", app.error);
                    ensure!(app.profile.model_store().resolve(BOTH)?.is_some());
                    ensure!(fs::read_dir(app.profile.models())?.count() == 1);
                    ensure!(app.voice_dirty() && app.voice_mic_id() == "offline-device");
                    ensure!(app.voice_value("meeting") == BOTH.as_str());
                    ensure!(app.voice_value("dictation") == BOTH.as_str());
                    app.save_provider(cx);
                    ensure!(app.error.is_none() && !app.voice_dirty());
                    let saved = app.profile.library.settings();
                    ensure!(
                        saved["dictation"] == BOTH.as_str() && saved["meeting"] == BOTH.as_str()
                    );
                    ensure!(saved["micId"] == "offline-device");
                    // Closing a discarded draft during a successful install
                    // must not change its replacement, even for an installed file.
                    app.begin_download(BOTH, Some(Kind::Meeting), |_, _, _| Ok(()), cx);
                    app.discard_voice_changes(cx);
                    app.voice_choose(Menu::Meeting, "openai", cx);
                    stage = 7;
                }
                7 if app.models.loading.is_empty() => {
                    ensure!(app.voice_value("meeting") == "openai" && app.voice_dirty());
                    ensure!(app.profile.library.settings()["meeting"] == BOTH.as_str());
                    return Ok(true);
                }
                _ => {}
            }
            Ok(false)
        })?;
        win.refresh();
        win.draw(cx).clear(cx);
        if stage == 3 {
            let appearance = &root.read(cx).appearance;
            for row in ["pending-meeting", "pending-dictation"] {
                let fill = appearance.observed_bounds(row, 0).context(row)?;
                let reading = appearance.observed_bounds(row, 1).context(row)?;
                let stop = appearance.observed_bounds(row, 2).context(row)?;
                ensure!(fill.size.height == px(34.) && stop.size.height == px(26.));
                ensure!(reading.right() <= stop.left() && stop.right() < px(480.));
                if row == "pending-dictation" {
                    ensure!(fill.size.width > px(0.) && fill.right() < stop.left());
                }
            }
            let point = appearance
                .observed_bounds("pending-dictation", 2)
                .unwrap()
                .center();
            click(point.x.into(), point.y.into(), win, cx);
            stage = 4;
        }
        Ok(ready)
    })
}
