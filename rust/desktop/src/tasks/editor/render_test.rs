use crate::{
    Page, Phase, Profile, Resona, editor,
    tasks::{
        Filter, Tasks,
        model::{statuses, tasks},
    },
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, Window, WindowBounds, WindowOptions, point,
    prelude::*, px, size,
};
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn native_tasks() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-tasks-test-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
        "--size=560x620".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({
        "showTasks":true, "showObjects":true,"taskStatuses":[{"id":"review","name":"Review"}],
        "cliEnabled":false,"modelsReviewed":true,"onboarded":true,"listen":false,
        "autoSync":false,"recipes":[],"schedules":{},"meetingKeys":{},"autoIndex":false,
        "assistantEnabled":false,"events":[]
    }))?;
    profile
        .library
        .create_object(json!({"id":"project","type":"project","title":"Test","at":0}))?;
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
                    size(px(560.), px(620.)),
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.phase = Phase::Library;
                    app.page = Page::Tasks;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let opened = open.await;
            if let Ok(handle) = &opened {
                let window: AnyWindowHandle = (*handle).into();
                let _ = window.update(cx, |_, win, _| win.resize(size(px(560.), px(620.))));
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
            let outcome = opened.and_then(|handle| {
                let window: AnyWindowHandle = handle.into();
                let entity = window.update(cx, |root, win, cx| -> Result<_> {
                    let entity = root
                        .downcast::<Resona>()
                        .ok()
                        .context("missing task root")?;
                    edit(&entity, win, cx)?;
                    Ok(entity)
                })??;
                window.update(cx, |_, win, cx| -> Result<()> {
                    ensure!(
                        win.dispatch_keystroke(Keystroke::parse("enter")?, cx),
                        "unhandled Enter"
                    );
                    Ok(())
                })??;
                window.update(cx, |_, win, cx| {
                    let run = verify(&entity, win, cx);
                    win.remove_window();
                    run
                })?
            });
            *probe.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing task result")??;
    let profile = Profile::load_with_args(args)?;
    ensure!(Tasks::load(profile.path()).board, "board choice was lost");
    let list = statuses(profile.library.settings(), profile.lang);
    let loaded = tasks(&profile.library, &list);
    ensure!(loaded.len() == 3, "unexpected task count");
    let task = loaded
        .iter()
        .find(|t| t.entry.kind == "note")
        .context("missing standalone task")?
        .topic;
    let recording = profile
        .library
        .entries()
        .into_iter()
        .find(|e| e.kind == "meeting")
        .context("missing recording")?;
    ensure!(
        recording.objects.len() == 2
            && recording.objects[0]["channel"] == "mic"
            && recording.objects[0]["at"].as_f64() == Some(4521.5)
            && recording.objects[0]["description"] == "Task from object"
            && recording.objects[0]["aliases"] == json!(["Other name"])
            && recording.objects[0]["related"] == json!(["new-project", "project"])
            && recording.objects[0].get("created").is_none()
            && recording.objects[1]["at"] == 0
            && recording.objects[1].get("channel").is_none(),
        "segment task metadata did not persist"
    );
    let entries = profile.library.entries();
    for (id, count) in [("new-project", 1), ("project", 1), ("unselected", 0)] {
        ensure!(
            entries
                .iter()
                .flat_map(|e| &e.objects)
                .filter(|o| o["id"] == id)
                .count()
                == count,
            "invalid related count for {id}"
        );
    }
    ensure!(
        task["title"] == "Новая задача" && task["tags"] == json!(["тест", "UI"]),
        "title or tags changed"
    );
    ensure!(
        task["related"] == json!(["project"])
            && task["durationMinutes"] == 90
            && task["priority"] == "high"
            && task["status"] == "done",
        "fields changed"
    );
    ensure!(
        task["assignee"] == "Дана" && task["scheduledAt"].is_i64(),
        "assignee or schedule missing"
    );
    Ok(())
}

