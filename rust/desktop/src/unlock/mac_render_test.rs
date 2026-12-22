//! Drive the real welcome view in GPUI's in-memory window, with a new profile per case.
use super::{FirstFrame, Goal, Language, Launch, Palette, Profile, Resona, Unlock};
use crate::{Phase, setup::render_test::keys};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, TestAppContext, WindowAppearance, px, size};

#[gpui::test]
fn mac_first_run(cx: &mut TestAppContext) {
    assert!(!cfg!(feature = "installed"));
    cx.update(crate::editor::init);
    for (locale, goal) in [
        ("ru-RU", None),
        ("de-DE", None),
        ("ru-RU", Some(Goal::Dictation)),
        ("en-US", Some(Goal::Combined)),
    ] {
        check_first_run(cx, locale, goal).unwrap();
    }
}

fn check_first_run(cx: &mut TestAppContext, locale: &str, goal: Option<Goal>) -> Result<()> {
    let profile = tempfile::tempdir()?;
    let path = profile.path();
    let args = [
        format!("--user-data-dir={}", path.display()),
        format!("--lang={locale}"),
        "--size=560x410".into(),
    ];
    let first = if locale == "ru-RU" {
        Language::Ru
    } else {
        Language::En
    };
    let selected = if first == Language::Ru {
        Language::En
    } else {
        Language::Ru
    };
    let mut launch = Launch::parse(args.clone())?;
    ensure!(launch.first_frame()? == FirstFrame::Welcome);
    let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
        Unlock::new(launch, Ok(FirstFrame::Welcome), win, cx)
    });
    let window: AnyWindowHandle = handle.into();
    cx.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            win.draw(cx).clear(cx);
            let root = win.root::<Unlock>().flatten().context("missing welcome")?;
            let view = root.read(cx);
            ensure!(view.welcome && !view.busy && !view.recover && view.lang == first);
            let dark = matches!(
                win.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            );
            ensure!(view.palette.setup == Palette::new(dark).setup);
            ensure!(!view.palette.glass);
            ensure!(Launch::parse(args.clone())?.first_frame().is_err());

            keys(win, cx, &["tab"])?;
            let trigger = win
                .focused(cx)
                .context("language trigger did not gain focus")?;
            keys(win, cx, &["enter"])?;
            ensure!(
                root.read(cx).languages,
                "Tab did not reach the language picker"
            );
            keys(
                win,
                cx,
                &[if first == Language::Ru { "end" } else { "home" }, "escape"],
            )?;
            ensure!(
                !root.read(cx).languages && root.read(cx).lang == first && trigger.is_focused(win)
            );
            keys(
                win,
                cx,
                &[
                    "space",
                    if first == Language::Ru { "end" } else { "home" },
                    "enter",
                ],
            )?;
            ensure!(
                root.read(cx).lang == selected
                    && !root.read(cx).languages
                    && trigger.is_focused(win)
            );
            ensure!(!path.join("vault").exists() && !path.join("installation.json").exists());

            keys(
                win,
                cx,
                &match goal {
                    Some(Goal::Dictation) => vec!["tab", "enter"],
                    Some(Goal::Combined) => vec!["tab", "tab", "space"],
                    None => vec!["tab", "tab", "tab", "enter"],
                    _ => unreachable!(),
                },
            )?;
            ensure!(root.read(cx).busy, "keyboard choice did not start opening");
            Ok(())
        })
    })??;
    cx.run_until_parked();
    cx.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            let root = win
                .root::<Resona>()
                .flatten()
                .context("did not open the library")?;
            let app = root.read(cx);
            ensure!(app.phase == goal.map_or(Phase::Library, Phase::Guide));
            ensure!(app.lang == selected && app.profile.library.entries().is_empty());
            let prefs = app.profile.library.settings();
            ensure!(prefs["theme"] == "system" && prefs["glass"] == false);
            ensure!(prefs["accent"] == "green" && prefs["autoTranscribe"] == false);
            ensure!(prefs["meetingsEnabled"] == (goal != Some(Goal::Dictation)));
            ensure!(prefs["voiceNotesEnabled"] == prefs["meetingsEnabled"]);
            if goal == Some(Goal::Dictation) {
                for field in [
                    "showVocabulary",
                    "showCalendar",
                    "showTasks",
                    "showObjects",
                    "assistantEnabled",
                    "cliEnabled",
                ] {
                    ensure!(
                        prefs[field] == false,
                        "enabled dictation-only field {field}"
                    );
                }
            }
            win.remove_window();
            Ok(())
        })
    })??;
    cx.run_until_parked();
    let mut restart = Launch::parse(args.clone())?;
    ensure!(restart.first_frame()? == FirstFrame::Library);
    let mut reopened = Profile::open(restart, None)?;
    ensure!(reopened.lang == selected && reopened.library.entries().is_empty());
    ensure!(path.join("setupGuide.json").exists() == goal.is_some());
    if goal.is_none() {
        reopened
            .library
            .update_settings(serde_json::json!({"accent":"blue"}))?;
        drop(reopened);
        let mut reopened = Profile::load_with_args(args)?;
        reopened.start_setup(None, selected)?;
        ensure!(reopened.library.settings()["accent"] == "blue");
    }
    Ok(())
}

