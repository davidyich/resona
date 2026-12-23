use super::{Duration, Phase, Resona};
use crate::{Profile, editor, style::Language};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, AsyncApp, WindowOptions, prelude::*};
use resona_platform::probe;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

async fn wait(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

#[test]
#[ignore = "opens only the non-activating compact window with the native material helper"]
fn native_compact() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut profile =
        Profile::load_with_args([format!("--user-data-dir={}", dir.path().display())])?;
    profile.phase = Phase::Library;
    profile.library.update_settings(json!({"pinned":true,"listen":false,"autoSync":false,"cliEnabled":false,"glass":cfg!(feature = "test-channel"),"theme":"light","meetingsEnabled":true, "voiceNotesEnabled":true}))?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .run(move |cx| {
            editor::init(cx);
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
                    let library: AnyWindowHandle = library.await?.into();
                    let owner = library.update(cx, |root, _, _| {
                        root.downcast::<Resona>().ok().context("missing library")
                    })??;
                    library.update(cx, |_, win, cx| {
                        owner.update(cx, |app, cx| app.open_compact(false, true, win, cx))
                    })?;
                    wait(cx, 350).await;
                    let popup = owner.update(cx, |app, _| {
                        app.windows.mini.with_context(|| format!("compact did not open {:?}", app.error))
                    })?;
                    let first = popup.update(cx, |root, _, cx| {
                        root.downcast::<super::Mini>().ok()?.update(cx, |view, _| view.first.take())
                    })?.context("missing initial recorder scene")?;
                    cx.background_executor().spawn(async move { first.check() }).await?;
                    for (lang, theme, glass) in [
                        (Language::Ru, "light", false),
                        (Language::En, "light", true),
                        (Language::En, "dark", false),
                        (Language::Ru, "dark", true),
                    ] {
                        owner.update(cx, |app, cx| {
                            app.lang = lang;
                            app.profile
                                .library
                                .update_settings(json!({"theme":theme,"glass":glass}))?;
                            cx.notify();
                            anyhow::Ok(())
                        })?;
                        let mut anchor: Option<(i32, i32)> = None;
                        let mut was_recording = false;
                        for (rec, menu, progress) in [
                            (false, false, false),
                            (false, false, true),
                            (false, true, true),
                            (false, true, false),
                            (false, false, false),
                            (true, false, false),
                            (true, true, false),
                            (true, false, false),
                            (false, false, false),
                        ] {
                            let popup = owner.update(cx, |app, cx| -> Result<_> {
                                app.fixture_sources(false, cx);
                                app.fixture_recording(rec, cx);
                                app.fixture_progress(progress, cx);
                                if menu {
                                    app.fixture_sources(true, cx);
                                }
                                app.windows.mini.with_context(|| format!("compact did not open {:?}", app.error))
                            })?;
                            if rec != was_recording && !resona_platform::preferences::current().reduce_motion {
                                // Inspect an actual submitted frame, including the native
                                // hit region. Final geometry alone misses flash frames.
                                popup.update(cx, |_, win, cx| win.draw(cx).clear(cx))?;
                                wait(cx, 48).await;
                                popup.update(cx, |root, win, cx| -> Result<()> {
                                    win.draw(cx).clear(cx);
                                    let mini = root.downcast::<super::Mini>().ok().context("missing mini")?;
                                    let frame = mini.read(cx).last_frame.context("no compact frame")?;
                                    let h = frame.panel.height;
                                    ensure!(h > 58. && h < 304., "recording={rec} jumped to {h}");
                                    let image = win.render_to_image()?;
                                    if !rec {
                                        // The old layout painted the red idle button at
                                        // the bottom of a large empty rounded rectangle.
                                        let red = image.pixels().any(|pixel| {
                                            let [r, g, b, a] = pixel.0;
                                            a > 80 && r > g.saturating_add(38) && r > b.saturating_add(38)
                                        });
                                        ensure!(!red, "idle controls inside a {h}px tall surface");
                                        let middle = ((frame.panel.top + h * 0.5) * f64::from(win.scale_factor())) as u32;
                                        ensure!(image.enumerate_pixels().any(|(_, y, p)| {
                                            y.abs_diff(middle) < 18 && p[1] > p[0].saturating_add(35)
                                        }), "missing outgoing waveform in the middle of the fold");
                                    }
                                    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                                        image.save(std::path::PathBuf::from(dir).join(format!(
                                            "morph-{theme}-{glass}-{rec}.png"
                                        )))?;
                                    }
                                    probe::verify_panels(win, (362,322), &[frame.panel], image.as_raw())?;
                                    Ok(())
                                })??;
                            }
                            was_recording = rec;
                            popup.update(cx, |_, win, cx| win.draw(cx).clear(cx))?;
                            wait(cx, 215).await;
                            // Finishing the animation may resize the native host.
                            // Let the deferred client bounds update run before sampling.
                            popup.update(cx, |_, win, cx| win.draw(cx).clear(cx))?;
                            popup
                                .update(cx, |_, win, cx| -> Result<()> {
                                    win.draw(cx).clear(cx);
                                    let app = owner.read(cx);
                                    let (size, panels) = app.compact_geometry();
                                    ensure!(panels.len() == 1 + usize::from(menu && !rec) + usize::from(progress));
                                    if !rec {
                                        ensure!(panels[0].height == 58., "oversized idle surface");
                                        let center = probe::recorder_center(win, &panels[0])?;
                                        let (x, y) = *anchor.get_or_insert(center);
                                        ensure!(x.abs_diff(center.0) <= 1 && y.abs_diff(center.1) <= 1, "recorder moved when toggling an accessory");
                                    }
                                    ensure!(app.windows.glass == glass, "material unavailable");
                                    ensure!(
                                        win.viewport_size() == size,
                                        "size {:?} vs {size:?}",
                                        win.viewport_size()
                                    );
                                    let image = win.render_to_image().context("D3D11 popup readback")?;
                                    if menu && !rec {
                                        let menu = &panels[1];
                                        // The unobstructed center of an idle picker must
                                        // tint the OS blur exactly once. Check near the
                                        // bar too, where a second blur would bleed in.
                                        let alpha = match (glass, theme) {
                                            (false, _) => 255u8,
                                            (true, "dark") => 112,
                                            _ => 87,
                                        };
                                        let scale = f64::from(win.scale_factor());
                                        for y in [menu.height * 0.7, menu.height - 3.] {
                                            let x = (menu.left + menu.width * 0.5) * scale;
                                            let y = (menu.top + y) * scale;
                                            let actual = image.get_pixel(x as u32, y as u32)[3];
                                            ensure!(
                                                actual.abs_diff(alpha) <= 1,
                                                "picker alpha={actual}, expected {alpha}"
                                            );
                                        }
                                    }
                                    probe::verify_panels(
                                        win,
                                        (
                                            f32::from(size.width) as i32,
                                            f32::from(size.height) as i32,
                                        ),
                                        &panels,
                                        image.as_raw(),
                                    )?;
                                    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                                        image
                                            .save(std::path::PathBuf::from(dir).join(format!(
                                                "{theme}-{glass}-{rec}-{menu}-{progress}.png"
                                            )))?;
                                    }
                                    Ok(())
                                })?
                                .with_context(|| {
                                    format!("{theme}, glass={glass}, recording={rec}, menu={menu}, progress={progress}")
                                })?;
                            if rec && menu {
                                // Exercise the real child hit area, above the live recording.
                                let trigger = popup.update(cx, |_, win, cx| -> Result<_> {
                                    let point = owner.read(cx).appearance
                                        .observed_bounds("source-menu-controls", 0)
                                        .context("missing microphone trigger")?.center();
                                    crate::compact::render_test::click(point.x.into(), point.y.into(), win, cx);
                                    Ok(point)
                                })??;
                                wait(cx, 180).await;
                                popup.update(cx, |_, win, cx| -> Result<()> {
                                    let app = owner.read(cx);
                                    ensure!(app.microphone_list_open(), "microphone menu did not open");
                                    let image = win.render_to_image()?;
                                    probe::verify_panels(win, (362,322), &app.compact_geometry().1, image.as_raw())?;
                                    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                                        image.save(std::path::PathBuf::from(dir).join(format!(
                                            "nested-mic-{theme}-{glass}.png"
                                        )))?;
                                    }
                                    win.dispatch_keystroke(gpui::Keystroke::parse("alt-right")?, cx);
                                    ensure!(owner.read(cx).microphone_list_open(), "Forward dismissed the menu");
                                    win.dispatch_keystroke(gpui::Keystroke::parse("alt-left")?, cx);
                                    win.draw(cx).clear(cx);
                                    ensure!(!owner.read(cx).microphone_list_open() && owner.read(cx).audio_sources_open(),
                                        "Back must close just the microphone list");
                                    win.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                                        button: gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                                        position: trigger,
                                        ..Default::default()
                                    }), cx);
                                    ensure!(!owner.read(cx).audio_sources_open(), "mouse Back did not close the parent");
                                    ensure!(owner.read(cx).compact.is_recording(), "recording dismissed");
                                    Ok(())
                                })??;
                            }
                        }
                    }
                    let popup = owner.update(cx, |app, cx| {
                        app.fixture_sources(true, cx);
                        app.windows.mini.context("compact did not open")
                    })?;
                    wait(cx, 195).await;
                    let margin = popup.update(cx, |_, win, cx| {
                        let from_bottom = if owner.read(cx).windows.below {
                            299
                        } else {
                            69
                        };
                        probe::MarginSample::read(win, Some(from_bottom))
                    })??;
                    owner.update(cx, |app, cx| app.quiet_changed(cx));
                    wait(cx, 170).await;
                    margin.verify_closed()?;
                    library.update(cx, |_, win, cx| -> Result<()> {
                        ensure!(!owner.read(cx).windows.mini_visible());
                        ensure!(!resona_platform::visible(win));
                        win.remove_window();
                        Ok(())
                    })??;
                    anyhow::Ok(())
                }
                .await;
                *out.borrow_mut() = Some(outcome);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    resona_platform::shutdown_materials();
    result.take().context("missing GPUI result")?
}