fn edit(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).tasks.scroll.bounds().size.height > px(150.),
        "list has no space"
    );
    root.update(cx, |app, cx| app.open_task(None, false, win, cx));
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| {
        let form = app.tasks.editor.as_mut().unwrap();
        form.details = true;
        form.tags.update(cx, |field, cx| {
            field.set_value("#тест, UI, #ui".to_owned(), cx)
        });
        form.schedule.update(cx, |field, cx| {
            field.set_value("2026-03-05 09:30".to_owned(), cx)
        });
        form.assignee.name = "Дана".to_owned();
        form.minutes = 90;
        form.priority = "high".to_owned();
        form.relations.related.push("project".to_owned());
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
            observed.check_controls("task-toolbar", win, 34., 3)?;
            observed.check_controls("task-properties", win, 34., 2)?;
            observed.check_controls("task-timing", win, 34., 3)?;
            observed.check_controls("task-actions", win, 34., 2)?;
            observed.check_controls("related-objects", win, 34., 1)?;
            #[cfg(feature = "gpu-probe")]
            save_frame(
                win,
                cx,
                &format!("task-details-{}-{theme}.png", lang.code()),
            )?;
        }
    }
    ensure!(win.dispatch_keystroke(Keystroke::parse("alt-left")?, cx));
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx)
            .tasks
            .editor
            .as_ref()
            .is_some_and(|form| form.navigation_blocked),
        "navigation lost an edited task"
    );
    Ok(())
}

fn verify(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    ensure!(
        !root.read(cx).tasks.has_editor(),
        "dialog did not save, {:?}",
        root.read(cx)
            .tasks
            .editor
            .as_ref()
            .and_then(|e| e.error.clone())
    );
    verify_filters(root, win, cx)?;
    root.update(cx, |app, cx| {
        app.tasks.set_view(app.profile.path(), true).unwrap();
        cx.notify();
    });
    win.draw(cx).clear(cx);
    #[cfg(feature = "gpu-probe")]
    save_frame(win, cx, "tasks-board.png")?;
    let app = root.read(cx);
    let columns = &app.tasks.scroll;
    ensure!(
        columns.max_offset().x > px(150.),
        "board should allow horizontal scrolling"
    );
    ensure!(
        columns.max_offset().y == px(0.)
            && columns.bounds().bottom() <= win.viewport_size().height - app.dock_clearance,
        "short board added vertical scrolling or reached the dock"
    );
    root.read(cx)
        .appearance
        .check_controls("task-toolbar", win, 34., 5)?;
    let from = columns
        .bounds_for_item(0)
        .context("missing todo column")?
        .origin
        + point(px(80.), px(65.));
    let to = columns
        .bounds_for_item(1)
        .context("missing active column")?
        .origin
        + point(px(80.), px(65.));
    press_card(from, win, cx);
    for position in [from + point(px(10.), px(0.)), to] {
        move_card(position, win, cx);
    }
    release_card(to, win, cx);
    let app = root.read(cx);
    let list = statuses(app.profile.library.settings(), app.lang);
    ensure!(
        !app.tasks.has_editor()
            && tasks(&app.profile.library, &list)[0].topic["status"] == "active",
        "drag from {from:?} to {to:?} did not move card"
    );
    let columns = &root.read(cx).tasks.scroll;
    let right = columns.bounds().right();
    let before = columns.offset().x;
    press_card(to, win, cx);
    move_card(to + point(px(10.), px(0.)), win, cx);
    move_card(point(right - px(16.), to.y), win, cx);
    #[cfg(feature = "gpu-probe")]
    {
        let moving = root.read(cx).tasks.scroll.offset().x;
        win.simulate_next_frame(cx);
        win.draw(cx).clear(cx);
        ensure!(
            root.read(cx).tasks.scroll.offset().x < moving,
            "board stopped scrolling while the pointer rested at the edge"
        );
    }
    for i in 0..9 {
        move_card(point(right - px(16. + (i % 2) as f32), to.y), win, cx);
    }
    let columns = &root.read(cx).tasks.scroll;
    ensure!(columns.offset().x < before, "drag did not scroll the board");
    let mut review = columns.bounds_for_item(2).context("missing custom stage")?;
    review.origin += columns.offset();
    let x = (review.left().max(columns.bounds().left()) + review.right().min(right)) / 2.;
    ensure!(
        review.left() < x && x < right,
        "custom stage is still offscreen"
    );
    let target = point(x, to.y);
    move_card(target, win, cx);
    release_card(target, win, cx);
    let app = root.read(cx);
    let list = statuses(app.profile.library.settings(), app.lang);
    ensure!(
        !app.tasks.has_editor()
            && tasks(&app.profile.library, &list)[0].topic["status"] == "review",
        "drag did not move to the custom stage after scrolling"
    );
    press_card(target, win, cx);
    let cancel_at = target - point(px(10.), px(0.));
    move_card(cancel_at, win, cx);
    ensure!(
        cx.has_active_drag(),
        "custom-stage card did not start dragging"
    );
    ensure!(
        win.dispatch_keystroke(Keystroke::parse("escape")?, cx) && !cx.has_active_drag(),
        "Escape left the board drag active"
    );
    release_card(cancel_at, win, cx);
    check_collapsed_drop(root, win, cx)?;
    root.update(cx, |app, cx| -> Result<()> {
        let mut entry = resona_library::Entry::new("meeting", "Release review");
        entry.status = "ready".into();
        entry.segments = serde_json::from_value(
            json!([{"channel":"mic","start":4521.5,"end":7521.5,"text":"Next step"}]),
        )?;
        let id = entry.id.clone();
        app.profile.library.put(entry)?;
        let count = app.profile.library.entries().len();
        for segment in [Some(0), None] {
            if segment.is_some(){
                let revision=app.profile.library.get(&id).unwrap().updated_at;
                let draft=json!({"title":"Follow up","description":"Task from object","aliases":["Other name"],
                    "related":["new-project","project"],"created":[
                        {"id":"new-project","type":"project","title":"Next","at":0},
                        {"id":"unselected","type":"project","title":"No","at":0},
                        {"id":"project","type":"project","title":"Old","at":0}
                    ]});
                app.task_from_object(Some((&id,revision,segment)),draft,win,cx);
            }else{
                app.create_segment_task(&id,segment,win,cx);
            }
            let form = app
                .tasks
                .editor
                .as_mut()
                .context("missing segment task editor")?;
            form.title.update(cx, |editor, cx| {
                editor.set_value(format!("Action {segment:?}"), cx)
            });
            app.commit_task(win, cx);
            ensure!(!app.tasks.has_editor(), "segment task did not save");
            ensure!(
                app.profile.library.entries().len() == count+1,
                "extra object record created"
            );
        }
        Ok(())
    })?;
    Ok(())
}