#[test]
fn mac_welcome_first_frame_has_blueprint() -> Result<()> {
    use gpui::{AppContext, HeadlessAppContext, NoopTextSystem};
    use std::sync::Arc;

    ensure!(!cfg!(feature = "installed"));
    let profile = tempfile::tempdir()?;
    let mut launch = Launch::parse([format!("--user-data-dir={}", profile.path().display())])?;
    let first = launch.first_frame()?;
    ensure!(first == FirstFrame::Welcome);
    // Launch a Metal renderer against an in-memory GPUI window. The icon is a
    // synchronous image, so sample before the event loop or a second frame.
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(NoopTextSystem),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let window: AnyWindowHandle = cx
        .open_window(size(px(560.), px(410.)), |win, cx| {
            cx.new(|cx| Unlock::new(launch, Ok(first), win, cx))
        })?
        .into();
    let scale = cx.update_window(window, |_, win, _| win.scale_factor())?;
    let frame = cx.capture_screenshot(window)?;
    let x = (85. * scale) as u32;
    let width = (29. * scale) as u32;
    let height = (52. * scale) as u32;
    let green = image::imageops::crop_imm(&frame, x, 0, width, height)
        .to_image()
        .pixels()
        .filter(|pixel| {
            let [r, g, b, a] = pixel.0;
            a > 128 && g.saturating_sub(r) > 40 && g.saturating_sub(b) > 12
        })
        .count();
    ensure!(
        green > (40. * scale * scale) as usize,
        "missing green Test icon on the first frame"
    );
    ensure!(
        !profile.path().join("vault").exists()
            && !profile.path().join("installation.json").exists()
    );
    Ok(())
}

#[gpui::test]
fn mac_locked_copy_actions(cx: &mut TestAppContext) {
    ensure_locked_copy_actions(cx).unwrap();
}

