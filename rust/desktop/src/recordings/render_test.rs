use super::{Entry, Filter, Resona};
use crate::{Profile, editor, setup::Phase};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, ListOffset, Window, WindowBounds, WindowOptions,
    prelude::*, px,
};
use resona_library::Segment;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "uses a hidden GPUI window, synthetic audio and a temporary library"]
fn hidden_recording_metadata_stays_on_one_line() -> Result<()> {
    use crate::{
        Language, Palette,
        compact::render_test::{click, hidden_steps},
    };
    use gpui::div;

    hidden_steps(
        |app, cx| {
            let mut view = div().relative().w(px(442.));
            if let Some(record) = app.profile.library.entries().into_iter().next() {
                view = view.child(app.row(record, "09:58".into(), cx));
            }
            view.children(app.row_menu(cx))
        },
        |root, win, cx| {
            let id = root.update(cx, |app, cx| -> Result<_> {
                let lib = &mut app.profile.library;
                lib.update_settings(json!({"objectMode":"manual","showObjects":true}))?;
                let mut entry = Entry::new("meeting", "Recording");
                entry.status = "pending".into();
                entry.description = Some("A manual description\nSecond line\nThird line".into());
                entry.extra.insert("source".into(), json!("Импорт"));
                entry
                    .extra
                    .insert("syncConflictOf".into(), json!("another-entry"));
                entry.extra.insert("suggestions".into(), json!([
                    {"id":"project","type":"project","title":"Synthetic","at":0,"origin":"analysis"}
                ]));
                let id = entry.id.clone();
                lib.put(entry)?;
                let name = "mic-000000.flac";
                lib.write_audio(&id, name, &resona_audio::encode(&[10; 16000])?)?;
                lib.update(
                    &id,
                    json!({
                        "duration": 3_900_000,
                        "tracks": [{"name":name,"channel":"mic","samples":16000,"start":0}]
                    }),
                )?;
                cx.notify();
                Ok(id)
            })?;
            for (lang, palette) in [
                (Language::En, Palette::new(false)),
                (Language::Ru, Palette::new(true).with_glass()),
            ] {
                root.update(cx, |app, cx| {
                    app.lang = lang;
                    app.palette = palette;
                    app.profile.size.width = px(560.);
                    cx.notify();
                });
                win.draw(cx).clear(cx);
                let app = root.read(cx);
                let meta: Vec<_> = (0..6)
                    .map(|index| {
                        app.appearance
                            .observed_bounds("recording-metadata", index)
                            .with_context(|| format!("missing metadata item {index}"))
                    })
                    .collect::<Result<_>>()?;
                let play = meta[0];
                let actions = meta[5];
                ensure!(play.size.height == px(32.) && actions.size.height == px(32.));
                ensure!(meta.iter().all(|item| item.center().y == play.center().y));
                ensure!(
                    meta.windows(2)
                        .all(|pair| pair[0].right() <= pair[1].left())
                );
                ensure!(
                    actions.right() <= play.left() + px(442.) && actions.size.width == px(32.),
                    "{}: metadata {meta:?}",
                    lang.code()
                );
                let preview = app
                    .appearance
                    .observed_bounds("recording-preview", 0)
                    .context("missing preview")?;
                ensure!(preview.size.height == px(44.), "preview {preview:?}");
                click(
                    actions.center().x.into(),
                    actions.center().y.into(),
                    win,
                    cx,
                );
                ensure!(root.read(cx).catalog.menu.is_some() && root.read(cx).current.is_none());
                root.update(cx, |app, cx| app.close_row_menu(win, cx));
                win.draw(cx).clear(cx);
            }
            let play = root
                .read(cx)
                .appearance
                .observed_bounds("recording-metadata", 0)
                .context("missing play button")?;
            click(play.center().x.into(), play.center().y.into(), win, cx);
            let app = root.read(cx);
            ensure!(app.transport.is_some() && app.current.is_none());
            ensure!(app.profile.library.get(&id).is_some());
            Ok(true)
        },
    )
}