fn verify_filters(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let key = |win: &mut Window, cx: &mut App, key: &'static str| -> Result<()> {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled {key}"
        );
        win.draw(cx).clear(cx);
        Ok(())
    };
    let focus = |cx: &App, filter| root.read(cx).tasks.filters.trigger(filter, cx).clone();
    let selected = |cx: &App, filter, id: &str| {
        root.read(cx)
            .tasks
            .filters
            .selected(filter, &[(id.to_owned(), String::new())])
            != 0
    };
    focus(cx, Filter::Status).focus(win, cx);
    for action in ["down", "end", "escape"] {
        key(win, cx, action)?;
    }
    ensure!(
        focus(cx, Filter::Status).is_focused(win),
        "Escape did not restore the filter trigger"
    );
    ensure!(
        !selected(cx, Filter::Status, "done"),
        "Escape applied the highlighted status"
    );
    for action in ["enter", "down", "enter", "down", "end", "tab"] {
        key(win, cx, action)?;
    }
    ensure!(
        selected(cx, Filter::Status, "todo"),
        "Tab applied the highlighted status"
    );
    ensure!(
        focus(cx, Filter::Tag).is_focused(win),
        "Tab did not reach the next filter"
    );
    for action in ["enter", "end", "enter"] {
        key(win, cx, action)?;
    }
    ensure!(
        selected(cx, Filter::Tag, "UI"),
        "End did not select the last tag"
    );
    key(win, cx, "tab")?;
    ensure!(
        focus(cx, Filter::Project).is_focused(win),
        "Tab did not reach the project filter"
    );
    key(win, cx, "t")?;
    #[cfg(feature = "gpu-probe")]
    save_frame(win, cx, "tasks-project-filter.png")?;
    key(win, cx, "enter")?;
    let project = resona_library::objects::groups(&root.read(cx).profile.library)
        .into_iter()
        .find(|group| group.primary.topic["type"] == "project")
        .context("missing linked project")?
        .key;
    ensure!(
        selected(cx, Filter::Project, &project),
        "typeahead did not select the project"
    );
    let scroll = &root.read(cx).tasks.scroll;
    ensure!(
        scroll
            .bounds_for_item(0)
            .context("missing filtered group")?
            .size
            .height
            < scroll.bounds().size.height,
        "matching task disappeared when all three filters were set"
    );
    focus(cx, Filter::Status).focus(win, cx);
    for action in ["enter", "end", "enter"] {
        key(win, cx, action)?;
    }
    let scroll = &root.read(cx).tasks.scroll;
    ensure!(
        scroll
            .bounds_for_item(0)
            .context("missing empty state")?
            .size
            .height
            == scroll.bounds().size.height,
        "task stayed visible under a different status"
    );
    for filter in [Filter::Status, Filter::Tag, Filter::Project] {
        focus(cx, filter).focus(win, cx);
        for action in ["enter", "home", "enter"] {
            key(win, cx, action)?;
        }
    }
    Ok(())
}

