use super::{Goal, Guide, Language, Menu, ModelId, Phase, Signal, Step};
use crate::Resona;
#[cfg(windows)]
use crate::{Profile, editor};
use anyhow::{Context as _, Result, ensure};
#[cfg(windows)]
use gpui::{AnyWindowHandle, Bounds, WindowBounds, WindowOptions, prelude::*, size};
use gpui::{App, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Window, point, px};
use gpui::{Entity, Keystroke};
use serde_json::json;
#[cfg(windows)]
use std::{cell::RefCell, rc::Rc};

#[cfg(all(target_os = "macos", feature = "test-channel", feature = "gpu-probe"))]
mod macos;

#[cfg(windows)]
mod layout;

#[cfg(windows)]
#[test]
#[ignore = "requires an interactive GPUI session"]
fn native_setup() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-setup-test-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
        "--size=560x410".into(),
    ];
    let profile = Profile::load_with_args(args.clone())?;
    ensure!(profile.phase == Phase::Welcome && profile.lang == Language::Ru);
    let result = Rc::new(RefCell::new(None));
    let probe = result.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    profile.size,
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| cx.new(|cx| Resona::new(profile, win, cx)),
        );
        cx.spawn(async move |cx| {
            let opened = open.await;
            if let Ok(handle) = &opened {
                let window: AnyWindowHandle = (*handle).into();
                let _ = window.update(cx, |_, win, _| win.resize(size(px(560.), px(410.))));
                for _ in 0..50 {
                    if window
                        .update(cx, |_, win, _| win.viewport_size().width > px(300.))
                        .unwrap_or(false)
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
            }
            let outcome = async {
                let handle = opened?;
                let window: AnyWindowHandle = handle.into();
                window.update(cx, |root, win, cx| {
                    let entity = root
                        .downcast::<Resona>()
                        .ok()
                        .context("missing setup root")?;
                    exercise(&entity, win, cx)
                })??;
                #[cfg(windows)]
                {
                    window.update(cx, |_, win, _| win.resize(size(px(1030.), px(748.))))?;
                    for _ in 0..50 {
                        if window.update(cx, |_, win, _| {
                            let size = win.viewport_size();
                            size.width > px(900.) && size.height > px(600.)
                        })? {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(10))
                            .await;
                    }
                    window.update(cx, |root, win, cx| {
                        let entity = root
                            .downcast::<Resona>()
                            .ok()
                            .context("missing setup root")?;
                        crate::updates::exercise_version(&entity, win, cx)?;
                        layout::wide(&entity, win, cx)
                    })??;
                }
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            *probe.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing setup result")??;
    let profile = Profile::load_with_args(args)?;
    ensure!(
        profile.phase == Phase::Library && profile.lang == Language::En,
        "lost language or phase"
    );
    ensure!(
        profile.library.entries().is_empty(),
        "probe wrote a recording"
    );
    ensure!(
        !profile.path().join("setupGuide.json").exists(),
        "resume location was not cleared"
    );
    ensure!(
        profile.library.settings()["modelsReviewed"] == true
            && profile.library.settings()["autoTranscribe"] == false
            && profile.library.settings()["sectionOrder"][0] == "dictation"
    );
    Ok(())
}

pub(crate) fn click(x: f32, y: f32, win: &mut Window, cx: &mut App) {
    let position = point(px(x), px(y));
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    #[cfg(all(windows, feature = "test-channel", feature = "gpu-probe"))]
    {
        // No idle turn between the first draw and the sample. Async image loading
        // used to leave a hole to the left of the wordmark until the next frame.
        let frame = win.render_to_image()?;
        let side = (42. * win.scale_factor()) as u32;
        let green = image::imageops::crop_imm(&frame, 0, 0, side, side)
            .to_image()
            .pixels()
            .filter(|pixel| {
                let [r, g, b, a] = pixel.0;
                a > 128 && g.saturating_sub(r) > 40 && g.saturating_sub(b) > 12
            })
            .count();
        ensure!(green > 40, "missing green Test icon on the first frame");
    }
    crate::appearance::Appearance::exercise_language_picker(
        root,
        crate::appearance::Picker::Setup,
        win,
        cx,
    )?;
    // Centres of the reference choices at the minimum window size (560x410).
    click(162., 225., win, cx);
    let app = root.read(cx);
    ensure!(
        app.phase == Phase::Guide(Goal::Dictation),
        "dictation choice did not open, {:?}",
        app.phase
    );
    ensure!(
        app.guide.step == Step::Mic
            && app.profile.library.settings()["meetingsEnabled"] == false
            && app.profile.library.settings()["showTasks"] == false
    );
    #[cfg(windows)]
    root.update(cx, |app, cx| app.back_guide(cx));
    #[cfg(target_os = "macos")]
    keys(win, cx, &["tab", "tab", "enter"])?;
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).phase == Phase::Welcome);
    click(398., 225., win, cx);
    ensure!(root.read(cx).phase == Phase::Guide(Goal::Combined));
    #[cfg(windows)]
    {
        layout::microphone(root, win, cx)?;
        layout::microphone_keyboard(root, win, cx)?;
    }
    root.update(cx, |app, cx| {
        app.guide.menu = Some(Menu::Microphone);
        app.save_setting(
            json!({"theme":"dark","listen":false,"cliEnabled":false}),
            cx,
        );
    });
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    ensure!(
        root.read(cx).guide.menu.is_none() && root.read(cx).phase == Phase::Guide(Goal::Combined)
    );
    for signal in [
        Signal::Checking,
        Signal::Missing,
        Signal::Silent,
        Signal::Detected,
    ] {
        root.update(cx, |app, cx| {
            app.guide.mic = signal;
            cx.notify();
        });
        win.draw(cx).clear(cx);
    }
    root.update(cx, |app, cx| {
        app.choose_microphone("test-unavailable", cx);
        app.pick_language(Language::En, cx);
    });
    ensure!(
        root.read(cx).guide.mic == Signal::Idle,
        "device change kept stale signal"
    );
    #[cfg(windows)]
    {
        root.update(cx, |app, cx| app.audio_panel(true, cx));
        ensure!(root.read(cx).guide.observed_pane == Some("ms-settings:privacy-microphone"));
    }
    root.update(cx, |app, cx| {
        app.choose_microphone("", cx);
        app.guide.mic = Signal::Detected;
    });
    for expected in [Step::Keys, Step::System, Step::Model] {
        root.update(cx, |app, cx| app.advance_guide(cx));
        win.draw(cx).clear(cx);
        ensure!(
            root.read(cx).guide.step == expected,
            "missing step {expected:?}"
        );
        #[cfg(windows)]
        if expected == Step::System {
            root.update(cx, |app, cx| {
                app.guide.system = Signal::Missing;
                cx.notify();
            });
            win.draw(cx).clear(cx);
            root.update(cx, |app, cx| app.audio_panel(false, cx));
            ensure!(root.read(cx).guide.observed_pane == Some("ms-settings:sound"));
        }
    }
    root.update(cx, |app, cx| {
        app.guide.plan.pending = Some(ModelId::Gigaam4);
        app.guide_download_finished(ModelId::Gigaam4, false, cx);
    });
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).guide.step == Step::Model && !root.read(cx).guide.pending());
    root.update(cx, |app, cx| {
        app.guide.plan.pending = Some(ModelId::Gigaam4);
        app.guide_download_finished(ModelId::Gigaam4, true, cx);
        app.models.fixture_installed(ModelId::Gigaam4);
        app.guide.plan.pick(Menu::Dictation, Some(ModelId::Gigaam4));
        cx.notify();
    });
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).installed(ModelId::Gigaam4));
    let model_trigger = root.read(cx).guide.picker_focus[Menu::Dictation as usize]
        .get()
        .context("missing dictation model trigger")?
        .clone();
    model_trigger.focus(win, cx);
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("down")?, cx));
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).guide.menu == Some(Menu::Dictation));
    ensure!(win.dispatch_keystroke(Keystroke::parse("end")?, cx));
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).guide.menu.is_none() && model_trigger.is_focused(win));
    for key in ["down", "home", "down", "enter"] {
        ensure!(win.dispatch_keystroke(Keystroke::parse(key)?, cx));
        win.draw(cx).clear(cx);
    }
    root.update(cx, |app, cx| {
        app.models.fixture_installed(ModelId::Tinyasr);
        app.confirm_models(false, cx);
    });
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).profile.library.settings()["dictation"] == "tinyasr");
    ensure!(
        root.read(cx).guide.step == Step::MeetingModel,
        "did not reach meeting model"
    );
    root.update(cx, |app, cx| app.confirm_models(true, cx));
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).guide.step == Step::Trial,
        "did not reach trial"
    );
    #[cfg(windows)]
    layout::trial(root, win, cx)?;
    ensure!(root.read(cx).profile.library.settings()["autoTranscribe"] == false);
    root.update(cx, |app, cx| {
        app.phase = Phase::Library;
        app.profile.phase = Phase::Library;
        app.guide = Guide::load(&app.profile);
        app.resume_setup(cx);
    });
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).guide.step == Step::Model,
        "missing model did not return to selection"
    );
    root.update(cx, |app, cx| app.dismiss_guide(cx));
    win.draw(cx).clear(cx);
    let before = root.read(cx).profile.library.settings().clone();
    for goal in [Goal::Dictation, Goal::Meeting] {
        root.update(cx, |app, cx| {
            app.start_guide(goal, cx);
            app.focus.focus(win, cx);
        });
        win.draw(cx).clear(cx);
        ensure!(root.read(cx).phase == Phase::Guide(goal));
        ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
        win.draw(cx).clear(cx);
        let app = root.read(cx);
        ensure!(app.phase == Phase::Library);
        ensure!(
            app.profile.library.settings() == &before,
            "changed settings after cancelling {goal:?}"
        );
        ensure!(!app.profile.path().join("setupGuide.json").exists());
    }
    #[cfg(feature = "test-channel")]
    {
        root.update(cx, |app, cx| {
            app.page = crate::Page::Settings;
            app.settings_tab = crate::settings::Tab::Testing;
            cx.notify();
        });
        win.draw(cx).clear(cx);
    }
    root.update(cx, |app, cx| app.start_guide(Goal::Meeting, cx));
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| {
        app.advance_guide(cx);
        app.guide.system = Signal::Detected;
    });
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| app.advance_guide(cx));
    ensure!(root.read(cx).phase == Phase::Library);
    root.update(cx, |app, cx| {
        app.start_guide(Goal::Access, cx);
        app.open_step(Step::Keys, cx);
    });
    #[cfg(windows)]
    {
        win.draw(cx).clear(cx);
        ensure!(
            root.read(cx)
                .appearance
                .observed_bounds("hold-keys", 0)
                .is_none()
        );
        // cfg(test) suppresses both native hooks independently of this draft.
        root.update(cx, |app, cx| app.save_setting(json!({"listen":true}), cx));
        win.draw(cx).clear(cx);
        for id in ["hold-keys", "free-keys"] {
            root.read(cx).appearance.check_controls(id, win, 34., 1)?;
        }
        ensure!(!root.read(cx).shortcut_ready());
        root.update(cx, |app, cx| app.save_setting(json!({"listen":false}), cx));
    }
    root.update(cx, |app, cx| app.dismiss_guide(cx));
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).phase == Phase::Models);
    root.update(cx, |app, cx| app.confirm_models(true, cx));
    win.draw(cx).clear(cx);
    let app = root.read(cx);
    ensure!(
        app.phase == Phase::Library && app.error.is_none(),
        "unexpected setup error {:?}",
        app.error
    );
    #[cfg(windows)]
    {
        crate::appearance::exercise(root, win, cx)?;
        crate::help::exercise(root, win, cx)?;
        crate::updates::exercise(root, win, cx)?;
        crate::startup::exercise(root, win, cx)?;
        super::access::exercise(root, win, cx)?;
        layout::microphone_keyboard(root, win, cx)?;
        root.update(cx, |app, cx| {
            app.open_settings(crate::settings::Tab::System, cx)
        });
        layout::microphone_keyboard(root, win, cx)?;
        crate::erase::exercise(root, win, cx)?;
    }
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "test-channel", feature = "gpu-probe"))]
pub(crate) fn keys(win: &mut Window, cx: &mut App, keys: &[&str]) -> Result<()> {
    for key in keys {
        let keystroke = Keystroke::parse_with_os(key, cx.platform_info().os)?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
    }
    Ok(())
}
