use super::{Duration, Instant, due};
use serde_json::json;

#[test]
fn interval_starts_from_last_attempt_and_requires_explicit_connection() {
    let now = Instant::now();
    for minutes in [2, 5, 10, 1440] {
        let mut p = json!({"autoSync":true,"syncMinutes":minutes,"repo":"owner/repo","keys":{"token":"synthetic"}});
        assert!(due(&p, None, now));
        let next = now + Duration::from_secs(minutes * 60);
        assert!(!due(&p, Some(now), next - Duration::from_millis(1)));
        assert!(due(&p, Some(now), next));
        p["autoSync"] = false.into();
        assert!(!due(&p, None, now));
        p["autoSync"] = true.into();
        p["keys"]["token"] = "".into();
        assert!(!due(&p, None, now));
    }
}

mod recipe;
use resona_library::{
    Result as LibraryResult,
    sync::{Head, Transport},
};

#[derive(Default)]
struct Mock(Option<Vec<u8>>);
impl Transport for Mock {
    fn verify_connection(&mut self) -> LibraryResult<String> {
        Ok("local-fixture".into())
    }
    fn head(&mut self, initialize: bool) -> LibraryResult<Option<Head>> {
        Ok((initialize || self.0.is_some()).then(|| Head {
            commit: "0".into(),
            tree: String::new(),
            manifest: self.0.as_ref().map(|_| "fixture".into()),
        }))
    }
    fn read_blob(&mut self, id: &str) -> LibraryResult<Vec<u8>> {
        assert_eq!(id, "fixture");
        Ok(self.0.clone().unwrap())
    }
    fn write_blob(&mut self, bytes: &[u8]) -> LibraryResult<String> {
        assert!(!String::from_utf8_lossy(bytes).contains("SYNTHETIC_TOKEN"));
        self.0 = Some(bytes.to_owned());
        Ok("fixture".into())
    }
    fn publish(&mut self, _: &Head, _: &str, _: &[String]) -> LibraryResult<bool> {
        Ok(true)
    }
}