fn check_collapsed_drop(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let scroll = root.read(cx).tasks.scroll.clone();
    scroll.set_offset(point(-scroll.max_offset().x, px(0.)));
    win.draw(cx).clear(cx);
    let column = |index| -> Result<_> {
        let mut b = scroll
            .bounds_for_item(index)
            .context("missing board column")?;
        b.origin += scroll.offset();
        Ok(b)
    };
    let review = column(2)?;
    let done = column(3)?;
    let header = point(done.center().x, done.top() + px(28.));
    let toggle = |win: &mut Window, cx: &mut App| {
        press_card(header, win, cx);
        release_card(header, win, cx);
        std::thread::sleep(std::time::Duration::from_millis(210));
        win.draw(cx).clear(cx);
    };
    toggle(win, cx);
    let short = column(3)?;
    ensure!(
        short.origin == done.origin
            && short.size.width == done.size.width
            && short.size.height == px(56.)
            && column(2)? == review,
        "collapse must change only the Done height: {done:?} -> {short:?}"
    );
    let card = review.origin + point(px(80.), px(68.));
    press_card(card, win, cx);
    move_card(card + point(px(10.), px(0.)), win, cx);
    move_card(header, win, cx);
    release_card(header, win, cx);
    let app = root.read(cx);
    let list = statuses(app.profile.library.settings(), app.lang);
    ensure!(
        app.tasks.done.collapsed()
            && tasks(&app.profile.library, &list)[0].topic["status"] == "done",
        "drop on the collapsed Done header did not complete the task"
    );
    #[cfg(feature = "gpu-probe")]
    save_frame(win, cx, "tasks-done-collapsed.png")?;
    toggle(win, cx);
    ensure!(column(3)? == done && !root.read(cx).tasks.done.collapsed());
    #[cfg(feature = "gpu-probe")]
    save_frame(win, cx, "tasks-done-expanded.png")?;
    Ok(())
}

fn press_card(position: Point<Pixels>, win: &mut Window, cx: &mut App) {
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
}

fn move_card(position: Point<Pixels>, win: &mut Window, cx: &mut App) {
    win.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
}

fn release_card(position: Point<Pixels>, win: &mut Window, cx: &mut App) {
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

#[cfg(feature = "gpu-probe")]
fn save_frame(win: &mut Window, cx: &mut App, name: &str) -> Result<()> {
    if let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") {
        // The segment thumb moves for 180 ms after the first frame.
        std::thread::sleep(std::time::Duration::from_millis(210));
        win.refresh();
        win.draw(cx).clear(cx);
        let path = std::path::PathBuf::from(output).join(name);
        win.render_to_image()?.save(path)?;
    }
    Ok(())
}
