use super::{Indicator, IndicatorView, OverlayCommand, Signal};
use crate::dictation::IndicatorPhase;
use crate::style::Language;
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, AsyncApp, Entity, MouseButton, MouseDownEvent, MouseUpEvent,
    PlatformInput, Window, point, prelude::*, px, size,
};
use resona_platform::probe;
use std::{cell::RefCell, rc::Rc, time::Duration};

pub(super) fn target_display(cx: &App) -> std::io::Result<Option<u64>> {
    let target = std::env::var("RESONA_PROBE_DISPLAY").unwrap_or_default();
    let primary = cx.primary_display().map(|d| d.id());
    let id = match target.as_str() {
        "Primary" => primary,
        "Secondary" => cx
            .displays()
            .iter()
            .map(|d| d.id())
            .find(|id| Some(*id) != primary),
        _ => return Ok(None),
    };
    id.map(|id| Some(id.into()))
        .ok_or_else(|| std::io::Error::other(format!("missing {target} display")))
}

#[test]
#[ignore = "opens only the non-activating indicator and requires the staged material DLL"]
fn native_indicator() -> Result<()> {
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            crate::style::init_fonts(cx);
            let state = Indicator {
                session: 14,
                language: Language::En,
                phase: IndicatorPhase::Starting,
                hands_free: false,
                glass: cfg!(feature = "test-channel"),
                elapsed: 0.,
                mic: 0.,
                percent: 60,
                no_speech: false,
                levels: [6; 17],
            };
            let signal = cx.new(|_| Signal(state));
            let received = Rc::new(RefCell::new(Vec::new()));
            let log = received.clone();
            cx.subscribe(
                &signal,
                move |_, (id, command): &(u64, OverlayCommand), _| {
                    if *id == 14 {
                        log.borrow_mut().push(*command);
                    }
                },
            )
            .detach();
            cx.spawn(async move |cx| {
                let outcome = async {
                    let handle = cx
                        .update(|cx| IndicatorView::open(signal.clone(), cx))
                        .await?;
                    let first = handle
                        .update(cx, |view, _, _| view.first.take())?
                        .context("missing initial indicator scene")?;
                    cx.background_executor()
                        .spawn(async move { first.check() })
                        .await?;
                    let popup: AnyWindowHandle = handle.into();
                    exercise(&signal, popup, cx).await?;
                    let margin =
                        popup.update(cx, |_, win, _| probe::MarginSample::read(win, None))??;
                    drop(signal);
                    wait(cx, 125).await;
                    ensure!(
                        popup.update(cx, |_, _, _| ()).is_err(),
                        "orphaned indicator"
                    );
                    margin.verify_closed()?;
                    ensure!(
                        *received.borrow() == [OverlayCommand::Pause, OverlayCommand::Stop],
                        "commands {:?}",
                        received.borrow()
                    );
                    anyhow::Ok(())
                }
                .await;
                *out.borrow_mut() = Some(outcome);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    resona_platform::shutdown_materials();
    result.take().context("test loop exited")?
}

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn exercise(
    signal: &Entity<Signal>,
    popup: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<()> {
    use IndicatorPhase::*;
    for (language, glass) in [
        (Language::En, false),
        (Language::Ru, true),
        (Language::Ru, false),
        (Language::En, true),
    ] {
        for phase in [
            Starting,
            Recording,
            Paused,
            Processing,
            Done,
            Failed,
            Inserting,
            Sent,
            NotInserted,
            Unconfirmed,
        ] {
            signal.update(cx, |s, cx| {
                s.0.phase = phase;
                s.0.language = language;
                s.0.glass = glass;
                s.0.elapsed = 72600.;
                s.0.percent = if glass { 100 } else { 0 };
                s.0.no_speech = glass;
                if phase == Starting {
                    s.0.levels = [1; 17];
                } else if phase == Recording {
                    s.0.levels = [1, 2, 4, 8, 10, 4, 3, 5, 6, 9, 8, 8, 6, 3, 3, 6, 9];
                }
                cx.notify();
            });
            popup.update(cx, |_, win, cx| win.draw(cx).clear(cx))?;
            if matches!(phase, Processing | Done | Failed)
                && !resona_platform::preferences::current().reduce_motion
            {
                wait(cx, 48).await;
                popup.update(cx, |root, win, cx| -> Result<()> {
                    win.draw(cx).clear(cx);
                    let view = root
                        .downcast::<IndicatorView>()
                        .ok()
                        .context("missing HUD")?;
                    let status = view.read(cx);
                    let width = status.panel().width as i32;
                    let (lo, hi) = if phase == Processing {
                        (184, 232)
                    } else {
                        (138, 184)
                    };
                    ensure!(
                        width > lo && width < hi,
                        "indicator jumped to {width} on {phase:?}"
                    );
                    let image = win.render_to_image()?;
                    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                        image.save(std::path::PathBuf::from(dir).join(format!(
                            "morph-indicator-{}-{glass}-{phase:?}.png",
                            language.code()
                        )))?;
                    }
                    probe::verify_indicator(win, width, image.as_raw())?;
                    Ok(())
                })??;
            }
            wait(cx, 265).await;
            popup.update(cx, |root, win, cx| -> Result<()> {
                win.draw(cx).clear(cx);
                let view = root
                    .downcast::<IndicatorView>()
                    .ok()
                    .context("popup closed")?;
                let status = view.read(cx);
                ensure!(
                    status.panel().width == status.state.width() && status.progress == 1.,
                    "unsettled indicator {phase:?}: {:?} / {} at {}",
                    status.panel().width,
                    status.state.width(),
                    status.progress
                );
                ensure!(
                    status.state.phase == phase && status.glass == glass,
                    "phase {phase:?}, expected material={glass}, got {}",
                    status.glass
                );
                ensure!(
                    win.viewport_size() == size(px(252.), px(72.)),
                    "viewport {:?}",
                    win.viewport_size()
                );
                let image = win.render_to_image()?;
                if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                    image.save(std::path::PathBuf::from(dir).join(format!(
                        "indicator-{}-{glass}-{phase:?}.png",
                        language.code()
                    )))?;
                }
                probe::verify_indicator(win, status.state.width() as i32, image.as_raw())
                    .with_context(|| format!("{phase:?} material={glass}"))?;
                if !glass && language == Language::En && matches!(phase, Recording | Paused) {
                    click(if phase == Recording { 177. } else { 218. }, win, cx);
                }
                Ok(())
            })??;
        }
    }
    Ok(())
}

fn click(x: f32, win: &mut Window, cx: &mut App) {
    let position = point(px(x), px(36.));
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
}