fn ensure_locked_copy_actions(cx: &mut TestAppContext) -> Result<()> {
    use gpui::Focusable;
    assert!(!cfg!(feature = "installed"));
    cx.update(crate::editor::init);
    for (locale, error) in [
        ("ru-RU", "Пароль не подходит к этой библиотеке."),
        ("en-US", "This password does not match the library."),
    ] {
        let profile = tempfile::tempdir()?;
        let launch = Launch::parse([
            format!("--user-data-dir={}", profile.path().display()),
            format!("--lang={locale}"),
        ])?;
        let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut view = Unlock::new(launch, Err(resona_library::Error::Locked.into()), win, cx);
            view.previous_library = Some(profile.path().join("previous"));
            view.form(true, win, cx);
            view
        });
        let window: AnyWindowHandle = handle.into();
        cx.update(|cx| {
            window.update(cx, |_, win, cx| -> Result<()> {
                win.draw(cx).clear(cx);
                let root = win
                    .root::<Unlock>()
                    .flatten()
                    .context("missing unlock view")?;
                let ready = root.read(cx).checked_recovery_actions(win)?;
                for message in [error.to_owned(), error.repeat(12)] {
                    root.update(cx, |view, cx| {
                        view.error = Some(message);
                        cx.notify();
                    });
                    win.draw(cx).clear(cx);
                    let row = root.read(cx).checked_recovery_actions(win)?;
                    for (button, original) in row.into_iter().zip(ready) {
                        ensure!(button.left() == original.left() && button.size == original.size);
                    }
                }
                let field = root
                    .read(cx)
                    .password
                    .clone()
                    .context("missing password field")?;
                ensure!(field.focus_handle(cx).is_focused(win));
                keys(win, cx, &["tab"])?;
                let previous = win
                    .focused(cx)
                    .context("previous library action did not gain focus")?;
                keys(win, cx, &["tab"])?;
                let first_after_actions =
                    win.focused(cx).context("no focus after disabled Unlock")?;
                keys(win, cx, &["shift-tab"])?;
                ensure!(previous.is_focused(win));
                field.update(cx, |editor, cx| editor.set_value("synthetic".into(), cx));
                win.draw(cx).clear(cx);
                field.focus_handle(cx).focus(win, cx);
                keys(win, cx, &["tab"])?;
                let submit = win.focused(cx).context("Unlock did not gain focus")?;
                ensure!(
                    !previous.is_focused(win)
                        && !first_after_actions.is_focused(win)
                        && !field.focus_handle(cx).is_focused(win)
                );
                keys(win, cx, &["tab"])?;
                ensure!(previous.is_focused(win) && !submit.is_focused(win));
                keys(win, cx, &["shift-tab", "shift-tab"])?;
                ensure!(field.focus_handle(cx).is_focused(win));
                keys(win, cx, &["escape"])?;
                Ok(())
            })
        })??;
        cx.update(|cx| {
            window.update(cx, |_, win, cx| -> Result<()> {
                win.draw(cx).clear(cx);
                let root = win
                    .root::<Unlock>()
                    .flatten()
                    .context("missing unlock view")?;
                ensure!(
                    root.read(cx).password.is_none()
                        && root.read(cx).password_button.is_focused(win)
                );
                let view = root.read(cx);
                let bounds = |i| {
                    view.appearance
                        .observed_bounds("unlock-form", i)
                        .context("unlock action")
                };
                let (back, retry, password) = (bounds(0)?, bounds(1)?, bounds(2)?);
                ensure!(
                    back.top() == retry.top()
                        && retry.top() == password.top()
                        && back.right() + px(8.) <= retry.left() + px(1.)
                        && retry.right() + px(8.) <= password.left() + px(1.)
                        && password.right() <= win.viewport_size().width - px(80.),
                    "{locale} {back:?} {retry:?} {password:?}"
                );
                keys(win, cx, &["enter"])?;
                let field = root
                    .read(cx)
                    .password
                    .clone()
                    .context("Enter did not reopen password entry")?;
                ensure!(
                    field.focus_handle(cx).is_focused(win) && field.read(cx).value().is_empty()
                );
                root.update(cx, |view, cx| {
                    view.previous_library = None;
                    cx.notify();
                });
                win.draw(cx).clear(cx);
                let view = root.read(cx);
                ensure!(
                    view.appearance
                        .observed_bounds("unlock-alternatives", 0)
                        .is_some()
                        && view
                            .appearance
                            .observed_bounds("unlock-alternatives", 1)
                            .is_none(),
                    "a fresh locked library should only offer device-key retry"
                );
                win.remove_window();
                Ok(())
            })
        })??;
        cx.run_until_parked();
        ensure!(!profile.path().join("vault").exists());
    }
    Ok(())
}