#[cfg(any(windows, all(target_os = "macos", feature = "gpu-probe")))]
mod native {
    use super::Mock;
    use crate::{
        Page, Phase, Profile, Resona,
        archive::{
            Action, Completion, Connection, Outcome, connected,
            controls::{Picker, Setting},
            guide::tests::check_guide,
        },
    };
    use anyhow::{Context as _, Result, ensure};
    #[cfg(target_os = "macos")]
    use gpui::Focusable;
    use gpui::{
        AnyWindowHandle, App, Entity, Keystroke, MouseButton, MouseDownEvent, MouseUpEvent,
        PlatformInput, ScrollDelta, ScrollEvent, Window, point, px, size,
    };
    #[cfg(windows)]
    use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*};
    use resona_library::sync::SyncSnapshot;
    use serde_json::json;
    #[cfg(windows)]
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    fn fixture(path: &std::path::Path) -> Result<(Profile, [String; 3])> {
        let args = [
            format!("--user-data-dir={}", path.display()),
            "--lang=ru".into(),
            "--size=560x410".into(),
        ];
        let mut profile = Profile::load_with_args(args.clone())?;
        profile.library.update_settings(json!({
            "listen":false,"cliEnabled":false,"autoSync":false,"recipes":[],"schedules":{},"events":[],
            "modelsReviewed":true,"onboarded":true,"assistantEnabled":false,"uiLanguage":"ru",
            "keys":{"deepseek":"unrelated-synthetic-key"}, "syncMinutes":10
        }))?;
        Ok((profile, args))
    }

    #[cfg(feature = "gpu-probe")]
    #[gpui::test]
    fn live_sync_preserves_draft_and_recovers_after_a_real_failure(cx: &mut gpui::TestAppContext) {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let dir = tempfile::tempdir().unwrap();
        let (mut profile, _) = fixture(dir.path()).unwrap();
        profile.library.update_settings(json!({"repo":"synthetic/private","syncProvider":"github",
            "encrypted":false,"audio":false,"autoSync":false,"keys":{"token":"SYNTHETIC_GITHUB_TOKEN"}})).unwrap();
        let mut note = resona_library::Entry::new("note", "published");
        note.status = "ready".into();
        profile.library.put(note).unwrap();
        cx.update(crate::editor::init);
        let window = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app
        });
        let owner = cx.read(|cx| window.entity(cx)).unwrap();
        let attempts = Arc::new(AtomicUsize::new(0));
        let id = cx.update(|cx| {
            owner.update(cx, |app, cx| {
                let id = app.synthetic_recording(cx).unwrap();
                app.pause_synthetic_recording();
                assert_eq!(app.recording_state(), Some(true));
                let counter = attempts.clone();
                app.submit_sync_with(Action::Auto, cx, move |_, _, _| {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Err(resona_library::Error::Connection)
                });
                assert!(app.archive.busy() && !app.archive.failed);
                app.submit_sync_with(Action::Manual, cx, |_, _, _| panic!("duplicate transfer"));
                id
            })
        });
        cx.run_until_parked();
        cx.update(|cx| {
            owner.update(cx, |app, cx| {
                assert!(!app.archive.busy() && app.archive.failed);
                assert_eq!(attempts.load(Ordering::SeqCst), 1);
                let counter = attempts.clone();
                app.submit_sync_with(Action::Manual, cx, move |connection, snapshot, _| {
                    counter.fetch_add(1, Ordering::SeqCst);
                    let mut remote = Mock::default();
                    let result = connection.send(&mut remote, snapshot)?;
                    assert!(!String::from_utf8_lossy(&remote.0.unwrap()).contains("Meeting"));
                    Ok(result)
                });
                assert!(app.archive.busy() && !app.archive.failed);
                app.profile
                    .library
                    .update(&id, json!({"recordingNotes":"still here"}))
                    .unwrap();
                app.submit_sync_with(Action::Manual, cx, |_, _, _| panic!("duplicate retry"));
            })
        });
        cx.run_until_parked();
        cx.read(|cx| {
            let app = owner.read(cx);
            assert_eq!(attempts.load(Ordering::SeqCst), 2);
            assert!(
                !app.archive.busy() && !app.archive.failed,
                "{:?}",
                app.archive.message
            );
            assert_eq!(app.archive.last_sync.as_ref().unwrap().1.pushed, 1);
            assert_eq!(
                app.profile
                    .library
                    .get(&id)
                    .unwrap()
                    .recording_notes
                    .as_deref(),
                Some("still here")
            );
            assert!(app.recording_state().is_some());
        });
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn hidden_archive(cx: &mut gpui::TestAppContext) {
        let mut run_test = || -> Result<()> {
            let temp = tempfile::tempdir()?;
            let (profile, _) = fixture(temp.path())?;
            let library_root = profile.library.root().to_path_buf();
            cx.update(crate::editor::init);
            let window = cx.open_window(size(px(1030.), px(410.)), |win, cx| {
                let mut app = Resona::new(profile, win, cx);
                app.phase = Phase::Library;
                app.page = Page::Settings;
                app.settings_tab = crate::settings::Tab::Data;
                app
            });
            let app = cx.read(|cx| window.entity(cx))?;
            let window: AnyWindowHandle = window.into();
            gpui::VisualTestContext::from_window(window, cx).simulate_accessibility_activation();
            cx.update(|cx| {
                window.update(cx, |_, win, cx| {
                    for lang in [crate::Language::En, crate::Language::Ru] {
                        app.update(cx, |app, cx| {
                            app.lang = lang;
                            cx.notify();
                        });
                        win.draw(cx).clear(cx);
                        check_options_and_footer(&app, cx)?;
                    }
                    Ok::<_, anyhow::Error>(())
                })
            })??;
            cx.simulate_window_resize(window, size(px(480.), px(410.)));
            cx.update(|cx| {
                window.update(cx, |_, win, cx| {
                    win.draw(cx).clear(cx);
                    check_guide(&app, win, cx)?;
                    select_archive_and_interval(&app, win, cx)
                })
            })??;
            cx.simulate_window_resize(window, size(px(560.), px(410.)));
            cx.update(|cx| {
                window.update(cx, |_, win, cx| {
                    ensure!(win.viewport_size() == size(px(560.), px(410.)));
                    run(&app, win, cx)?;
                    win.remove_window();
                    Ok::<_, anyhow::Error>(())
                })
            })??;
            drop(app);
            cx.run_until_parked();
            // Read the file saved by GPUI while the test context still owns
            // the exclusive profile lock.
            let reopened = resona_library::Library::open(library_root)?;
            verify_disconnected(&reopened)
        };
        run_test().unwrap();
    }

    fn verify_disconnected(library: &resona_library::Library) -> Result<()> {
        let p = library.settings();
        ensure!(
            !connected(p)
                && p["repo"] == ""
                && p["syncEndpoint"] == ""
                && p["keys"]["token"] == ""
                && p["keys"]["passphrase"] == ""
        );
        ensure!(p["keys"]["deepseek"] == "unrelated-synthetic-key");
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn activate(label: &str, win: &mut Window, cx: &mut App) -> Result<()> {
        let mut reached = std::collections::BTreeSet::new();
        for _ in 0..64 {
            win.draw(cx).clear(cx);
            let tree: serde_json::Value =
                serde_json::from_str(&win.debug_a11y_tree_json().context("missing archive tree")?)?;
            if let Some(id) = tree["gpui_focus"].as_str()
                && tree["nodes"][id]["aria"]["label"] == label
                && tree["nodes"][id]["aria"]["role"] == "Button"
            {
                let key = Keystroke::parse("enter")?;
                win.dispatch_keystroke(key.clone(), cx);
                win.dispatch_event(
                    PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: key }),
                    cx,
                );
                win.draw(cx).clear(cx);
                return Ok(());
            }
            if let Some(id) = tree["gpui_focus"].as_str()
                && let Some(name) = tree["nodes"][id]["aria"]["label"].as_str()
            {
                reached.insert(name.to_owned());
            }
            win.dispatch_keystroke(Keystroke::parse("tab")?, cx);
        }
        anyhow::bail!("Tab could not reach {label}, focused {reached:?}")
    }

    #[cfg(windows)]
    #[test]
    #[cfg(feature = "gpu-probe")]
    #[ignore = "renders the sync error and model hint in a hidden D3D11 host"]
    fn hidden_sync_error_hover() -> Result<()> {
        crate::compact::render_test::hidden_steps(
            |app, cx| {
                gpui::div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(app.palette.bg)
                    .child(app.settings_tabs(px(480.), cx))
                    .child(gpui::div().flex().p(px(12.)).child(app.archive_status(cx)))
            },
            |root, win, cx| {
                if win.viewport_size().width > px(490.) {
                    return Ok(false);
                }
                root.update(cx, |app, _| -> Result<()> {
                    app.profile.library.update_settings(
                        json!({"repo":"synthetic/private","syncProvider":"github",
                        "autoSync":false,"keys":{"token":"synthetic"}}),
                    )?;
                    app.archive.failed = true;
                    app.models.missing_dictation_model = true;
                    Ok(())
                })?;
                for lang in [crate::Language::Ru, crate::Language::En] {
                    for dark in [false, true] {
                        root.update(cx, |app, cx| {
                            app.lang = lang;
                            app.palette = crate::Palette::new(dark);
                            cx.notify();
                        });
                        let frame =
                            |position, state, win: &mut Window, cx: &mut App| -> Result<_> {
                                win.dispatch_event(
                                    PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                        position,
                                        ..Default::default()
                                    }),
                                    cx,
                                );
                                win.draw(cx).clear(cx);
                                std::thread::sleep(Duration::from_millis(180));
                                win.draw(cx).clear(cx);
                                let frame = win.render_to_image()?;
                                if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                                    frame.save(std::path::PathBuf::from(dir).join(format!(
                                        "sync-{}-{dark}-{state}.png",
                                        lang.code()
                                    )))?;
                                }
                                Ok(frame)
                            };
                        let idle = frame(point(px(2.), px(2.)), "idle", win, cx)?;
                        let appearance = &root.read(cx).appearance;
                        let button = appearance
                            .observed_bounds("sync-tools", 0)
                            .context("sync status")?;
                        let voice = appearance
                            .observed_bounds("settings-tabs", 3)
                            .context("Voice tab")?;
                        ensure!(voice.size.height == px(crate::settings::ACTION_HEIGHT));
                        ensure!(button.size.height == px(24.));
                        let hover = frame(button.center(), "hover", win, cx)?;
                        let scale = win.scale_factor();
                        let x = (f32::from(button.left() + px(3.)) * scale) as u32;
                        let y = (f32::from(button.center().y) * scale) as u32;
                        let tint = hover.get_pixel(x, y).0;
                        ensure!(
                            tint[0].saturating_sub(tint[1]) > 8 && tint != idle.get_pixel(x, y).0,
                            "expected red hover fill, got {tint:?}"
                        );
                        if dark {
                            ensure!(
                                tint[0].saturating_sub(tint[1]) <= 16,
                                "dark hover competes with the error label: {tint:?}"
                            );
                        }
                        let label = (f32::from(button.left() + px(26.)) * scale) as u32
                            ..(f32::from(button.left() + px(61.)) * scale) as u32;
                        let red = label
                            .flat_map(|column| (y - 5..y + 5).map(move |row| (column, row)))
                            .any(|(x, y)| {
                                let pixel = hover.get_pixel(x, y).0;
                                i16::from(pixel[0]) - i16::from(pixel[1]) > 75
                            });
                        ensure!(red, "sync text lost the error color");
                    }
                }
                Ok(true)
            },
        )
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires an interactive Windows session with D3D11"]
    fn native_archive() -> Result<()> {
        let temp = tempfile::Builder::new()
            .prefix("resona-archive-test-")
            .tempdir()?;
        let (profile, args) = fixture(temp.path())?;
        let result = Rc::new(RefCell::new(None));
        let probe = result.clone();
        gpui_platform::application().run(move |cx| {
            crate::editor::init(cx);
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
                move |win, cx| {
                    cx.new(|cx| {
                        let mut app = Resona::new(profile, win, cx);
                        app.phase = Phase::Library;
                        app.page = Page::Settings;
                        app.settings_tab = crate::settings::Tab::Data;
                        app
                    })
                },
            );
            cx.spawn(async move |cx| {
                let output = async {
                    let window: AnyWindowHandle = open.await?.into();
                    let app = window.update(cx, |root, _, _| {
                        root.downcast::<Resona>()
                            .ok()
                            .context("missing archive root")
                    })??;
                    for width in [1030., 480., 560.] {
                        let requested = size(px(width), px(410.));
                        window.update(cx, |_, win, _| win.resize(requested))?;
                        for _ in 0..50 {
                            if window.update(cx, |_, win, _| win.viewport_size() == requested)? {
                                break;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(10))
                                .await;
                        }
                        window.update(cx, |_, win, cx| -> Result<()> {
                            ensure!(
                                win.viewport_size() == requested,
                                "unexpected size {:?}",
                                win.viewport_size()
                            );
                            if width > 560. {
                                win.draw(cx).clear(cx);
                                let layout = &app.read(cx).appearance;
                                for column in 0..2 {
                                    let header = layout
                                        .observed_bounds("archive-header", column)
                                        .context("archive header")?;
                                    let field = layout
                                        .observed_bounds("archive-fields", column)
                                        .context("archive field")?;
                                    ensure!(
                                        header.left() == field.left()
                                            && header.right() == field.right(),
                                        "misaligned archive column {column}: {header:?} {field:?}"
                                    );
                                }
                                check_options_and_footer(&app, cx)?;
                            } else if width < 560. {
                                win.draw(cx).clear(cx);
                                check_guide(&app, win, cx)?;
                                select_archive_and_interval(&app, win, cx)?;
                            }
                            Ok(())
                        })??;
                    }
                    window.update(cx, |_, win, cx| run(&app, win, cx))??;
                    let attempts = Arc::new(AtomicUsize::new(0));
                    window.update(cx, |_, win, cx| schedule(&app, win, attempts.clone(), cx))??;
                    for _ in 0..300 {
                        if window.update(cx, |_, _, cx| {
                            !app.read(cx).archive.busy() && attempts.load(Ordering::SeqCst) == 3
                        })? {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(10))
                            .await;
                    }
                    window.update(cx, |_, win, cx| -> Result<()> {
                        app.update(cx, |app, cx| -> Result<()> {
                            ensure!(attempts.load(Ordering::SeqCst) == 3 && !app.archive.busy());
                            ensure!(
                                app.profile
                                    .library
                                    .entries()
                                    .iter()
                                    .all(|e| e.title != "Cancelled pull")
                            );
                            ensure!(
                                !app.archive.failed,
                                "transfer failed {:?}",
                                app.archive.message
                            );
                            let (_, report) = app
                                .archive
                                .last_sync
                                .as_ref()
                                .context("missing active transfer")?;
                            ensure!(
                                report.pushed == 1 && report.pulled == 0,
                                "unexpected sync report {report:?}"
                            );
                            ensure!(
                                !app.profile.library.settings()["autoSync"]
                                    .as_bool()
                                    .unwrap()
                            );
                            app.confirm_disconnect(true, win, cx);
                            app.disconnect_archive(win, cx);
                            Ok(())
                        })?;
                        win.remove_window();
                        Ok(())
                    })??;
                    Ok::<_, anyhow::Error>(())
                }
                .await;
                *probe.borrow_mut() = Some(output);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        result.take().context("missing archive result")??;
        verify_disconnected(&Profile::load_with_args(args)?.library)
    }

    #[cfg(windows)]
    fn schedule(
        root: &Entity<Resona>,
        win: &mut Window,
        attempts: Arc<AtomicUsize>,
        cx: &mut App,
    ) -> Result<()> {
        let mut abandoned_archive = Mock::default();
        let source = tempfile::tempdir()?;
        let mut other = resona_library::Library::open_writable(source.path())?;
        let mut entry = resona_library::Entry::new("note", "Cancelled pull");
        entry.status = "ready".into();
        other.put(entry)?;
        resona_library::sync::synchronize(
            &mut other,
            &mut abandoned_archive,
            resona_library::sync::Options {
                mode: resona_library::sync::Mode::New,
                encrypted: false,
                passphrase: "",
                audio: false,
            },
        )?;
        root.update(cx,|app,cx|->Result<()>{
            // Only the simulated scheduler sees autoSync=true. The running
            // app never receives an enabled route to an external provider.
            app.profile.library.update_settings(json!({"repo":"synthetic/private","syncProvider":"github",
                "encrypted":false,"audio":false,"autoSync":false,"keys":{"token":"SYNTHETIC_GITHUB_TOKEN"}}))?;
            let mut simulated=app.profile.library.settings().clone();
            simulated["autoSync"]=true.into();
            simulated["syncMinutes"]=2.into();
            let previous=Instant::now();
            let deadline=previous+Duration::from_secs(120);
            app.archive.last_attempt=Some(previous);
            let capture=app.synthetic_recording(cx)?;
            ensure!(app.busy() && super::due(&simulated,app.archive.last_attempt,deadline));
            let mut ready=resona_library::Entry::new("note","offline");
            ready.status="ready".into();
            app.profile.library.put(ready)?;
            let failed = attempts.clone();
            app.submit_sync_with(Action::Auto, cx, move |_,_,_| {
                failed.fetch_add(1, Ordering::SeqCst);
                Err(resona_library::Error::Connection)
            });
            ensure!(app.archive.busy() && app.archive.last_attempt!=Some(previous));
            app.archive.active.take();
            let abandoned=attempts.clone();
            app.submit_sync_with(Action::Auto,cx,move|connection,snapshot,_|{
                // A successful network operation may complete after the UI
                // owner is gone. Its staged pull must not be committed.
                let ready = connection.send(&mut abandoned_archive, snapshot)?;
                assert!(matches!(ready, Outcome::Transfer(_)));
                abandoned.fetch_add(1,Ordering::SeqCst);
                Ok(ready)
            });
            ensure!(app.archive.busy() && app.archive.last_attempt!=Some(previous));
            // Simulate closing the owner before the result is delivered, then
            // immediately reconnect and verify only the new result is applied.
            app.archive.active.take();
            app.submit_sync_with(Action::Manual,cx,move|connection,snapshot,_|{
                attempts.fetch_add(1,Ordering::SeqCst);
                connection.send(&mut Mock::default(),snapshot)
            });
            ensure!(app.archive.busy());
            app.submit_sync_with(Action::Auto,cx,|_,_,_|panic!("concurrent duplicate sync"));
            app.profile.library.update(&capture,json!({"recordingNotes":"edited during transfer"}))?;
            app.profile.library.discard_draft(&capture)?;
            app.media=Default::default();
            app.compact=Default::default();
            Ok(())
        })?;
        win.draw(cx).clear(cx);
        Ok(())
    }

    fn check_options_and_footer(root: &Entity<Resona>, cx: &App) -> Result<()> {
        let control = |id, index| {
            root.read(cx)
                .appearance
                .observed_bounds(id, index)
                .with_context(|| format!("missing {id} #{index}"))
        };
        let period = control("archive-options", 0)?;
        let audio = control("archive-options", 1)?;
        let guide = control("archive-footer", 0)?;
        let actions = control("archive-footer", 1)?;
        let probe = control("archive-actions", 0)?;
        let apply = control("archive-actions", 1)?;
        let audio_toggle = control("archive-audio", 1)?;
        let repo = control("archive-fields", 0)?;
        let token = control("archive-fields", 1)?;
        let same_row = |first: gpui::Bounds<gpui::Pixels>, second: gpui::Bounds<gpui::Pixels>| {
            let height = px(crate::settings::ACTION_HEIGHT);
            first.right() <= second.left()
                && first.center().y == second.center().y
                && first.size.height == height
                && second.size.height == height
        };
        ensure!(
            same_row(period, audio),
            "archive options wrap: {period:?} {audio:?}"
        );
        ensure!(
            same_row(guide, actions) && same_row(probe, apply),
            "archive buttons wrap: {guide:?} {probe:?} {apply:?}"
        );
        ensure!(
            (period.left() - repo.left()).abs() <= px(1.)
                && (audio_toggle.right() - token.right()).abs() <= px(1.)
                && (guide.left() - repo.left()).abs() <= px(1.)
                && (apply.right() - token.right()).abs() <= px(1.),
            "archive options and buttons do not align with form edges"
        );
        Ok(())
    }

    fn select_archive_and_interval(
        root: &Entity<Resona>,
        win: &mut Window,
        cx: &mut App,
    ) -> Result<()> {
        let control = |cx: &App, id, index| {
            root.read(cx)
                .appearance
                .observed_bounds(id, index)
                .with_context(|| format!("missing {id} #{index}"))
        };
        let option = |cx: &App, index| -> Result<_> {
            let scroll = &root.read(cx).archive.cursor.scroll;
            let mut item = scroll
                .bounds_for_item(index)
                .context("missing archive option")?;
            item.origin += scroll.offset();
            Ok(item)
        };
        let click = |position, win: &mut Window, cx: &mut App| {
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
        };
        let area = win.viewport_size();
        let position = point(crate::settings::inset(area.width) - px(6.), px(215.));
        let scroll_to = |id, target, win: &mut Window, cx: &mut App| -> Result<()> {
            let delta = target - control(cx, id, 0)?.center().y;
            win.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.), delta)),
                    ..Default::default()
                }),
                cx,
            );
            win.draw(cx).clear(cx);
            Ok(())
        };
        use crate::Language::{En, Ru};
        fn settle_menu(win: &mut gpui::Window, cx: &mut gpui::App) {
            let delay = std::time::Duration::from_millis(250);
            std::thread::sleep(delay);
            win.draw(cx).clear(cx);
        }
        for (language, theme, glass, existing) in [
            (Ru, "dark", false, true),
            (Ru, "light", true, false),
            (En, "dark", true, true),
            (En, "light", false, false),
            (Ru, "dark", false, true),
        ] {
            root.update(cx, |app, cx| -> Result<()> {
                app.lang = language;
                app.profile
                    .library
                    .update_settings(json!({"theme":theme, "glass":glass}))?;
                cx.notify();
                Ok(())
            })?;
            win.draw(cx).clear(cx);
            let compact = area.width < px(560.);
            if !compact {
                check_options_and_footer(root, cx)?;
            }
            let above = compact;
            scroll_to(
                "archive-header",
                if above {
                    area.height - px(64.)
                } else {
                    px(170.)
                },
                win,
                cx,
            )?;
            // The previous menu's exit and the segment thumb must finish
            // before sampling background contrast, also without PNG output.
            #[cfg(all(windows, feature = "gpu-probe"))]
            settle_menu(win, cx);
            let provider = control(cx, "archive-header", 0)?;
            let action = control(cx, "archive-header", 1)?;
            ensure!(
                provider.center().y == action.center().y
                    && provider.size.height == action.size.height
                    && provider.right() < action.left()
                    && action.right() < area.width,
                "provider {provider:?}, action {action:?}"
            );
            ensure!(root.read(cx).archive.draft.existing == existing);
            #[cfg(all(windows, feature = "gpu-probe"))]
            let before = win.render_to_image()?;
            #[cfg(all(windows, feature = "gpu-probe"))]
            if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                let name = if existing { "connect" } else { "create" };
                let width = if compact { "-compact" } else { "" };
                before.save(std::path::PathBuf::from(output).join(format!(
                    "archive-{}-{theme}-{name}{width}.png",
                    language.code()
                )))?;
            }
            click(provider.center(), win, cx);
            ensure!(root.read(cx).archive.picker == Some(Picker::Provider));
            // Measure the settled anchor gap, not the first frame of the reveal.
            settle_menu(win, cx);
            let first = option(cx, 0)?;
            let choice = option(cx, 1)?;
            let gap = if above {
                provider.top() - choice.bottom()
            } else {
                first.top() - provider.bottom()
            };
            ensure!(
                (gap - px(9.)).abs() <= px(1.),
                "detached dropdown: {provider:?} {first:?} {choice:?}"
            );
            ensure!(choice.right() <= area.width && choice.bottom() < area.height);
            #[cfg(all(windows, feature = "gpu-probe"))]
            {
                let frame = win.render_to_image()?;
                if glass && !above {
                    // Between the provider name and its check, sample the same
                    // text before opening and after the popup has fully opened.
                    let scale = win.scale_factor();
                    let y = (f32::from(first.top() + px(13.)) * scale).round() as u32;
                    let spread = |image: &image::RgbaImage| {
                        let row = (61..99).map(|dx| {
                            let x =
                                (f32::from(first.left() + px(dx as f32)) * scale).round() as u32;
                            image.get_pixel(x, y)[0]
                        });
                        row.clone().max().unwrap() - row.min().unwrap()
                    };
                    let (under, over) = (spread(&before), spread(&frame));
                    ensure!(
                        under > 48 && over < 24,
                        "archive menu contrast before {under}, after {over}"
                    );
                }
                if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                    let width = if compact { "-compact" } else { "" };
                    frame.save(std::path::PathBuf::from(output).join(format!(
                        "archive-{}-{theme}-menu{width}.png",
                        language.code()
                    )))?;
                }
            }
            if existing {
                let focus = win
                    .focused(cx)
                    .context("provider trigger did not take focus")?;
                ensure!(win.dispatch_keystroke(Keystroke::parse("down")?, cx));
                win.draw(cx).clear(cx);
                ensure!(
                    root.read(cx).archive.cursor.index == 1 && !root.read(cx).archive.draft.cloud
                );
                ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
                win.draw(cx).clear(cx);
                ensure!(
                    root.read(cx).archive.picker.is_none() && !root.read(cx).archive.draft.cloud
                );
                ensure!(focus.is_focused(win), "Escape moved focus off the provider");
                click(provider.center(), win, cx);
                click(provider.center(), win, cx);
                ensure!(root.read(cx).archive.picker.is_none());
                click(provider.center(), win, cx);
                win.dispatch_keystroke(Keystroke::parse("tab")?, cx);
                win.draw(cx).clear(cx);
                ensure!(
                    root.read(cx).archive.picker.is_none() && !focus.is_focused(win),
                    "Tab left the provider dropdown active"
                );
                win.dispatch_keystroke(Keystroke::parse("shift-tab")?, cx);
                win.draw(cx).clear(cx);
                ensure!(
                    focus.is_focused(win),
                    "Shift+Tab did not return to the provider"
                );
                click(provider.center(), win, cx);
                settle_menu(win, cx);
            }
            click(choice.center(), win, cx);
            ensure!(root.read(cx).archive.picker.is_none() && root.read(cx).archive.draft.cloud);
            let current = control(cx, "archive-header", 0)?;
            click(current.center(), win, cx);
            ensure!(win.dispatch_keystroke(Keystroke::parse("home")?, cx));
            win.draw(cx).clear(cx);
            let keystroke = Keystroke::parse("enter")?;
            ensure!(win.dispatch_keystroke(keystroke.clone(), cx));
            win.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
            win.draw(cx).clear(cx);
            ensure!(root.read(cx).archive.picker.is_none() && !root.read(cx).archive.draft.cloud);
            let modes = control(cx, "archive-header", 1)?;
            let target = modes.left() + modes.size.width * if existing { 0.75 } else { 0.25 };
            click(point(target, modes.center().y), win, cx);
            ensure!(root.read(cx).archive.draft.existing != existing);
            ensure!(root.read(cx).archive.picker.is_none());
            if compact {
                click(
                    point(action.left() + action.size.width * 0.25, action.center().y),
                    win,
                    cx,
                );
                ensure!(root.read(cx).archive.draft.existing);
                return Ok(());
            }
        }
        ensure!(!root.read(cx).archive.draft.existing);
        root.update(cx, |app, cx| {
            let d = &app.archive.draft;
            d.repo.update(cx, |field, cx| {
                field.set_value("Example/Private".into(), cx)
            });
            d.token.update(cx, |field, cx| {
                field.set_value("SYNTHETIC_GITHUB_TOKEN".into(), cx)
            });
        });
        win.draw(cx).clear(cx);
        for (key, existing) in [("left", true), ("right", false)] {
            ensure!(win.dispatch_keystroke(Keystroke::parse(key)?, cx));
            win.draw(cx).clear(cx);
            let d = &root.read(cx).archive.draft;
            ensure!(
                d.existing == existing
                    && d.repo.read(cx).value() == "Example/Private"
                    && d.token.read(cx).value() == "SYNTHETIC_GITHUB_TOKEN"
            );
        }
        let provider = control(cx, "archive-header", 0)?;
        click(provider.center(), win, cx);
        for key in ["c", "enter"] {
            ensure!(win.dispatch_keystroke(Keystroke::parse(key)?, cx));
            win.draw(cx).clear(cx);
        }
        let d = &root.read(cx).archive.draft;
        ensure!(
            d.cloud
                && !d.existing
                && d.repo.read(cx).value().is_empty()
                && d.token.read(cx).value().is_empty()
        );
        click(control(cx, "archive-header", 0)?.center(), win, cx);
        settle_menu(win, cx);
        click(option(cx, 0)?.center(), win, cx);
        ensure!(!root.read(cx).archive.draft.cloud);
        let id = "archive-interval-select";
        scroll_to(id, px(170.), win, cx)?;
        let button = control(cx, id, 0)?;
        ensure!(
            button.size.height == px(34.)
                && button.top() >= px(90.)
                && button.bottom() < area.height - px(40.),
            "interval trigger {button:?}"
        );
        let initial = root.read(cx).archive.draft.interval;
        click(button.center(), win, cx);
        let focus = win
            .focused(cx)
            .context("interval trigger did not take focus")?;
        ensure!(
            root.read(cx).archive.picker == Some(Picker::Interval),
            "interval picker did not open"
        );
        ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
        win.draw(cx).clear(cx);
        ensure!(
            root.read(cx).archive.picker.is_none()
                && root.read(cx).archive.draft.interval == initial
        );
        ensure!(focus.is_focused(win), "Escape moved focus off the interval");
        click(button.center(), win, cx);
        settle_menu(win, cx);
        let daily = option(cx, 4)?;
        ensure!(
            daily.bottom() <= area.height && daily.right() <= area.width,
            "last option clipped: {daily:?}"
        );
        click(daily.center(), win, cx);
        ensure!(
            root.read(cx).archive.picker.is_none() && root.read(cx).archive.draft.interval == 1440
        );
        ensure!(root.read(cx).profile.library.settings()["autoSync"] == false);
        Ok(())
    }

    fn run(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
        win.draw(cx).clear(cx);
        select_archive_and_interval(root, win, cx)?;
        let mut remote = Mock::default();
        let mut github = Mock::default();
        root.update(cx, |app, cx| -> Result<()> {
            ensure!(app.can_sync() && !app.archive.busy());
            let d = &mut app.archive.draft;
            d.interval = 0;
            d.encrypted = false;
            d.repo.update(cx, |field, cx| {
                field.set_value("Example/Private".into(), cx)
            });
            d.token.update(cx, |field, cx| {
                field.set_value("SYNTHETIC_GITHUB_TOKEN".into(), cx)
            });
            let connection = Connection::draft(d, &app.profile.library, cx)?;
            let snapshot = SyncSnapshot::capture(&app.profile.library)?;
            let Outcome::Transfer(batch) = connection.send(&mut github, Some(snapshot))? else {
                anyhow::bail!("missing GitHub setup")
            };
            ensure!(!connected(app.profile.library.settings()));
            let report = batch.commit(&mut app.profile.library)?;
            app.finish_sync(Completion::Synced(report), Action::Apply, &connection, cx)?;
            let prefs = app.profile.library.settings();
            ensure!(prefs["repo"] == "example/private" && prefs["syncProvider"] == "github");
            ensure!(prefs["autoSync"] == false && prefs["syncMinutes"] == 10);
            app.confirm_disconnect(true, win, cx);
            Ok(())
        })?;
        win.draw(cx).clear(cx);
        root.update(cx, |app, cx| -> Result<()> {
            app.confirm_disconnect(false, win, cx);
            app.disconnect_archive(win, cx);
            ensure!(connected(app.profile.library.settings()));
            ensure!(app.profile.library.settings()["keys"]["token"] == "SYNTHETIC_GITHUB_TOKEN");
            app.confirm_disconnect(true, win, cx);
            app.disconnect_archive(win, cx);
            ensure!(!connected(app.profile.library.settings()) && github.0.is_some());
            // Reconnect through the default form, without choosing Create again.
            let d = &mut app.archive.draft;
            ensure!(d.existing);
            d.encrypted = false;
            d.repo
                .update(cx, |e, cx| e.set_value("Example/Private".into(), cx));
            d.token
                .update(cx, |e, cx| e.set_value("SYNTHETIC_GITHUB_TOKEN".into(), cx));
            let connection = Connection::draft(d, &app.profile.library, cx)?;
            let Outcome::Probe(found) = connection.send(&mut remote, None)? else {
                anyhow::bail!("probe wrote to empty archive");
            };
            app.finish_sync(Completion::Probe(found), Action::Test, &connection, cx)?;
            ensure!(
                app.archive.failed
                    && !connected(app.profile.library.settings())
                    && remote.0.is_none()
            );
            let before = github.0.clone();
            let Outcome::Probe(found) = connection.send(&mut github, None)? else {
                anyhow::bail!("probe wrote to existing archive");
            };
            ensure!(found && github.0 == before);
            app.change_archive(Setting::Existing, false, cx);
            let create = Connection::draft(&app.archive.draft, &app.profile.library, cx)?;
            let Outcome::Probe(found) = create.send(&mut github, None)? else {
                anyhow::bail!("new archive probe wrote data");
            };
            app.finish_sync(Completion::Probe(found), Action::Test, &create, cx)?;
            ensure!(app.archive.failed && github.0 == before);
            let snapshot = SyncSnapshot::capture(&app.profile.library)?;
            ensure!(matches!(
                create.send(&mut github, Some(snapshot)),
                Err(resona_library::Error::Changed)
            ));
            ensure!(github.0 == before && !connected(app.profile.library.settings()));
            app.change_archive(Setting::Existing, true, cx);
            let connection = Connection::draft(&app.archive.draft, &app.profile.library, cx)?;
            let snapshot = SyncSnapshot::capture(&app.profile.library)?;
            let Outcome::Transfer(batch) = connection.send(&mut github, Some(snapshot))? else {
                anyhow::bail!("could not reconnect to the existing GitHub archive");
            };
            let report = batch.commit(&mut app.profile.library)?;
            app.finish_sync(Completion::Synced(report), Action::Apply, &connection, cx)?;
            ensure!(connected(app.profile.library.settings()));
            app.confirm_disconnect(true, win, cx);
            app.disconnect_archive(win, cx);
            app.change_archive(Setting::Cloud, true, cx);
            app.change_archive(Setting::Existing, false, cx);
            let d = &mut app.archive.draft;
            ensure!(
                d.cloud
                    && d.token.read(cx).value().is_empty()
                    && d.repo.read(cx).value().is_empty()
            );
            d.interval = 0;
            d.encrypted = false;
            d.repo
                .update(cx, |e, cx| e.set_value("local-test".into(), cx));
            d.token
                .update(cx, |e, cx| e.set_value("SYNTHETIC_TOKEN".into(), cx));
            d.endpoint
                .update(cx, |e, cx| e.set_value("http://mock.invalid".into(), cx));
            ensure!(!d.valid(&app.profile.library, cx));
            d.endpoint
                .update(cx, |e, cx| e.set_value("https://mock.invalid".into(), cx));
            ensure!(d.valid(&app.profile.library, cx));
            let connection = Connection::draft(d, &app.profile.library, cx)?;
            let Outcome::Probe(exists) = connection.send(&mut remote, None)? else {
                anyhow::bail!("probe wrote data")
            };
            app.finish_sync(Completion::Probe(exists), Action::Test, &connection, cx)?;
            ensure!(!exists && remote.0.is_none() && !connected(app.profile.library.settings()));
            Ok(())
        })?;
        win.draw(cx).clear(cx);
        root.update(cx, |app, cx| -> Result<()> {
            let connection = Connection::draft(&app.archive.draft, &app.profile.library, cx)?;
            let snapshot = SyncSnapshot::capture(&app.profile.library)?;
            let Outcome::Transfer(batch) = connection.send(&mut remote, Some(snapshot))? else {
                anyhow::bail!("missing transfer")
            };
            let report = batch.commit(&mut app.profile.library)?;
            ensure!(!connected(app.profile.library.settings()));
            app.finish_sync(Completion::Synced(report), Action::Apply, &connection, cx)?;
            let p = app.profile.library.settings();
            ensure!(connected(p) && p["autoSync"] == false && p["syncProvider"] == "cloudflare");
            ensure!(app.archive.draft.token.read(cx).value().is_empty());
            let saved = resona_library::Library::open(app.profile.library.root())?;
            ensure!(
                saved.settings()["repo"] == "local-test"
                    && saved.settings()["syncEndpoint"] == "https://mock.invalid"
                    && saved.settings()["keys"]["token"] == "SYNTHETIC_TOKEN"
            );
            ensure!(matches!(
                connection.send(&mut remote, None)?,
                Outcome::Probe(true)
            ));
            Ok(())
        })?;
        win.draw(cx).clear(cx);
        #[cfg(target_os = "macos")]
        {
            let lang = root.read(cx).lang;
            let disconnect = lang.t("Отключить", "Disconnect");
            let cancel = lang.t("Отмена", "Cancel");
            let before = remote.0.clone();
            // The local transfer was injected without clicking Apply.
            root.read(cx).focus.clone().focus(win, cx);
            activate(disconnect, win, cx)?;
            ensure!(root.read(cx).archive.disconnecting);
            ensure!(root.read(cx).archive.cancel_disconnect.is_focused(win));
            activate(cancel, win, cx)?;
            ensure!(!root.read(cx).archive.disconnecting);
            ensure!(root.read(cx).archive.disconnect_button.is_focused(win));
            ensure!(connected(root.read(cx).profile.library.settings()));
            activate(disconnect, win, cx)?;
            ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
            win.draw(cx).clear(cx);
            ensure!(!root.read(cx).archive.disconnecting);
            ensure!(root.read(cx).archive.disconnect_button.is_focused(win));
            ensure!(root.read(cx).page == Page::Settings);
            ensure!(connected(root.read(cx).profile.library.settings()));
            activate(disconnect, win, cx)?;
            activate(
                lang.t("Отключить синхронизацию", "Disconnect sync"),
                win,
                cx,
            )?;
            ensure!(remote.0 == before);
            let app = root.read(cx);
            verify_disconnected(&app.profile.library)?;
            let d = &app.archive.draft;
            ensure!(d.repo.read(cx).focus_handle(cx).is_focused(win));
            ensure!(
                d.existing
                    && d.repo.read(cx).value().is_empty()
                    && d.token.read(cx).value().is_empty()
                    && d.endpoint.read(cx).value().is_empty()
            );
        }
        #[cfg(windows)]
        {
            root.update(cx, |app, cx| {
                app.disconnect_archive(win, cx);
                assert!(connected(app.profile.library.settings()));
                app.archive.disconnecting = true;
            });
            win.draw(cx).clear(cx);
            root.update(cx, |app, cx| app.disconnect_archive(win, cx));
            win.draw(cx).clear(cx);
        }
        Ok(())
    }
}
