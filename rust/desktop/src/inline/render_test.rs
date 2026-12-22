use super::Field;
use crate::{Profile, Resona, editor, setup::Phase};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, EntityInputHandler, Focusable, KeyUpEvent, Keystroke,
    MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Window, WindowBounds, WindowOptions,
    point, prelude::*, px, size,
};
use resona_library::Entry;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "uses an isolated hidden GPUI window with D3D11"]
fn native_inline() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
        "--size=560x410".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.phase = Phase::Library;
    profile
        .library
        .update_settings(json!({"listen":false,"cliEnabled":false,"autoSync":false}))?;
    let mut e = Entry::new(
        "meeting",
        "Договорились о встрече в следующий четверг. Prototype review",
    );
    e.description = Some("Заметка о встрече".into());
    e.status = "ready".into();
    let start = jiff::civil::date(2025, 2, 21)
        .at(15, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())?
        .timestamp()
        .as_millisecond();
    e.created_at = start;
    e.extra.insert("endedAt".into(), json!(start + 123400));
    e.segments = serde_json::from_value(
        json!([{"channel":"mic","start":50,"end":3900,"text":"First phrase.","speaker":"A"}]),
    )?;
    let saved_id = e.id.clone();
    let id = e.id.clone();
    profile.library.put(e)?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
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
            move |win, cx| {
                cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.current = Some(id);
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let opened = open.await;
            if let Ok(handle) = &opened {
                let window: AnyWindowHandle = (*handle).into();
                let _ = window.update(cx, |_, win, _| win.resize(size(px(560.), px(410.))));
                for _ in 0..50 {
                    if window
                        .update(cx, |_, win, _| win.viewport_size().width == px(560.))
                        .unwrap_or(false)
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
            }
            *out.borrow_mut() = Some(opened.and_then(|handle| {
                let window: AnyWindowHandle = handle.into();
                for step in 0..19 {
                    window.update(cx, |root, win, cx| {
                        let entity = root.downcast::<Resona>().ok().context("missing root")?;
                        exercise(step, &entity, win, cx)
                    })??;
                }
                window.update(cx, |_, win, _| win.remove_window())
            }));
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing native result")??;
    let profile = Profile::load_with_args(args)?;
    let entry = profile.library.get(&saved_id).context("entry missing")?;
    let changed = jiff::civil::date(2025, 2, 22)
        .at(16, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::system())?
        .timestamp()
        .as_millisecond();
    ensure!(entry.created_at == changed && entry.extra["endedAt"] == changed + 123400);
    ensure!(entry.title == "План" && entry.extra["titleSource"] == "manual");
    ensure!(entry.notes == "concurrent edit");
    ensure!(
        entry.description.as_deref() == Some("Заметка о встрече в пятницу")
            && entry.extra["descriptionSource"] == "manual"
    );
    ensure!(
        entry.segments[0].text == "Second phrase."
            && entry.segments[0].extra["speaker"] == "A"
            && entry.segments[0].start == 50.
    );
    Ok(())
}

fn exercise(step: usize, root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let edit = |field, win: &mut Window, cx: &mut App| -> Result<_> {
        root.update(cx, |app, cx| app.start_inline(field, None, win, cx));
        win.draw(cx).clear(cx);
        Ok(root
            .read(cx)
            .inline
            .as_ref()
            .context("no draft")?
            .editor
            .clone())
    };
    let measure =
        |field: &Entity<editor::Editor>, cx: &App, expected_leading: f32| -> Result<usize> {
            let (bounds, rows, leading) = field.read(cx).dimensions().context("no text layout")?;
            println!("{bounds:?} {rows} rows at {leading:?}");
            ensure!(leading == px(expected_leading) && rows > 0);
            ensure!(bounds.size.width > px(440.) && bounds.size.width <= px(505.));
            ensure!(
                bounds.size.height == leading * rows,
                "text clipped or empty line left over"
            );
            Ok(rows)
        };
    let press = |key: &'static str, win: &mut Window, cx: &mut App| -> Result<()> {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled {key}"
        );
        win.draw(cx).clear(cx);
        Ok(())
    };
    let click = |x: f32, y: f32, win: &mut Window, cx: &mut App| {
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
    };
    win.draw(cx).clear(cx);
    let active = |cx: &App| {
        root.read(cx)
            .inline
            .as_ref()
            .map(|d| d.editor.clone())
            .context("no field")
    };
    let saved = |cx: &App| -> Result<Entry> {
        let app = root.read(cx);
        let id = app.current.as_deref().context("missing current")?;
        app.profile
            .library
            .get(id)
            .cloned()
            .context("entry missing")
    };
    match step {
        0 => {
            click(160., 126., win, cx);
            let draft = root.read(cx).inline.as_ref().context("no title editor")?;
            ensure!(draft.field == Field::Title && draft.trigger.is_some());
        }
        1 => {
            let title = active(cx)?;
            let original = title.read(cx).value().to_owned();
            ensure!(measure(&title, cx, 42.)? > 1);
            title.update(cx, |field, cx| {
                field.replace_text_in_range(None, "План встречи", win, cx)
            });
            win.draw(cx).clear(cx);
            ensure!(measure(&title, cx, 42.)? == 1);
            press("ctrl-z", win, cx)?;
            ensure!(title.read(cx).value() == original);
            press("ctrl-y", win, cx)?;
            ensure!(title.read(cx).value() == "План встречи");
            let id = saved(cx)?.id;
            root.update(cx, |app, _| {
                app.profile
                    .library
                    .update(&id, json!({"notes":"concurrent edit"}))
            })?;
            press("enter", win, cx)?;
        }
        2 => {
            ensure!(root.read(cx).inline.is_none(), "enter did not save");
            let entry = saved(cx)?;
            ensure!(
                entry.title == "План встречи"
                    && entry.extra["titleSource"] == "manual"
                    && entry.notes == "concurrent edit"
            );
            let trigger = win.focused(cx).context("no restored title focus")?;
            let keystroke = Keystroke::parse("space")?;
            win.dispatch_keystroke(keystroke.clone(), cx);
            ensure!(root.read(cx).inline.is_none(), "activated on key down");
            win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            win.draw(cx).clear(cx);
            let draft = root
                .read(cx)
                .inline
                .as_ref()
                .context("no keyboard editor")?;
            ensure!(draft.field == Field::Title && draft.trigger.as_ref() == Some(&trigger));
        }
        3 => {
            active(cx)?.update(cx, |field, cx| field.set_value("Отменить".into(), cx));
            press("escape", win, cx)?;
        }
        4 => {
            ensure!(root.read(cx).inline.is_none() && saved(cx)?.title == "План встречи");
            edit(Field::Description, win, cx)?;
        }
        5 => {
            let desc = active(cx)?;
            desc.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..1000), &("я".repeat(279) + "🎧"), win, cx)
            });
            win.draw(cx).clear(cx);
            ensure!(desc.read(cx).value().chars().count() == 279 && measure(&desc, cx, 22.)? > 1);

            press("escape", win, cx)?;
        }
        6 => {
            ensure!(root.read(cx).inline.is_none(), "escape did not discard");
            edit(Field::Description, win, cx)?;
        }
        7 => {
            let desc = active(cx)?;
            ensure!(desc.read(cx).value() == "Заметка о встрече");
            press("shift-enter", win, cx)?;
            desc.update(cx, |field, cx| {
                field.replace_text_in_range(None, "в пятницу", win, cx)
            });
            win.draw(cx).clear(cx);
            ensure!(measure(&desc, cx, 22.)? == 2);
            root.read(cx).focus.clone().focus(win, cx);
            win.draw(cx).clear(cx);
        }
        8 => {
            ensure!(root.read(cx).inline.is_none(), "blur did not save");
            edit(Field::Speech(0..1), win, cx)?;
        }
        9 => {
            let line = active(cx)?;
            line.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..13), "Second phrase.", win, cx)
            });
            win.draw(cx).clear(cx);
            press("enter", win, cx)?;
        }
        10 => {
            ensure!(root.read(cx).inline.is_none());
            edit(Field::Title, win, cx)?;
        }
        11 => {
            let stale = active(cx)?;
            stale.update(cx, |field, cx| {
                field.set_value("do not overwrite".to_owned(), cx)
            });
            root.update(cx, |app, _| -> Result<()> {
                let id = app.current.clone().context("missing current")?;
                app.profile.library.update(&id, json!({"title":"План"}))?;
                Ok(())
            })?;
            root.read(cx).focus.clone().focus(win, cx);
            win.draw(cx).clear(cx);
        }
        12 => {
            let stale = active(cx)?;
            ensure!(root.read(cx).error.is_some());
            ensure!(saved(cx)?.title == "План");
            ensure!(stale.read(cx).value() == "do not overwrite");
            ensure!(stale.focus_handle(cx).is_focused(win));
            press("escape", win, cx)?;
        }
        13 => {
            ensure!(root.read(cx).inline.is_none() && root.read(cx).error.is_none());
            click(160., 82., win, cx);
            ensure!(root.read(cx).date.is_some(), "date button did not open");
        }
        14 | 17 => {
            press("right", win, cx)?;
            press("enter", win, cx)?;
            let clock = root
                .read(cx)
                .date
                .as_ref()
                .context("missing date picker")?
                .clock();
            ensure!(clock.read(cx).value() == "15:00");
            clock.focus_handle(cx).focus(win, cx);
            win.draw(cx).clear(cx);
            if step == 14 {
                let before = saved(cx)?;
                clock.update(cx, |field, cx| {
                    field.replace_text_in_range(Some(0..5), "24:00", win, cx)
                });
                win.draw(cx).clear(cx);
                press("enter", win, cx)?;
                ensure!(root.read(cx).date.is_some() && saved(cx)?.updated_at == before.updated_at);
                return Ok(());
            }
            press("up", win, cx)?;
            ensure!(clock.read(cx).value() == "16:00");
            press("enter", win, cx)?;
        }
        15 => {
            // Let GPUI dispatch Submit before changing the invalid time.
            let clock = root
                .read(cx)
                .date
                .as_ref()
                .context("accepted 24:00")?
                .clock();
            ensure!(clock.read(cx).value() == "24:00");
            clock.update(cx, |field, cx| {
                field.replace_text_in_range(Some(0..5), "16:00", win, cx)
            });
            win.draw(cx).clear(cx);
            press("escape", win, cx)?;
        }
        16 => {
            ensure!(root.read(cx).date.is_none());
            let original = jiff::Timestamp::from_millisecond(saved(cx)?.created_at)?
                .to_zoned(jiff::tz::TimeZone::system());
            ensure!(original.strftime("%F %H:%M").to_string() == "2025-02-21 15:00");
            click(160., 82., win, cx);
            ensure!(root.read(cx).date.is_some());
        }
        _ => {
            ensure!(root.read(cx).date.is_none() && root.read(cx).error.is_none());
        }
    }
    Ok(())
}
