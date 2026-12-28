use super::{FirstFrame, Goal, Language, Launch, Profile, Resona, Unlock, options};
use crate::{Phase, setup::render_test::click};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, AsyncApp, Bounds, Keystroke, QuitMode, WindowOptions, prelude::*, px};
use serde_json::Value;
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, time::Duration};

#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn native_first_run() -> Result<()> {
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            crate::style::init_fonts(cx);
            crate::editor::init(cx);
            cx.spawn(async move |cx| {
                let outcome = async {
                    for (locale, goal) in [
                        ("RU_ru", None),
                        ("en-US", None),
                        ("ru", Some(Goal::Dictation)),
                        ("en", Some(Goal::Combined)),
                    ] {
                        check_first_run(cx, locale, goal).await?;
                    }
                    encrypted_reinstall(cx).await?;
                    locked_copy(cx).await?;
                    delayed_library(cx).await?;
                    Ok::<_, anyhow::Error>(())
                }
                .await;
                *out.borrow_mut() = Some(outcome);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    result.take().context("missing initial launch result")?
}

// Hold the disk result until the first frame. The main window must stay
// usable and keep the original exclusive claim through both outcomes.
async fn delayed_library(cx: &mut AsyncApp) -> Result<()> {
    for fail in [false, true] {
        let temp = tempfile::tempdir()?;
        let arg = format!("--user-data-dir={}", temp.path().display());
        let mut profile = Profile::load_with_args([arg.clone()])?;
        profile.start_setup(None, Language::En)?;
        let entry = resona_library::Entry::new("note", "Before restart");
        let id = entry.id.clone();
        profile.library.put(entry)?;
        drop(profile);

        let mut request = Launch::parse([arg.clone()])?;
        ensure!(request.first_frame()? == FirstFrame::Library);
        let (release, gate) = async_channel::bounded(1);
        let reader = request.clone();
        let task = cx.background_executor().spawn(async move {
            gate.recv().await?;
            if fail {
                anyhow::bail!("Synthetic read failure");
            }
            Profile::open(reader, None)
        });
        let window: AnyWindowHandle = cx
            .update(|cx| {
                let bounds = Bounds::centered(None, request.bounds, cx);
                cx.open_window(
                    WindowOptions {
                        show: false,
                        focus: false,
                        ..options(bounds)
                    },
                    move |win, cx| {
                        cx.new(|cx| {
                            let mut view = Unlock::new(request, Ok(FirstFrame::Library), win, cx);
                            view.await_open(task, false, win, cx);
                            view
                        })
                    },
                )
            })
            .await?
            .into();
        window.update(cx, |_, win, cx| -> Result<()> {
            win.draw(cx).clear(cx);
            let root = win.root::<Unlock>().flatten().context("missing progress")?;
            let view = root.read(cx);
            ensure!(view.busy && !view.opening && !view.welcome && !view.recover);
            ensure!(Launch::parse([arg])?.first_frame().is_err());
            Ok(())
        })??;
        if fail {
            // Hold the worker independently of the compositor. Waiting must
            // expose a way out without starting a second library writer.
            cx.background_executor()
                .timer(Duration::from_secs(11))
                .await;
            window.update(cx, |_, win, cx| -> Result<()> {
                win.draw(cx).clear(cx);
                let root = win
                    .root::<Unlock>()
                    .flatten()
                    .context("missing slow open")?;
                let view = root.read(cx);
                ensure!(view.progress.slow && view.busy);
                #[cfg(feature = "gpu-probe")]
                if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                    win.render_to_image()?
                        .save(PathBuf::from(output).join("slow-open.png"))?;
                }
                *view.request.copying.lock().unwrap() = Some((7, 42));
                Ok(())
            })??;
            cx.background_executor()
                .timer(Duration::from_millis(650))
                .await;
            window.update(cx, |_, win, cx| -> Result<()> {
                win.draw(cx).clear(cx);
                let root = win.root::<Unlock>().flatten().context("missing progress")?;
                let view = root.read(cx);
                ensure!(!view.progress.slow && view.progress.copying == Some((7, 42)));
                #[cfg(feature = "gpu-probe")]
                if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                    win.render_to_image()?
                        .save(PathBuf::from(output).join("opening-copy.png"))?;
                }
                *view.request.copying.lock().unwrap() = None;
                Ok(())
            })??;
        }
        release.send(()).await?;
        settle(window, cx).await?;
        if fail {
            window.update(cx, |_, win, cx| -> Result<()> {
                let root = win.root::<Unlock>().flatten().context("missing retry")?;
                ensure!(root.read(cx).error.as_deref() == Some("Synthetic read failure"));
                root.update(cx, |view, cx| view.submit(win, cx));
                Ok(())
            })??;
            settle(window, cx).await?;
        }
        window.update(cx, |_, win, cx| -> Result<()> {
            let root = win.root::<Resona>().flatten().context("missing library")?;
            ensure!(root.read(cx).profile.library.get(&id).is_some());
            win.remove_window();
            Ok(())
        })??;
    }
    Ok(())
}

