//! Real AppKit floating windows only. No backdrop, microphone or user library.
use super::{IndicatorView, Signal};
use crate::{
    Phase, Profile, Resona,
    dictation::{Indicator, IndicatorPhase},
    style::Language,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{prelude::*, *};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn capture(
    handle: AnyWindowHandle,
    cx: &mut AsyncApp,
    output: &Path,
    name: &str,
    islands: Vec<resona_platform::Island>,
) -> Result<serde_json::Value> {
    let (native, viewport, scale) = handle.update(cx, |_, win, cx| {
        win.draw(cx).clear(cx);
        (
            resona_platform::floating_frame_probe(win),
            win.viewport_size(),
            win.scale_factor(),
        )
    })?;
    let (number, style, opaque, shadow, alpha) = native?;
    ensure!(
        style == 128 && !opaque && !shadow && alpha == 0.,
        "native frame {name}: {style}/{opaque}/{shadow}/{alpha}"
    );
    let path = output.join(format!("{name}.png"));
    let shot = path.clone();
    cx.background_executor()
        .spawn(async move {
            let status = std::process::Command::new("/usr/sbin/screencapture")
                .args(["-x", "-o", "-l", &number.to_string()])
                .arg(&shot)
                .status()?;
            ensure!(status.success(), "native screencapture failed");
            anyhow::Ok(())
        })
        .await?;
    let image = image::open(&path)?.into_rgba8();
    let expected = (
        (f32::from(viewport.width) * scale).round() as u32,
        (f32::from(viewport.height) * scale).round() as u32,
    );
    ensure!(
        image.dimensions() == expected,
        "native capture size {:?} vs {expected:?}",
        image.dimensions()
    );
    let mut outside = 0;
    let mut maximum_alpha = 0;
    for (x, y, pixel) in image.enumerate_pixels() {
        let x = f64::from(x) / f64::from(scale);
        let y = f64::from(y) / f64::from(scale);
        let clear = islands.iter().all(|r| {
            let dx = ((x - r.left - r.width / 2.).abs() - (r.width / 2. - r.radius)).max(0.);
            let dy = ((y - r.top - r.height / 2.).abs() - (r.height / 2. - r.radius)).max(0.);
            dx * dx + dy * dy > (r.radius + 2.).powi(2)
        });
        if clear {
            outside += 1;
            maximum_alpha = maximum_alpha.max(pixel[3]);
        }
    }
    ensure!(outside > 500, "no clear margin pixels");
    ensure!(
        maximum_alpha <= 8,
        "paint outside floating surfaces in {name}: alpha={maximum_alpha}"
    );
    Ok(
        json!({"name":name,"nativeWindow":number,"style":style,"opaque":opaque,"shadow":shadow,"backgroundAlpha":alpha,"clearPixels":outside,"maximumOutsideAlpha":maximum_alpha,"scale":scale}),
    )
}

pub(crate) fn run() -> Result<()> {
    let output = PathBuf::from(
        std::env::var_os("RESONA_PROBE_OUTPUT").context("set fresh RESONA_PROBE_OUTPUT")?,
    );
    ensure!(
        output.is_dir() && !output.join("native-overlays.json").exists(),
        "expected a fresh output directory"
    );
    let temp = tempfile::tempdir()?;
    let mut profile = Profile::open(
        crate::profile::Launch::parse([format!("--user-data-dir={}", temp.path().display())])?,
        None,
    )?;
    profile.phase = Phase::Library;
    profile.library.update_settings(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"autoTranscribe":false,"autoSync":false,"autoIndex":false,"assistantEnabled":false,"cliEnabled":false,"schedules":{},"recipes":[],"meetingKeys":{}}))?;
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            crate::style::init_fonts(cx);
            crate::editor::init(cx);
            let library = cx.open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                move |win, cx| cx.new(|cx| Resona::new(profile, win, cx)),
            );
            cx.spawn(async move |cx| {
                let outcome = async {
                    let library = library.await?;
                    let owner = library.update(cx, |_, _, cx| cx.entity())?;
                    let mut report = Vec::new();
                    for (theme, glass) in [
                        ("dark", false),
                        ("light", false),
                        ("dark", true),
                        ("light", true),
                    ] {
                        let state = Indicator {
                            session: 1,
                            phase: IndicatorPhase::Processing,
                            language: Language::Ru,
                            hands_free: false,
                            glass,
                            elapsed: 0.,
                            mic: 0.,
                            percent: 0,
                            no_speech: false,
                            levels: [1; 17],
                        };
                        let signal = cx.update(|cx| cx.new(|_| Signal(state)));
                        let indicator = cx
                            .update(|cx| IndicatorView::open(signal.clone(), cx))
                            .await?;
                        let name = format!("indicator-initial-{theme}-{glass}");
                        report.push(
                            capture(
                                indicator.into(),
                                cx,
                                &output,
                                &name,
                                vec![state.frame(&mut Default::default()).0],
                            )
                            .await?,
                        );
                        for phase in [IndicatorPhase::Starting, IndicatorPhase::Done] {
                            signal.update(cx, |s, cx| {
                                s.0.phase = phase;
                                cx.notify();
                            });
                            wait(cx, 260).await;
                            let islands = indicator.update(cx, |view, _, _| vec![view.panel()])?;
                            report.push(
                                capture(
                                    indicator.into(),
                                    cx,
                                    &output,
                                    &format!("indicator-{phase:?}-{theme}-{glass}"),
                                    islands,
                                )
                                .await?,
                            );
                        }
                        indicator.update(cx, |_, win, _| win.remove_window())?;
                        drop(signal);
                        owner.update(cx, |app, cx| {
                            app.profile
                                .library
                                .update_settings(json!({"glass":glass,"theme":theme}))
                                .unwrap();
                            cx.notify();
                        });
                        library.update(cx, |app, win, cx| app.open_mini(false, win, cx))?;
                        wait(cx, 220).await;
                        let mini = owner.update(cx, |app, _| {
                            app.windows.probe_mini().context("missing compact")
                        })?;
                        mini.update(cx, |_, win, _| {
                            resona_platform::position_floating_probe(win)
                        })??;
                        wait(cx, 50).await;
                        let islands = owner.read_with(cx, |app, _| app.compact_geometry().1);
                        report.push(
                            capture(
                                mini,
                                cx,
                                &output,
                                &format!("mini-initial-{theme}-{glass}"),
                                islands,
                            )
                            .await?,
                        );
                        let mut chosen = None;
                        for (label, recording, menu, progress) in [
                            ("menu", false, true, false),
                            ("progress", false, false, true),
                            ("recording", true, false, false),
                            ("recording-menu", true, true, false),
                            ("folded", false, false, false),
                        ] {
                            owner.update(cx, |app, cx| {
                                app.fixture_recording(recording, cx);
                                app.fixture_sources(menu, cx);
                                app.fixture_progress(progress, cx);
                            });
                            wait(cx, 260).await;
                            let islands = owner.read_with(cx, |app, _| app.compact_geometry().1);
                            report.push(
                                capture(
                                    mini,
                                    cx,
                                    &output,
                                    &format!("mini-{label}-{theme}-{glass}"),
                                    islands,
                                )
                                .await?,
                            );
                            if label == "recording" {
                                let panel =
                                    owner.read_with(cx, |app, _| app.compact_geometry().1[0]);
                                let before = mini.update(cx, |_, win, _| win.viewport_size())?;
                                let expected = before + size(px(44.), px(28.));
                                let pointer = point(
                                    px((panel.left + panel.width - 22.) as f32),
                                    px((panel.top + panel.height - 6.) as f32),
                                );
                                let end = pointer + point(px(44.), px(28.));
                                mini.update(cx, |_, win, cx| {
                                    win.dispatch_event(
                                        PlatformInput::MouseDown(MouseDownEvent {
                                            button: MouseButton::Left,
                                            position: pointer,
                                            modifiers: Default::default(),
                                            click_count: 1,
                                            first_mouse: false,
                                        }),
                                        cx,
                                    );
                                    win.dispatch_event(
                                        PlatformInput::MouseMove(MouseMoveEvent {
                                            position: end,
                                            pressed_button: Some(MouseButton::Left),
                                            modifiers: Default::default(),
                                        }),
                                        cx,
                                    );
                                    win.dispatch_event(
                                        PlatformInput::MouseUp(MouseUpEvent {
                                            button: MouseButton::Left,
                                            position: end,
                                            modifiers: Default::default(),
                                            click_count: 1,
                                        }),
                                        cx,
                                    );
                                })?;
                                wait(cx, 150).await;
                                ensure!(
                                    mini.update(cx, |_, win, _| win.viewport_size())? == expected,
                                    "native resize did not follow pointer"
                                );
                                let path = owner.read_with(cx, |app, _| {
                                    app.profile.path().join("compact-window.json")
                                });
                                let saved: [f32; 2] =
                                    serde_json::from_slice(&std::fs::read(path)?)?;
                                ensure!(
                                    saved
                                        == [f32::from(expected.width), f32::from(expected.height)],
                                    "selected size was not persisted"
                                );
                                let islands =
                                    owner.read_with(cx, |app, _| app.compact_geometry().1);
                                report.push(
                                    capture(
                                        mini,
                                        cx,
                                        &output,
                                        &format!("mini-resized-{theme}-{glass}"),
                                        islands,
                                    )
                                    .await?,
                                );
                                chosen = Some(expected);
                            } else if label == "folded" {
                                ensure!(
                                    mini.update(cx, |_, win, _| win.viewport_size())?
                                        == size(px(362.), px(76.)),
                                    "resized meeting did not return to idle"
                                );
                            }
                        }
                        owner.update(cx, |app, cx| app.fixture_recording(true, cx));
                        wait(cx, 260).await;
                        ensure!(
                            Some(mini.update(cx, |_, win, _| win.viewport_size())?) == chosen,
                            "next meeting lost the selected size"
                        );
                        let islands = owner.read_with(cx, |app, _| app.compact_geometry().1);
                        report.push(
                            capture(
                                mini,
                                cx,
                                &output,
                                &format!("mini-next-meeting-{theme}-{glass}"),
                                islands,
                            )
                            .await?,
                        );
                        owner.update(cx, |app, cx| app.fixture_recording(false, cx));
                        owner.update(cx, |app, cx| app.windows.probe_close_mini(cx));
                        wait(cx, 50).await;
                    }
                    std::fs::write(
                        output.join("native-overlays.json"),
                        serde_json::to_vec_pretty(&report)?,
                    )?;
                    eprintln!("Native overlays: {} captures passed", report.len());
                    anyhow::Ok(())
                }
                .await;
                if let Err(error) = outcome {
                    eprintln!("Native overlay probe failed: {error:#}");
                    std::process::exit(1);
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    drop(temp);
    Ok(())
}
