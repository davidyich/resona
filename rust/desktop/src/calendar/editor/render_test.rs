use crate::{Page, Phase, Profile, Resona, editor};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, Keystroke, Window, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn native_calendar() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-calendar-test-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
        "--size=560x530".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({"calendarView":"week","events":[],"cliEnabled":false,"modelsReviewed":true,"onboarded":true,"listen":false}))?;
    let result = Rc::new(RefCell::new(None));
    let probe = result.clone();
    gpui_platform::application().run(move |cx| {
        editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(560.), px(530.)),
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.phase = Phase::Library;
                    app.page = Page::Calendar;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let opened = open.await;
            if let Ok(handle) = &opened {
                let window: AnyWindowHandle = (*handle).into();
                let _ = window.update(cx, |_, win, _| win.resize(size(px(560.), px(530.))));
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
            let outcome: Result<()> = async {
                let handle = opened?;
                let window: AnyWindowHandle = handle.into();
                let entity = window.update(cx, |root, win, cx| -> Result<_> {
                    let entity = root
                        .downcast::<Resona>()
                        .ok()
                        .context("missing calendar root")?;
                    navigate_calendar(&entity, win, cx)?;
                    Ok(entity)
                })??;
                resize_calendar(window, 410., cx).await?;
                window.update(cx, |_, win, cx| choose_calendar_period(&entity, win, cx))??;
                resize_calendar(window, 530., cx).await?;
                window.update(cx, |_, win, cx| edit(&entity, win, cx))??;
                // GPUI activates subscriptions and delivers emitted events at
                // update boundaries, just as between two platform inputs.
                window.update(cx, |_, win, cx| -> Result<()> {
                    ensure!(
                        win.dispatch_keystroke(Keystroke::parse("enter")?, cx),
                        "unhandled Enter"
                    );
                    Ok(())
                })??;
                window.update(cx, |_, win, cx| verify(&entity, win, cx))??;
                for _ in 0..100 {
                    if !window.update(cx, |_, _, cx| entity.read(cx).calendar.summary_busy())? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                window.update(cx, |_, _, cx| verify_summary(&entity, cx))??;
                #[cfg(feature = "gpu-probe")]
                check_tiles(window, &entity, cx).await?;
                resize_calendar(window, 410., cx).await?;
                window.update(cx, |_, win, cx| {
                    let run = verify_schedule(&entity, win, cx);
                    win.remove_window();
                    run
                })?
            }
            .await;
            *probe.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing calendar result")??;
    let reopened = Profile::load_with_args(args)?;
    let event = &reopened.library.settings()["events"][0];
    ensure!(event["title"] == "Planning", "event did not persist");
    ensure!(
        event["recurrence"]["monthDays"] == json!([5, 12, 24]),
        "repeat dates did not persist"
    );
    ensure!(
        event["exceptions"]["2026-03-05"]["title"] == "Changed",
        "override did not persist"
    );
    ensure!(
        event["exceptions"]
            .get("2026-03-12")
            .is_some_and(|v| v.is_null()),
        "cancellation did not persist"
    );
    let meeting = reopened
        .library
        .entries()
        .into_iter()
        .find(|e| e.kind == "meeting")
        .context("missing source")?;
    let notes = reopened
        .library
        .entries()
        .into_iter()
        .filter(|e| e.kind == "note")
        .collect::<Vec<_>>();
    ensure!(
        notes.len() == 1
            && notes[0].extra["summarySources"] == json!([meeting.id])
            && notes[0].extra["dayKey"] == "2026-03-05",
        "summary did not persist"
    );
    ensure!(
        reopened.library.settings()["schedules"]["weekly"]["enabled"] == true,
        "schedule did not persist"
    );
    Ok(())
}

async fn resize_calendar(
    window: AnyWindowHandle,
    height: f32,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    let target = size(px(560.), px(height));
    window.update(cx, |_, win, _| win.resize(target))?;
    for _ in 0..50 {
        if window.update(cx, |_, win, _| {
            let actual = win.viewport_size();
            (actual.width - target.width).abs() <= px(1.)
                && (actual.height - target.height).abs() <= px(1.)
        })? {
            return Ok(());
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    anyhow::bail!("calendar viewport did not resize to {target:?}")
}

fn navigate_calendar(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let monday = "2026-03-02".parse()?;
    let sunday = "2026-03-08".parse()?;
    root.update(cx, |app, cx| {
        app.calendar.navigate(monday);
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let axis = |cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds("calendar-axis", 8)
            .context("missing hour label")
    };
    let left = axis(cx)?.left();
    root.update(cx, |app, cx| {
        app.calendar.navigate(sunday);
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let app = root.read(cx);
    let sunday_column = app
        .appearance
        .observed_bounds("calendar-week-header", 6)
        .context("missing Sunday column")?;
    ensure!(
        app.calendar.horizontal.offset().x < px(0.)
            && sunday_column.right() <= app.calendar.horizontal.bounds().right() + px(1.),
        "selected Sunday is outside the visible week"
    );
    ensure!(
        (axis(cx)?.left() - left).abs() <= px(1.),
        "hours moved sideways with day columns"
    );
    root.update(cx, |app, cx| {
        app.calendar.navigate("2026-01-31".parse().unwrap());
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let trigger = root
        .read(cx)
        .calendar
        .date_focus
        .get()
        .context("missing date button")?
        .clone();
    trigger.focus(win, cx);
    win.draw(cx).clear(cx);
    for key in ["enter", "pagedown", "home", "end", "enter"] {
        press(key, win, cx)?;
    }
    let app = root.read(cx);
    ensure!(
        app.calendar.day.to_string() == "2026-03-01"
            && app.calendar.picker.is_none()
            && trigger.is_focused(win),
        "keyboard date selection ended on {}, picker {:?}, trigger focus {}",
        app.calendar.day,
        app.calendar.picker,
        trigger.is_focused(win)
    );
    Ok(())
}

fn press(key: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
    let keystroke = Keystroke::parse(key)?;
    win.dispatch_keystroke(keystroke.clone(), cx);
    win.dispatch_event(
        gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
        cx,
    );
    win.draw(cx).clear(cx);
    Ok(())
}

fn choose_calendar_period(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    use crate::objects::test_click;
    #[cfg(feature = "gpu-probe")]
    let images = std::env::var_os("RESONA_PROBE_OUTPUT").map(std::path::PathBuf::from);
    root.update(cx, |app, cx| {
        app.calendar.navigate("2024-01-31".parse().unwrap());
        #[cfg(feature = "gpu-probe")]
        if images.is_some() {
            app.save_setting(json!({"theme":"light","glass":true}), cx);
        }
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let trigger = root
        .read(cx)
        .calendar
        .date_anchor
        .get()
        .context("missing date trigger")?;
    click_at(trigger.center(), win, cx);
    let position = |index, cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds("date-picker-controls", index)
            .context("missing date picker heading")
    };
    let before = position(1, cx)?;
    let last_date = |cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds("date-picker-last-week", 6)
            .context("missing last week of the date picker")
    };
    let last_week = last_date(cx)?;
    ensure!(
        last_week.bottom() + px(12.) <= win.viewport_size().height - px(30.),
        "the date picker extends below the status row: {last_week:?}"
    );
    test_click(root, "date-picker-controls", 1, win, cx)?;
    win.draw(cx).clear(cx);
    let month_options = root
        .read(cx)
        .appearance
        .observed_bounds("calendar-month-options", 0)
        .context("month list did not open")?;
    ensure!(
        position(1, cx)? == before
            && last_date(cx)? == last_week
            && month_options.top() >= before.bottom()
            && month_options.bottom() <= win.viewport_size().height,
        "month list shifted the parent or escaped the window: {month_options:?}"
    );
    #[cfg(feature = "gpu-probe")]
    if let Some(dir) = &images {
        ensure!(
            root.read(cx).palette.glass,
            "month list must use glass for the probe"
        );
        capture_period(win, cx, &dir.join("calendar-picker-month.png"))?;
    }
    press("down", win, cx)?;
    press("enter", win, cx)?;
    let check = |expected: &str, cx: &App| -> Result<()> {
        let calendar = &root.read(cx).calendar;
        ensure!(
            calendar.day.to_string() == "2024-01-31"
                && calendar
                    .picker
                    .is_some_and(|date| date.to_string() == expected)
                && !calendar.period_picker.is_open(),
            "expected date picker at {expected}, got {:?}",
            calendar.picker
        );
        Ok(())
    };
    check("2024-02-29", cx)?;
    press("enter", win, cx)?;
    ensure!(
        root.read(cx).calendar.period_picker.is_open(),
        "month trigger lost focus"
    );
    press("escape", win, cx)?;
    check("2024-02-29", cx)?;

    #[cfg(feature = "gpu-probe")]
    if images.is_some() {
        root.update(cx, |app, cx| app.save_setting(json!({"theme":"dark"}), cx));
        win.draw(cx).clear(cx);
    }
    test_click(root, "date-picker-controls", 2, win, cx)?;
    win.draw(cx).clear(cx);
    let years = root
        .read(cx)
        .appearance
        .observed_bounds("calendar-year-options", 0)
        .context("year list did not open")?;
    ensure!(
        years.bottom() <= win.viewport_size().height,
        "year list escaped the window"
    );
    #[cfg(feature = "gpu-probe")]
    if let Some(dir) = &images {
        ensure!(
            root.read(cx).palette.glass,
            "year list must use glass for the probe"
        );
        capture_period(win, cx, &dir.join("calendar-picker-year.png"))?;
    }
    press("down", win, cx)?;
    press("enter", win, cx)?;
    check("2025-02-28", cx)?;
    press("enter", win, cx)?;
    ensure!(
        root.read(cx).calendar.period_picker.is_open(),
        "year trigger lost focus"
    );

    click_at(trigger.center(), win, cx);
    check("2025-02-28", cx)?;
    press("enter", win, cx)?;
    ensure!(
        root.read(cx).calendar.period_picker.is_open(),
        "outside click lost year trigger focus"
    );
    press("escape", win, cx)?;
    press("escape", win, cx)?;
    ensure!(
        root.read(cx).calendar.picker.is_none(),
        "second Escape left the date picker open"
    );
    #[cfg(feature = "gpu-probe")]
    if images.is_some() {
        root.update(cx, |app, cx| {
            app.save_setting(json!({"theme":"system","glass":false}), cx)
        });
    }
    Ok(())
}

#[cfg(feature = "gpu-probe")]
fn capture_period(win: &mut Window, cx: &mut App, path: &std::path::Path) -> Result<()> {
    // Let the shared 160ms color transition finish before saving the frame.
    std::thread::sleep(std::time::Duration::from_millis(200));
    win.draw(cx).clear(cx);
    win.render_to_image()?.save(path)?;
    Ok(())
}

fn edit(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    let scroll = &root.read(cx).calendar.scroll;
    let bounds = scroll.bounds();
    ensure!(
        bounds.size.width > px(600.)
            && bounds.size.height > px(150.)
            && bounds.size.height < px(530.),
        "weekly calendar viewport {bounds:?}"
    );
    ensure!(scroll.max_offset().y > px(1000.), "missing 24-hour scroll");
    root.update(cx, |app, cx| {
        app.calendar.navigate("2026-03-05".parse().unwrap());
        app.open_calendar_event(None, win, cx);
    });
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| {
        let draft = app.calendar.editor.as_mut().unwrap();
        draft
            .fields
            .title
            .update(cx, |field, cx| field.set_value("Planning".to_owned(), cx));
        draft.frequency = "monthly".into();
        draft.month_days = Some(vec![5, 12, 24]);
        cx.notify();
    });
    for lang in [crate::Language::En, crate::Language::Ru] {
        for theme in ["dark", "light"] {
            root.update(cx, |app, cx| {
                app.lang = lang;
                app.save_setting(json!({"theme":theme}), cx);
            });
            win.draw(cx).clear(cx);
            let observed = &root.read(cx).appearance;
            observed.check_controls("calendar-toolbar", win, 36., 4)?;
            observed.check_controls("calendar-actions", win, 36., 2)?;
        }
    }
    Ok(())
}

fn verify(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    ensure!(
        !root.read(cx).calendar.has_editor(),
        "event dialog remained open after Enter, {:?}",
        root.read(cx)
            .calendar
            .editor
            .as_ref()
            .and_then(|e| e.error.clone())
    );
    let tz = jiff::tz::TimeZone::system();
    let items = root
        .read(cx)
        .calendar_items("2026-03-01".parse()?, "2026-04-01".parse()?, &tz);
    ensure!(
        items.len() == 3,
        "expected three occurrences, got {}",
        items.len()
    );
    for (index, item) in items.iter().take(2).enumerate() {
        root.update(cx, |app, cx| app.open_calendar_event(Some(item), win, cx));
        win.draw(cx).clear(cx);
        root.read(cx)
            .appearance
            .check_controls("calendar-actions", win, 36., 3)?;
        root.update(cx, |app, cx| {
            let edit = app.calendar.editor.as_mut().unwrap();
            if index == 0 {
                edit.fields
                    .title
                    .update(cx, |field, cx| field.set_value("Changed".to_owned(), cx));
            } else {
                edit.confirm = true;
            }
            app.commit_calendar_event(index == 1, win, cx);
        });
        win.draw(cx).clear(cx);
    }
    let new_items = root
        .read(cx)
        .calendar_items("2026-03-01".parse()?, "2026-04-01".parse()?, &tz);
    ensure!(
        new_items.len() == 2 && new_items.iter().any(|item| item.title == "Changed"),
        "exception not applied"
    );
    root.update(cx, |app, cx| {
        app.profile
            .library
            .update_settings(json!({"calendarView":"day","theme":"dark"}))
            .unwrap();
        app.lang = crate::style::Language::En;
        app.calendar.navigate("2026-03-05".parse().unwrap());
        app.calendar.picker = Some(app.calendar.day);
        cx.notify();
    });
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).calendar.scroll.bounds().size.width < px(560.),
        "single day column was not resized"
    );
    root.update(cx, |app, cx| -> Result<()> {
        let mut meeting = resona_library::Entry::new("meeting", "Release review");
        meeting.notes = "Final revision".into();
        meeting.created_at = crate::calendar::midnight(&tz, app.calendar.day) + 32_400_000;
        // Cross the 10:00 grid line well below the title and time.
        meeting.duration = 85. * 60_000.;
        meeting.status = "ready".into();
        app.profile.library.put(meeting)?;
        app.calendar.picker = None;
        cx.notify();
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    root.read(cx)
        .appearance
        .check_controls("calendar-toolbar", win, 36., 5)?;
    click_summary(root, win, cx)?;
    ensure!(
        root.read(cx).calendar.summary_busy(),
        "click did not start a summary"
    );
    root.update(cx, |app, cx| app.summarize_day(false, cx));
    Ok(())
}

fn click_summary(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let position = root
        .read(cx)
        .appearance
        .observed_bounds("summary-trigger", 0)
        .context("missing summary button")?
        .center();
    click_at(position, win, cx);
    Ok(())
}

fn click_at(position: gpui::Point<gpui::Pixels>, win: &mut Window, cx: &mut App) {
    use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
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

fn verify_summary(root: &Entity<Resona>, cx: &mut App) -> Result<()> {
    let app = root.read(cx);
    ensure!(!app.calendar.summary_busy(), "summary did not complete");
    let id = app
        .current
        .as_deref()
        .with_context(|| format!("summary did not open: {:?}", app.error))?;
    let note = app.profile.library.get(id).context("missing summary")?;
    ensure!(
        note.notes == "09:00 AM  Release review\nFinal revision",
        "unexpected summary {:?}",
        note.notes
    );
    root.update(cx, |app, cx| {
        app.current = None;
        cx.notify();
    });
    Ok(())
}

fn verify_schedule(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    click_summary(root, win, cx)?;
    ensure!(
        root.read(cx).calendar.summary_menu,
        "summary actions did not open"
    );
    root.update(cx,|app,cx|->Result<()>{
        app.close_calendar_overlay(win,cx);
        app.profile.library.update_settings(json!({"modelsReviewed":false,"assistantEnabled":false,"provider":"openai","models":{"openai":"gpt-5"}}))?;
        app.open_settings(crate::settings::Tab::Analysis,cx);
        app.edit_summary_schedule("weekly",win,cx);
        app.save_summary_schedule(cx);
        ensure!(app.calendar.has_editor(),"missing provider key should block initial save");
        Ok(())
    })?;
    crate::calendar::schedules::render_test::verify_selectors(root, win, cx)?;
    root.update(cx, |app, cx| -> Result<()> {
        app.profile
            .library
            .update_settings(json!({"keys":{"openai":"offline-fixture"}}))?;
        app.save_summary_schedule(cx);
        ensure!(
            !app.calendar.has_editor(),
            "failed to save valid weekly schedule"
        );
        let s = &app.profile.library.settings()["schedules"]["weekly"];
        ensure!(
            s["model"] == "gpt-5"
                && s["enabled"] == true
                && s["weekday"] == 0
                && s["effort"] == "high"
                && s["time"] == "18:00"
                && s["since"].as_i64().is_some_and(|n| n > 0),
            "bad schedule"
        );
        Ok(())
    })?;
    crate::calendar::schedules::render_test::verify_edit_spacing(root, win, cx)
}

#[cfg(feature = "gpu-probe")]
async fn check_tiles(
    window: AnyWindowHandle,
    root: &Entity<Resona>,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    let ids = window.update(cx, |_, win, cx| tile_matrix(root, win, cx))??;
    #[cfg(feature = "dock-filter")]
    {
        use crate::appearance::HINT_FRAME;
        // Start a fresh hover after the color matrix has settled. The final
        // capture may already have consumed the tooltip's first paint.
        window.update(cx, |_, win, cx| -> Result<()> {
            let target = root
                .read(cx)
                .appearance
                .observed_bounds("calendar-marks", 1)
                .context("missing all-day note")?
                .center();
            for position in [gpui::point(px(2.), px(2.)), target] {
                win.dispatch_event(
                    gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position,
                        ..Default::default()
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
            }
            Ok(())
        })??;
        HINT_FRAME.take();
        for _ in 0..100 {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(20))
                .await;
            window.update(cx, |_, win, cx| {
                win.simulate_next_frame(cx);
                win.draw(cx).clear(cx);
            })?;
            if HINT_FRAME.get().is_some() {
                break;
            }
        }
        let hint = HINT_FRAME
            .take()
            .context("missing tooltip on icon-only all-day note")?;
        window.update(cx, |_, win, _| -> Result<()> {
            ensure!(
                hint.right() <= win.viewport_size().width && hint.left() >= px(0.),
                "clipped tooltip {hint:?}"
            );
            if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                win.render_to_image()?
                    .save(std::path::PathBuf::from(dir).join("calendar-hint.png"))?;
            }
            Ok(())
        })??;
    }
    window.update(cx, |_, _, cx| {
        root.update(cx, |app, cx| -> Result<()> {
            for id in ids {
                app.profile.library.remove(&id)?;
            }
            app.lang = crate::Language::En;
            app.save_setting(json!({"calendarView":"day","glass":false}), cx);
            Ok(())
        })
    })?
}

#[cfg(feature = "gpu-probe")]
fn tile_matrix(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<Vec<String>> {
    use gpui::{MouseMoveEvent, PlatformInput, point};
    let mut ids = Vec::new();
    root.update(cx, |app, _| -> Result<()> {
        for title in ["Длинное название заметки к встрече", "Итоги недели"]
        {
            let mut note = resona_library::Entry::new("note", title);
            note.extra.insert("dayKey".into(), json!("2026-03-05"));
            ids.push(note.id.clone());
            app.profile.library.put(note)?;
        }
        Ok(())
    })?;
    for mode in ["day", "week"] {
        for theme in ["light", "dark"] {
            for glass in [false, true] {
                root.update(cx, |app, cx| {
                    app.lang = if glass {
                        crate::Language::Ru
                    } else {
                        crate::Language::En
                    };
                    app.save_setting(json!({"calendarView":mode,"theme":theme,"glass":glass}), cx);
                    app.calendar.navigate(app.calendar.day);
                });
                win.draw(cx).clear(cx);
                let app = root.read(cx);
                ensure!(app.palette.glass == glass, "wrong calendar material");
                let marks = (0..3)
                    .map(|i| {
                        app.appearance
                            .observed_bounds("calendar-marks", i)
                            .context("missing all-day note")
                    })
                    .collect::<Result<Vec<_>>>()?;
                for pair in marks.windows(2) {
                    ensure!(
                        pair[0].top() == pair[1].top()
                            && pair[0].right() < pair[1].left()
                            && pair[0].size.height == px(28.),
                        "bad all-day layout {marks:?}"
                    );
                }
                let meeting = app
                    .appearance
                    .observed_bounds("calendar-meeting", 0)
                    .context("missing meeting")?;
                let event = app
                    .appearance
                    .observed_bounds("calendar-titled-event", 0)
                    .context("calendar event lost its title")?;
                if mode == "week" {
                    ensure!(
                        meeting.size.width >= px(19.)
                            && meeting.size.width < px(24.)
                            && event.size.width >= px(48.)
                            && event.right() < meeting.left(),
                        "event {event:?} recording {meeting:?}"
                    );
                }
                let capture =
                    |position, state: &str, win: &mut Window, cx: &mut App| -> Result<_> {
                        win.dispatch_event(
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position,
                                ..Default::default()
                            }),
                            cx,
                        );
                        win.draw(cx).clear(cx);
                        // Compare the resting colors at the ends of the
                        // transition, including after a theme change.
                        if !resona_platform::preferences::current().reduce_motion {
                            std::thread::sleep(std::time::Duration::from_millis(180));
                            win.draw(cx).clear(cx);
                        }
                        let image = win.render_to_image()?;
                        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                            image
                                .save(std::path::PathBuf::from(dir).join(format!(
                                    "calendar-{mode}-{theme}-{glass}-{state}.png"
                                )))?;
                        }
                        Ok(image)
                    };
                let idle = capture(point(px(2.), px(2.)), "idle", win, cx)?;
                for (name, bounds) in [("meeting", meeting), ("summary", marks[1])] {
                    let hover = capture(bounds.center(), name, win, cx)?;
                    let scale = win.scale_factor();
                    #[cfg(feature = "dock-filter")]
                    if glass && name == "meeting" {
                        let grid = f32::from(bounds.top()) + crate::calendar::HOUR;
                        let contrast = |image: &image::RgbaImage, x: gpui::Pixels| {
                            let x = (f32::from(x) * scale) as u32;
                            let rows = ((grid - 4.) * scale) as u32..((grid + 4.) * scale) as u32;
                            let samples = rows.map(|y| image.get_pixel(x, y)[0]);
                            samples.clone().max().unwrap() - samples.min().unwrap()
                        };
                        for frame in [&idle, &hover] {
                            let outside = contrast(frame, bounds.left() - px(2.));
                            let inside = contrast(frame, bounds.center().x);
                            ensure!(
                                outside > 6 && inside < 5,
                                "grid through {mode} {theme} meeting: outside={outside}, inside={inside}"
                            );
                        }
                    }
                    let x = (f32::from(bounds.left() + px(3.)) * scale) as u32;
                    let y = (f32::from(bounds.center().y) * scale) as u32;
                    let a = idle.get_pixel(x, y).0;
                    let b = hover.get_pixel(x, y).0;
                    eprintln!("{mode} {theme} glass={glass} {name} {bounds:?} {a:?} -> {b:?}");
                    let delta = i16::from(b[0]) - i16::from(a[0]);
                    let strength = if theme == "dark" { delta } else { -delta };
                    ensure!(
                        (7..=24).contains(&strength),
                        "wrong hover direction or contrast for {name}"
                    );
                    let translucent = glass && (name == "summary" || cfg!(feature = "dock-filter"));
                    ensure!(
                        (a[3] < 255 && b[3] < 255) == translucent,
                        "wrong opacity for {name}"
                    );
                }
            }
        }
    }
    Ok(ids)
}