async fn settle(window: AnyWindowHandle, cx: &mut AsyncApp) -> Result<()> {
    for _ in 0..500 {
        if window.update(cx, |_, win, cx| {
            // Hidden windows have no OS presentation loop. Deliver callbacks
            // before drawing, in the same order as GPUI's platform callback.
            #[cfg(feature = "gpu-probe")]
            win.simulate_next_frame(cx);
            win.draw(cx).clear(cx);
            win.root::<Resona>().flatten().is_some()
                || win
                    .root::<Unlock>()
                    .flatten()
                    .is_some_and(|e| !e.read(cx).busy)
        })? {
            return Ok(());
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    anyhow::bail!("library open did not settle")
}

// An imported library still has its source device's master.key. The first
// password field and the way back must both fit the minimum window.
async fn locked_copy(cx: &mut AsyncApp) -> Result<()> {
    use crate::media::recovery::MockKeys;
    use gpui::Focusable;
    use resona_library::{Entry, ImportSource, Library};

    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let profile = temp.path().join("test");
    let arg = format!("--user-data-dir={}", profile.display());
    let mut previous = Profile::load_with_args([arg.clone()])?;
    previous.start_setup(None, Language::Ru)?;
    let note = Entry::new("note", "Previous library only");
    let id = note.id.clone();
    previous.library.put(note)?;
    let mut old = Library::open_writable(&source)?;
    old.put(Entry::new("note", "Old device"))?;
    old.enable_encryption(&MockKeys, None)?;
    let password = old.library_password()?;
    drop(old);
    previous.library.import_library_copy(
        &profile,
        &ImportSource::from_folder(&source)?,
        Some(&password),
    )?;
    drop(previous);
    let mut launch = Launch::parse([arg, "--size=560x410".into()])?;
    let initial = launch.first_frame()?;
    ensure!(initial == FirstFrame::Opening);
    let window: AnyWindowHandle = cx
        .update(|cx| {
            let bounds = Bounds::centered(None, launch.bounds, cx);
            cx.open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..options(bounds)
                },
                move |win, cx| cx.new(|cx| Unlock::new(launch, Ok(initial), win, cx)),
            )
        })
        .await?
        .into();
    // Do not simulate a frame here. An occluded Windows client used to
    // wait indefinitely before even trying the device key.
    for _ in 0..300 {
        if window.update(cx, |_, win, cx| {
            win.root::<Unlock>()
                .flatten()
                .is_some_and(|view| view.read(cx).recover)
        })? {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    ensure!(
        window.update(cx, |_, win, cx| {
            win.root::<Unlock>()
                .flatten()
                .is_some_and(|view| view.read(cx).recover)
        })?,
        "locked library depended on presentation frames"
    );
    let minimum = resize_to_minimum(window, cx).await?;
    for rejected in [false, true] {
        settle(window, cx).await?;
        window.update(cx, |_, win, cx| -> Result<()> {
            win.draw(cx).clear(cx);
            ensure!(
                win.viewport_size() == minimum,
                "unexpected size {:?}",
                win.viewport_size()
            );
            let root = win
                .root::<Unlock>()
                .flatten()
                .context("missing locked copy")?;
            let view = root.read(cx);
            ensure!(
                view.previous_library.is_some() && view.recover && view.error.is_some() == rejected
            );
            let field = view.password.clone().context("no direct password field")?;
            ensure!(field.focus_handle(cx).is_focused(win) && field.read(cx).value().is_empty());
            let [previous, _] = view.checked_recovery_actions(win)?;
            #[cfg(feature = "gpu-probe")]
            if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                let state = if rejected { "error" } else { "ready" };
                win.render_to_image()?
                    .save(PathBuf::from(output).join(format!("unlock-copy-{state}.png")))?;
            }
            if rejected {
                let center = previous.center();
                click(center.x.into(), center.y.into(), win, cx);
            } else {
                field.update(cx, |editor, cx| editor.set_value("incorrect".into(), cx));
                let keystroke = Keystroke::parse("enter")?;
                win.dispatch_keystroke(keystroke.clone(), cx);
                win.dispatch_event(
                    gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                    cx,
                );
            }
            Ok(())
        })??;
    }
    settle(window, cx).await?;
    window.update(cx, |_, win, cx| -> Result<()> {
        let root = win
            .root::<Resona>()
            .flatten()
            .context("could not return from locked copy")?;
        let app = root.read(cx);
        ensure!(app.profile.library.get(&id).is_some());
        ensure!(app.profile.previous_library().is_some());
        win.remove_window();
        Ok(())
    })??;
    Ok(())
}

async fn encrypted_reinstall(cx: &mut AsyncApp) -> Result<()> {
    use super::WelcomeHost;
    use resona_library::{Entry, WindowsKeychain};
    let temp = tempfile::tempdir()?;
    let path = temp.path();
    let arg = format!("--user-data-dir={}", path.display());
    let mut profile = Profile::load_with_args([arg.clone()])?;
    profile.start_setup(None, Language::En)?;
    profile.library.update_settings(serde_json::json!({
        "autoTranscribe":true, "summaryPrompt":"My template",
        "meeting":"openai", "meetingChosen":true, "listen":false
    }))?;
    let mut note = Entry::new("note", "Saved before reinstall");
    note.status = "ready".into();
    let id = note.id.clone();
    profile.library.put(note)?;
    profile
        .library
        .enable_encryption(&WindowsKeychain::for_profile(path)?, None)?;
    let password = profile.library.library_password()?;
    let key = profile.library.root().join("master.key");
    drop(profile);
    let mut launch = Launch::parse([arg, "--onboarding".into()])?;
    let initial = launch.first_frame()?;
    ensure!(initial == FirstFrame::Welcome);
    let window: AnyWindowHandle = cx
        .update(|cx| {
            let bounds = Bounds::centered(None, launch.bounds, cx);
            cx.open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..options(bounds)
                },
                move |win, cx| cx.new(|cx| Unlock::new(launch, Ok(initial), win, cx)),
            )
        })
        .await?
        .into();
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        ensure!(!resona_platform::visible(win));
        let root = win.root::<Unlock>().flatten().context("missing welcome")?;
        root.update(cx, |app, cx| {
            app.lang = Language::Ru;
            app.select_goal(None, win, cx);
        });
        ensure!(root.read(cx).opening && root.read(cx).busy);
        // Simulate key loss between the protection check and opening.
        fs::rename(&key, path.join("offline.key"))?;
        Ok(())
    })??;
    settle(window, cx).await?;
    for (i, pass) in ["invalid", &password].into_iter().enumerate() {
        window.update(cx, |_, win, cx| -> Result<()> {
            let root = win
                .root::<Unlock>()
                .flatten()
                .context("unexpected unlock")?;
            root.update(cx, |app, cx| -> Result<()> {
                ensure!(app.recover && !app.opening && app.lang == Language::Ru);
                if i > 0 {
                    ensure!(app.error.is_some(), "wrong password accepted");
                }
                let field = app.password.as_ref().context("missing password field")?;
                field.update(cx, |field, cx| field.set_value(pass.into(), cx));
                app.submit(win, cx);
                Ok(())
            })
        })??;
        settle(window, cx).await?;
    }
    window.update(cx, |_, win, cx| -> Result<()> {
        let root = win.root::<Resona>().flatten().context("recovery failed")?;
        let app = root.read(cx);
        let lib = &app.profile.library;
        ensure!(app.lang == Language::Ru && lib.recovered() && !key.exists());
        ensure!(
            lib.get(&id)
                .is_some_and(|item| item.title == "Saved before reinstall")
        );
        let prefs = lib.settings();
        ensure!(
            prefs["summaryPrompt"] == "My template"
                && prefs["meeting"] == "openai"
                && prefs["autoTranscribe"] == true
                && prefs["listen"] == false
        );
        win.remove_window();
        Ok(())
    })??;
    Ok(())
}