#[test]
#[ignore = "uses a hidden GPUI window with D3D11 and a temporary library"]
fn large_library() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut profile = Profile::load_with_args([
        format!("--user-data-dir={}", dir.path().display()),
        "--lang=ru".into(),
        "--size=560x410".into(),
    ])?;
    profile.phase = Phase::Library;
    profile.library.update_settings(
        json!({"listen":false, "autoSync":false, "cliEnabled":false,"markdown":false}),
    )?;
    let mut meeting = Entry::new("meeting", "Обсуждение итогов");
    meeting.status = "ready".into();
    let id = meeting.id.clone();
    let stamp = meeting.created_at;
    meeting.segments = (0..1089)
        .map(|i| Segment {
            channel: if i % 2 == 0 { "mic" } else { "system" }.into(),
            start: (i / 2 * 1500) as f64,
            end: (i / 2 * 1500 + 1100) as f64,
            text: format!("Реплика {i} с двумя одновременными каналами"),
            extra: Default::default(),
        })
        .collect();
    profile.library.put(meeting)?;
    for ix in 1..=2048 {
        let mut note = Entry::new("note", &format!("Запись {ix}"));
        note.created_at = stamp - ix * 60000;
        note.status = "ready".into();
        note.notes =
            "Проверка прокрутки, поиска и переноса нескольких строк. ".repeat(1 + ix as usize % 5);
        profile.library.put(note)?;
    }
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
            move |win, cx| cx.new(|cx| Resona::new(profile, win, cx)),
        );
        cx.spawn(async move |cx| {
            let opened = open.await;
            if let Ok(handle) = &opened {
                let window: AnyWindowHandle = (*handle).into();
                let size = gpui::size(px(560.), px(410.));
                let _ = window.update(cx, |_, win, _| win.resize(size));
                for _ in 0..50 {
                    if window
                        .update(cx, |_, win, _| win.viewport_size() == size)
                        .unwrap_or_default()
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
            }
            let result = async {
                let handle = opened?;
                let window: AnyWindowHandle = handle.into();
                window.update(cx, |root, win, cx| {
                    let app = root.downcast::<Resona>().ok().context("missing root")?;
                    exercise(&app, &id, win, cx)?;
                    workspace_scrollbars(&app, win, cx)?;
                    sidebar_drawer(&app, win, cx)
                })??;
                let wide = gpui::size(px(1030.), px(748.));
                window.update(cx, |_, win, _| win.resize(wide))?;
                for _ in 0..50 {
                    if window.update(cx, |_, win, _| win.viewport_size() == wide)? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                window.update(cx, |root, win, cx| {
                    ensure!(win.viewport_size() == wide, "missing wide viewport");
                    let app = root.downcast::<Resona>().ok().context("missing root")?;
                    docked_sidebar(&app, win, cx)
                })??;
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            *out.borrow_mut() = Some(result);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("no GPUI result")?
}

fn frame(win: &mut Window, cx: &mut App, delay: u64, _name: &str) -> Result<()> {
    std::thread::sleep(std::time::Duration::from_millis(delay));
    win.draw(cx).clear(cx);
    #[cfg(feature = "gpu-probe")]
    if !_name.is_empty()
        && let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT")
    {
        win.render_to_image()?
            .save(std::path::PathBuf::from(dir).join(format!("sidebar-{_name}.png")))?;
    }
    Ok(())
}

fn sidebar_drawer(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    use crate::compact::render_test::click;
    root.update(cx, |app, cx| {
        app.profile.library.update_settings(json!({
            "showObjects":true,"showVocabulary":true,"showTasks":true,
            "showCalendar":true,"showDictations":true,"glass":true,"theme":"dark"
        }))?;
        cx.notify();
        anyhow::Ok(())
    })?;
    frame(win, cx, 0, "")?;
    click(40., 26., win, cx);
    frame(win, cx, 0, "")?;
    frame(win, cx, 190, "drawer")?;
    let app = root.read(cx);
    ensure!(app.drawer && app.main_width() == px(560.));
    let bounds = |id, index| {
        app.appearance
            .observed_bounds(id, index)
            .with_context(|| format!("missing {id} child {index}"))
    };
    let pages = bounds("sidebar-nav", 1)?;
    let first = bounds("sidebar-pages", 0)?;
    let last = bounds("sidebar-pages", 5)?;
    let settings = bounds("sidebar-nav", 2)?;
    ensure!(
        first.top() >= pages.top() && last.bottom() <= pages.bottom(),
        "unneeded scrolling: {first:?}, {last:?}, {pages:?}"
    );
    ensure!(
        first.size.height == px(32.)
            && last.size.height == settings.size.height
            && settings.top() >= last.bottom() + px(8.)
    );
    let close = bounds("sidebar-header", 0)?;
    ensure!(
        close.size.width == px(32.)
            && app
                .appearance
                .observed_bounds("sidebar-header", 1)
                .is_none()
    );
    click(close.center().x.into(), close.center().y.into(), win, cx);
    frame(win, cx, 0, "")?;
    frame(win, cx, 190, "")?;
    ensure!(!root.read(cx).drawer, "close on drawer did not dismiss it");
    Ok(())
}

fn docked_sidebar(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    use crate::compact::render_test::click;
    frame(win, cx, 0, "")?;
    let list = root
        .read(cx)
        .catalog
        .state
        .clone()
        .context("library is missing")?;
    list.scroll_to(ListOffset {
        item_ix: 470,
        offset_in_item: px(3.),
    });
    frame(win, cx, 0, "wide")?;
    let before = list.logical_scroll_top();
    let trigger = root
        .read(cx)
        .appearance
        .observed_bounds("sidebar-header", 1)
        .context("missing collapse button")?
        .center();
    click(trigger.x.into(), trigger.y.into(), win, cx);
    frame(win, cx, 0, "")?;
    frame(win, cx, 48, "folding")?;
    let mid = list.viewport_bounds().size.width;
    if !resona_platform::preferences::current().reduce_motion {
        ensure!(
            mid > px(814.) && mid < px(1030.),
            "no intermediate viewport: {mid:?}"
        );
    }
    frame(win, cx, 260, "folded")?;
    ensure!(root.read(cx).collapsed && list.viewport_bounds().size.width == px(1030.));
    let (track, _) = root
        .read(cx)
        .scrollbar
        .painted_geometry()
        .context("missing track with collapsed sidebar")?;
    ensure!(track.right() == win.viewport_size().width);
    click(40., 26., win, cx);
    frame(win, cx, 0, "")?;
    frame(win, cx, 265, "restored")?;
    let after = list.logical_scroll_top();
    ensure!(!root.read(cx).collapsed && list.viewport_bounds().size.width == px(814.));
    let (track, _) = root
        .read(cx)
        .scrollbar
        .painted_geometry()
        .context("missing track with expanded sidebar")?;
    ensure!(track.right() == win.viewport_size().width);
    ensure!(
        before.item_ix == after.item_ix
            && (before.offset_in_item - after.offset_in_item).abs() <= px(1.),
        "folding changed the reading position"
    );
    Ok(())
}

fn workspace_scrollbars(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    use crate::{settings, workspace::Page};

    root.update(cx, |app, cx| {
        app.navigate_to_list(Page::Settings, Filter::All, cx);
        app.settings_tab = settings::Tab::Data;
        app.focus.focus(win, cx);
    });
    frame(win, cx, 0, "")?;
    let app = root.read(cx);
    let (track, thumb) = app
        .scrollbar
        .painted_geometry()
        .context("missing settings track")?;
    let last_group = app
        .appearance
        .observed_bounds("settings-content", 2)
        .context("missing settings group")?;
    ensure!(track.right() == win.viewport_size().width && track.left() > last_group.right());
    ensure!(thumb.top() == track.top() && track.top() >= px(51. + settings::TABS_HEIGHT));
    let settings = app
        .scrollbar
        .content_handle()
        .context("missing settings scroll")?;
    ensure!(win.dispatch_keystroke(gpui::Keystroke::parse("pagedown")?, cx));
    frame(win, cx, 0, "")?;
    ensure!(settings.offset().y < px(0.));

    root.update(cx, |app, cx| {
        app.navigate_to_list(Page::Tasks, Filter::All, cx);
    });
    frame(win, cx, 0, "")?;
    let app = root.read(cx);
    ensure!(app.tasks_scroll().max_offset().y == px(0.));
    ensure!(app.scrollbar.painted_geometry().is_none() && !app.scrollbar.jump("pagedown"));

    root.update(cx, |app, cx| {
        app.navigate_to_list(Page::Calendar, Filter::All, cx);
        app.profile
            .library
            .update_settings(json!({"calendarView":"day"}))
    })?;
    frame(win, cx, 0, "")?;
    let app = root.read(cx);
    let calendar = app.calendar_scroll().clone();
    let (track, _) = app
        .scrollbar
        .painted_geometry()
        .context("missing calendar track")?;
    ensure!(track.right() == win.viewport_size().width);
    ensure!(track.left() >= calendar.bounds().right());
    ensure!(app.scrollbar.jump("home") && app.scrollbar.jump("pagedown"));
    frame(win, cx, 0, "")?;
    ensure!(calendar.offset().y < px(0.));

    root.update(cx, |app, cx| {
        app.navigate_to_list(Page::Library, Filter::All, cx);
    });
    frame(win, cx, 0, "")?;
    Ok(())
}

fn exercise(root: &Entity<Resona>, id: &str, win: &mut Window, cx: &mut App) -> Result<()> {
    let draw = |win: &mut Window, cx: &mut App| win.draw(cx).clear(cx);
    draw(win, cx);
    let list = root
        .read(cx)
        .catalog
        .state
        .clone()
        .context("list missing")?;
    ensure!(list.item_count() == 2050);
    ensure!(root.read(cx).catalog.rows[0] == id);
    ensure!(
        list.viewport_bounds().size.width == px(560.),
        "{:?}",
        list.viewport_bounds()
    );
    ensure!(list.bounds_for_item(1).is_some() && list.bounds_for_item(1500).is_none());
    #[cfg(feature = "dock-filter")]
    {
        use gpui::{
            Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
            point,
        };
        let area = list.viewport_bounds();
        let position = area.center();
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::Scroll(gpui::ScrollEvent {
                position,
                delta: gpui::ScrollDelta::Pixels(point(
                    px(0.),
                    -list.max_offset_for_scrollbar().y * 2.,
                )),
                ..Default::default()
            }),
            cx,
        );
        draw(win, cx);
        let end = list
            .bounds_for_item(2049)
            .context("wheel missed the final recording")?;
        ensure!(
            (end.bottom() - area.bottom()).abs() <= px(1.),
            "wheel left actions under dock {end:?}, {area:?}"
        );
        list.scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        draw(win, cx);
        let button = MouseButton::Left;
        let (track, thumb) = root
            .read(cx)
            .scrollbar
            .painted_geometry()
            .context("missing virtual list track")?;
        ensure!(track.right() == win.viewport_size().width);
        ensure!(track.top() == area.top() + px(crate::workspace::TOOLBAR_OVERLAP));
        ensure!(thumb.top() == track.top());
        // The small thumb remains draggable when the pointer leaves the gutter.
        let start = thumb.center();
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: start,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: start,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        ensure!(
            list.is_scrollbar_dragging(),
            "missed scrollbar at {start:?}"
        );
        let position = point(area.right() - px(70.), track.center().y);
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(button),
                ..Default::default()
            }),
            cx,
        );
        draw(win, cx);
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        ensure!(!list.is_scrollbar_dragging());
        let middle = list.logical_scroll_top().item_ix;
        ensure!((900..1150).contains(&middle), "dragged to {middle}");
        for key in ["end", "home", "pagedown", "pageup"] {
            ensure!(
                win.dispatch_keystroke(Keystroke::parse(key)?, cx),
                "unhandled {key}"
            );
            draw(win, cx);
            match key {
                "end" => ensure!(list.bounds_for_item(2049).is_some()),
                "home" | "pageup" => ensure!(list.logical_scroll_top().item_ix == 0),
                _ => ensure!(list.logical_scroll_top().item_ix > 0),
            }
        }
        // A fast drag can deliver button-up without a final move event.
        // The last recording must still scroll completely above the dock.
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: start,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: start,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        ensure!(list.is_scrollbar_dragging());
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position: point(start.x, area.bottom()),
                button,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        draw(win, cx);
        ensure!(!list.is_scrollbar_dragging());
        let last = list
            .bounds_for_item(2049)
            .context("fast drag lost final position")?;
        ensure!((last.bottom() - area.bottom()).abs() <= px(1.));
    }
    list.scroll_to(ListOffset {
        item_ix: 1300,
        offset_in_item: px(30.),
    });
    draw(win, cx);
    let middle = root.read(cx).catalog.rows[1299].clone();
    let old = list.bounds_for_item(1300).context("middle not measured")?;
    let mut recent = Entry::new("note", "Новая заметка");
    recent.status = "ready".into();
    root.update(cx, |app, cx| {
        app.profile.library.put(recent)?;
        cx.notify();
        anyhow::Ok(())
    })?;
    draw(win, cx);
    ensure!(root.read(cx).catalog.rows[1300] == middle);
    let new = list.bounds_for_item(1301).context("lost anchor")?;
    ensure!(
        (new.top() - old.top()).abs() <= px(1.),
        "anchor shifted {old:?} {new:?}"
    );
    list.scroll_to_end();
    draw(win, cx);
    let last = list
        .bounds_for_item(2050)
        .context("final recording missing")?;
    ensure!(last.bottom() <= list.viewport_bounds().bottom() + px(1.));
    root.update(cx, |app, cx| {
        app.current = Some(id.to_owned());
        app.focus_segment(750000., Some("system"), cx);
    });
    draw(win, cx);
    let (selected, transcript) = root
        .read(cx)
        .reader
        .selection()
        .context("no passage selected")?;
    ensure!(selected == 1001 && transcript.item_count() == 1090);
    let target = transcript
        .bounds_for_item(1002)
        .context("seek to offscreen passage")?;
    ensure!(
        target.top() + px(1.)
            >= transcript.viewport_bounds().top() + px(crate::workspace::TOOLBAR_OVERLAP)
            && target.bottom() <= transcript.viewport_bounds().bottom() - px(crate::dock::END)
    );
    ensure!(transcript.bounds_for_item(0).is_none());
    root.update(cx, |app, cx| {
        app.current = None;
        app.filter = Filter::Meeting;
        cx.notify();
    });
    draw(win, cx);
    ensure!(root.read(cx).catalog.rows == [id]);
    root.update(cx, |app, cx| {
        app.profile.library.remove(id)?;
        cx.notify();
        anyhow::Ok(())
    })?;
    draw(win, cx);
    let app = root.read(cx);
    ensure!(app.filter == Filter::All && app.catalog.rows.len() == 2049);
    ensure!(app.recording_back_label() == Some(app.lang.t("Заметки", "Notes")));
    ensure!(app.import_kind() == Some(resona_audio::Kind::Note));
    root.update(cx, |app, cx| {
        app.profile.library.put(Entry::new("meeting", "Встреча"))?;
        cx.notify();
        anyhow::Ok(())
    })?;
    draw(win, cx);
    let app = root.read(cx);
    ensure!(app.recording_filter() == Filter::All && app.catalog.rows.len() == 2050);
    ensure!(app.import_kind() == Some(resona_audio::Kind::Meeting));
    // Let the previous detail-to-list transition finish before measuring
    // changes within the same section.
    std::thread::sleep(std::time::Duration::from_millis(135));
    draw(win, cx);
    let app = root.read(cx);
    let first = app
        .appearance
        .observed_bounds("recording-filters", 1)
        .context("first filter")?;
    let start = first.center();
    crate::compact::render_test::click(start.x.into(), start.y.into(), win, cx);
    for (key, filter) in [
        ("right", Filter::Meeting),
        ("end", Filter::Note),
        ("right", Filter::All),
        ("left", Filter::Note),
        ("home", Filter::All),
    ] {
        ensure!(
            win.dispatch_keystroke(gpui::Keystroke::parse(key)?, cx),
            "unhandled {key}"
        );
        draw(win, cx);
        ensure!(
            root.read(cx).recording_filter() == filter,
            "wrong tab after {key}"
        );
        ensure!(
            root.read(cx).motion.opacity == 1.,
            "filter change faded the library"
        );
    }
    for (key, filter) in [
        ("alt-left", Filter::Note),
        ("alt-right", Filter::All),
        ("back", Filter::Note),
        ("forward", Filter::All),
    ] {
        ensure!(
            win.dispatch_keystroke(gpui::Keystroke::parse(key)?, cx),
            "unhandled {key}"
        );
        draw(win, cx);
        ensure!(
            root.read(cx).recording_filter() == filter,
            "wrong target after {key}"
        );
    }
    for (direction, filter) in [
        (gpui::NavigationDirection::Back, Filter::Note),
        (gpui::NavigationDirection::Forward, Filter::All),
    ] {
        win.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: gpui::MouseButton::Navigate(direction),
                position: start,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        draw(win, cx);
        ensure!(
            root.read(cx).recording_filter() == filter,
            "wrong target after {direction:?}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "uses a hidden GPUI window, synthetic audio and bundled FFmpeg"]
fn hidden_import_drop() -> Result<()> {
    use crate::{Language, Palette, compact::render_test::hidden_steps, workspace::Page};
    use gpui::{
        ExternalPaths, FileDropEvent, MouseButton, MouseUpEvent, PlatformInput, div, point,
    };
    use resona_audio::{Kind, decode, wav_header};
    use resona_library::Library;

    let temp = tempfile::tempdir()?;
    let path = temp.path().join("Проверка.wav");
    let mut wav = wav_header(2400)?.to_vec();
    let pcm: Vec<i16> = (0..2400).map(|i| (i % 40) * 50 - 1000).collect();
    wav.extend(pcm.iter().flat_map(|x| x.to_le_bytes()));
    std::fs::write(&path, wav)?;
    let mut dropped = false;
    hidden_steps(
        |app, cx| {
            let root = div()
                .size_full()
                .relative()
                .bg(app.palette.bg)
                .child(app.catalog_item(0, px(480.), cx));
            app.import_target(root, cx)
        },
        move |owner, win, cx| {
            if dropped {
                let app = owner.read(cx);
                if app.imports_busy() {
                    return Ok(false);
                }
                let disk = Library::open(app.profile.library.root())?;
                let entries = disk.entries();
                ensure!(entries.len() == 2);
                let imported = entries
                    .iter()
                    .find(|e| e.title == "Проверка")
                    .context("missing import")?;
                ensure!(imported.kind == "note" && imported.tracks.len() == 1);
                let track = &imported.tracks[0];
                ensure!(
                    decode(&disk.read_audio(&imported.id, &track.name)?, track.samples)? == pcm
                );
                return Ok(true);
            }
            let position = point(px(3.), px(140.));
            let enter = |win: &mut Window, cx: &mut App| {
                let paths = ExternalPaths([path.clone()].into_iter().collect());
                win.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }),
                    cx,
                );
                win.draw(cx).clear(cx);
            };
            // FileDropEvent::Submit would also activate this hidden window.
            let submit = |win: &mut Window, cx: &mut App| {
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
            owner.update(cx, |app, cx| {
                app.page = Page::Library;
                app.profile.size.width = px(480.);
                app.profile.library.put(Entry::new("note", "First"))?;
                app.profile
                    .library
                    .update_settings(json!({"voiceNotesEnabled":false}))?;
                app.prepare_catalog();
                ensure!(
                    app.import_button(false, cx).is_none() && app.import_button(true, cx).is_none()
                );
                anyhow::Ok(())
            })?;
            win.draw(cx).clear(cx);
            enter(win, cx);
            submit(win, cx);
            ensure!(!owner.read(cx).imports_busy() && owner.read(cx).filter == Filter::All);
            for dark in [false, true] {
                owner.update(cx, |app, cx| {
                    app.palette = Palette::new(dark).with_glass();
                    app.lang = if dark { Language::Ru } else { Language::En };
                    app.profile
                        .library
                        .update_settings(json!({"voiceNotesEnabled":true}))?;
                    app.prepare_catalog();
                    ensure!(app.import_kind() == Some(Kind::Note) && app.filter == Filter::All);
                    ensure!(app.import_button(false, cx).is_some());
                    anyhow::Ok(())
                })?;
                win.draw(cx).clear(cx);
                // Finish the previous theme change before comparing pixels
                // on entry and exit. The drag itself still has one frame.
                std::thread::sleep(std::time::Duration::from_millis(180));
                win.draw(cx).clear(cx);
                #[cfg(feature = "gpu-probe")]
                let before = win.render_to_image()?;
                enter(win, cx);
                #[cfg(feature = "gpu-probe")]
                {
                    let during = win.render_to_image()?;
                    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                        during.save(
                            std::path::PathBuf::from(dir).join(format!("import-dark-{dark}.png")),
                        )?;
                    }
                    let center = |y: u32| y.abs_diff(during.height() / 2) <= 16;
                    let changed = during
                        .enumerate_pixels()
                        .filter(|(x, y, p)| {
                            center(*y) && before.get_pixel(*x, *y)[0].abs_diff(p[0]) > 50
                        })
                        .count();
                    ensure!(
                        changed > 100,
                        "missing import hint on first frame ({changed} pixels)"
                    );
                }
                win.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Exited), cx);
                win.draw(cx).clear(cx);
                #[cfg(feature = "gpu-probe")]
                ensure!(
                    before == win.render_to_image()?,
                    "drag exit left a visible layer"
                );
                ensure!(!owner.read(cx).imports_busy());
            }
            enter(win, cx);
            submit(win, cx);
            let app = owner.read(cx);
            ensure!(app.imports_busy() && app.page == Page::Library && app.filter == Filter::Note);
            dropped = true;
            Ok(false)
        },
    )
}