async fn resize_to_minimum(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<gpui::Size<gpui::Pixels>> {
    let minimum = gpui::size(px(560.), px(410.));
    window.update(cx, |_, win, _| win.resize(minimum))?;
    // The disk task can finish before the WM_SIZE event arrives.
    for _ in 0..100 {
        if window.update(cx, |_, win, _| win.viewport_size() == minimum)? {
            return Ok(minimum);
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    anyhow::bail!("Windows did not apply the minimum client size")
}

async fn check_first_run(cx: &mut AsyncApp, locale: &str, goal: Option<Goal>) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path();
    let args = [
        format!("--user-data-dir={}", path.display()),
        format!("--lang={locale}"),
        "--size=560x410".into(),
    ];
    let mut launch = Launch::parse(args.clone())?;
    let initial = launch.first_frame()?;
    ensure!(initial == FirstFrame::Welcome);
    ensure!(
        Launch::parse(args.clone())?.first_frame().is_err(),
        "unlocked welcome profile"
    );
    let start = if locale.to_ascii_lowercase().starts_with("ru") {
        Language::Ru
    } else {
        Language::En
    };
    let lang = if start == Language::Ru {
        Language::En
    } else {
        Language::Ru
    };
    let handle = cx
        .update(|cx| {
            let bounds = Bounds::centered(None, launch.bounds, cx);
            cx.open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..options(bounds)
                },
                move |win, cx| cx.new(|cx| Unlock::new(launch, Ok(initial), win, cx)),
            )
        })
        .await?;
    let window: AnyWindowHandle = handle.into();
    resize_to_minimum(window, cx).await?;
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        ensure!(!resona_platform::visible(win), "visible probe");
        ensure!(
            win.viewport_size().width == px(560.),
            "unexpected viewport {:?}",
            win.viewport_size()
        );
        let root = win.root::<Unlock>().flatten().context("missing welcome")?;
        ensure!(root.read(cx).lang == start);
        click(374., 26., win, cx);
        ensure!(root.read(cx).languages, "language picker missing");
        for key in [if start == Language::Ru { "end" } else { "home" }, "enter"] {
            let keystroke = Keystroke::parse(key)?;
            win.dispatch_keystroke(keystroke.clone(), cx);
            win.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                cx,
            );
            win.draw(cx).clear(cx);
        }
        ensure!(
            root.read(cx).lang == lang && !root.read(cx).languages,
            "wrong picker choice"
        );
        ensure!(
            !path.join("vault").exists() && !path.join("installation.json").exists(),
            "touched vault before choice"
        );
        let (x, y) = match goal {
            Some(Goal::Dictation) => (162., 225.),
            Some(_) => (398., 225.),
            None => (70., 360.),
        };
        click(x, y, win, cx);
        ensure!(root.read(cx).busy, "choice not received");
        Ok(())
    })??;
    settle(window, cx).await?;
    window.update(cx, |_, win, cx| -> Result<()> {
        let error = win
            .root::<Unlock>()
            .flatten()
            .and_then(|e| e.read(cx).error.clone());
        let root = win
            .root::<Resona>()
            .flatten()
            .with_context(|| format!("no library after choice: {error:?}"))?;
        let app = root.read(cx);
        ensure!(app.windows.owns_library(window.window_id()) && !resona_platform::visible(win));
        ensure!(
            app.phase == goal.map_or(Phase::Library, Phase::Guide) && app.lang == lang,
            "phase {:?} expected {goal:?}",
            app.phase
        );
        let prefs = app.profile.library.settings();
        ensure!(
            prefs["listen"] == true
                && prefs["uiLanguage"] == lang.code()
                && prefs["autoTranscribe"] == false
        );
        ensure!(
            prefs["meetingsEnabled"] == (goal != Some(Goal::Dictation))
                && prefs["voiceNotesEnabled"] == prefs["meetingsEnabled"]
        );
        ensure!(
            prefs["hotkey"] == "Control+Meta" && prefs["handsFreeHotkey"] == "Alt+KeyD",
            "unexpected shortcuts"
        );
        if goal.is_none()
            && let Some(base) = std::env::var_os("RESONA_SETUP_REFERENCE")
        {
            let source = PathBuf::from(base)
                .join("profiles")
                .join(format!("{}-fresh", start.code()))
                .join("vault/settings.json");
            let expected: Value = serde_json::from_slice(&fs::read(source)?)?;
            let actual: Value =
                serde_json::from_slice(&fs::read(path.join("vault/settings.json"))?)?;
            let mismatched = actual
                .as_object()
                .unwrap()
                .keys()
                .chain(expected.as_object().unwrap().keys())
                .filter(|key| actual.get(key) != expected.get(key))
                .collect::<Vec<_>>();
            ensure!(
                mismatched.is_empty(),
                "{} differing settings {mismatched:?}",
                lang.code()
            );
            eprintln!(
                "{}: {} fields match the reference",
                lang.code(),
                actual.as_object().unwrap().len()
            );
        }
        win.remove_window();
        Ok(())
    })??;
    cx.background_executor()
        .timer(Duration::from_millis(15))
        .await;
    let mut restart = Launch::parse(args)?;
    ensure!(
        restart.first_frame()? == FirstFrame::Library,
        "unexpected screen on restart"
    );
    let opened = Profile::open(restart, None)?;
    ensure!(opened.lang == lang && opened.library.entries().is_empty());
    ensure!(path.join("setupGuide.json").exists() == goal.is_some());
    Ok(())
}
