//! Same synthetic meeting and viewport sizes as parity/reference.mjs.
use super::{Resona, Tab};
use crate::{Language, Phase, Profile, compact::render_test::click, editor};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, EntityInputHandler, Focusable, Window, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
use resona_library::Entry;
use serde_json::json;
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

fn meeting(l: Language) -> Result<Entry> {
    let mut entry = Entry::new("meeting", l.t("Проверка прототипа", "Prototype review"));
    entry.status = "ready".into();
    entry.created_at = 1740139200000;
    entry.duration = 9500.;
    entry.notes = l
        .t(
            "## План\n\nПроверить **поиск** и таблицы.",
            "## Plan\n\nCheck **search** and tables.",
        )
        .into();
    entry.segments = serde_json::from_value(json!([
        {"start":0,"end":3400,"channel":"mic","text":l.t("Как прошла встреча?", "How did the meeting go?")},
        {"start":3900,"end":9500,"channel":"system","text":l.t("Начнём с поиска в Resona.", "Let’s start with search in Resona.")}
    ]))?;
    entry.objects = vec![
        json!({"id":"action","title":l.t("Проверить поиск","Check search"),"type":"task","at":3900}),
    ];
    Ok(entry)
}

fn shot(win: &mut Window, name: &str) -> Result<()> {
    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
        win.render_to_image()?
            .save(PathBuf::from(dir).join(format!("{name}.png")))?;
    }
    Ok(())
}

fn check_ink(win: &mut Window, field: &editor::Editor, dark: bool) -> Result<()> {
    let (bounds, _, leading) = field.dimensions().context("missing editor geometry")?;
    let frame = win.render_to_image()?;
    let device = |x| (f32::from(x) * win.scale_factor()).round() as u32;
    let mut ink = 0;
    // Exclude the caret, the block handle and the dock. Count actual glyphs
    // on the first line, including the placeholder before the first edit.
    for y in device(bounds.top())..device(bounds.top() + leading).min(frame.height()) {
        for x in device(bounds.left() + px(4.))..device(bounds.left() + px(120.)).min(frame.width())
        {
            let green = frame.get_pixel(x, y).0[1];
            ink += i32::from(if dark { green > 135 } else { green < 120 });
        }
    }
    ensure!(
        ink > 48,
        "missing note text ({ink} ink pixels), dark={dark}, bounds={bounds:?}"
    );
    Ok(())
}

fn select(root: &Entity<Resona>, index: usize, win: &mut Window, cx: &mut App) -> Result<()> {
    let tab = root
        .read(cx)
        .appearance
        .observed_bounds("recording-tabs", index)
        .context("missing tab")?;
    ensure!(tab.size.height == px(34.) && tab.right() <= win.viewport_size().width);
    click(tab.center().x.into(), tab.center().y.into(), win, cx);
    Ok(())
}

fn card(root: &Entity<Resona>, win: &mut Window, cx: &mut App, name: &str) -> Result<()> {
    win.draw(cx).clear(cx);
    let bounds = |cx: &App, index| {
        root.read(cx)
            .appearance
            .observed_bounds("recording-sections", index)
    };
    let nav = bounds(cx, 0).context("no recording navigation")?;
    let tools = bounds(cx, 1).context("no transcript tools")?;
    println!("{name} nav {nav:?}, tools {tools:?}");
    ensure!(nav.size.height == px(34.) && nav.top() == tools.top() && tools.size.width == px(34.));
    ensure!(nav.right() < tools.left() && tools.right() <= win.viewport_size().width);
    shot(win, &format!("{name}-detail"))?;
    select(root, 1, win, cx)?;
    ensure!(root.read(cx).tab == Tab::Note);
    let tools = bounds(cx, 1).context("no note tools")?;
    ensure!(tools.size.width == px(72.) && tools.top() == nav.top());
    click(
        f32::from(tools.left()) + 17.,
        tools.center().y.into(),
        win,
        cx,
    );
    ensure!(root.read(cx).editing.is_some());
    Ok(())
}

const FIRST: &str = "Купить билеты\n\n- [x] Бронь\n- [ ] Оплата";

#[test]
#[ignore = "uses temporary profiles and a hidden GPUI window with D3D11"]
fn hidden_recording_sections() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
        "--size=1030x748".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.phase = Phase::Library;
    profile.library.update_settings(
        json!({"onboarded":true,"modelsReviewed":true,"listen":false,
       "cliEnabled":false,"autoSync":false,"glass":false,"showObjects":false,"showTasks":true,
       "assistantEnabled":false,"autoIndex":false,"autoTranscribe":false}),
    )?;
    let mut blank = Entry::new("meeting", "Первая заметка");
    blank.status = "ready".into();
    let saved = blank.id.clone();
    profile.library.put(blank)?;
    let mut note = Entry::new("note", "Сверить текст и время записи.");
    note.status = "ready".into();
    profile.library.put(note)?;
    let blank = saved.clone();
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                titlebar: None,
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
            *out.borrow_mut() = Some(
                async {
                    let window: AnyWindowHandle = open.await?.into();
                    let root = window.update(cx, |v, _, _| {
                        v.downcast::<Resona>().ok().context("missing root")
                    })??;
                    for l in [Language::En, Language::Ru] {
                        let entry = meeting(l)?;
                        let id = entry.id.clone();
                        window.update(cx, |_, _, cx| {
                            root.update(cx, |app, _| app.profile.library.put(entry))
                        })??;
                        for theme in ["light", "dark"] {
                            for (w, h) in [(1030, 748), (560, 410)] {
                                let name = format!("{}-{theme}-{w}x{h}", l.code());
                                let target = size(px(w as f32), px(h as f32));
                                window.update(cx, |_, win, cx| {
                                    win.resize(target);
                                    root.update(cx, |app, cx| {
                                        app.lang = l;
                                        app.save_setting(
                                            json!({"uiLanguage":l.code(),"theme":theme}),
                                            cx,
                                        );
                                        app.editing = None;
                                        app.current = Some(id.clone());
                                        app.tab =
                                            app.initial_tab(app.profile.library.get(&id).unwrap());
                                        app.focus.focus(win, cx);
                                        cx.notify();
                                    });
                                })?;
                                cx.background_executor()
                                    .timer(Duration::from_millis(300))
                                    .await;
                                window.update(cx, |_, win, cx| {
                                    ensure!(win.viewport_size() == target);
                                    card(&root, win, cx, &name)
                                })??;
                                cx.background_executor()
                                    .timer(Duration::from_millis(180))
                                    .await;
                                window.update(cx, |_, win, cx| {
                                    win.draw(cx).clear(cx);
                                    shot(win, &format!("{name}-editor"))?;
                                    check_ink(
                                        win,
                                        root.read(cx).editing.as_ref().unwrap().read(cx),
                                        theme == "dark",
                                    )
                                })??;
                            }
                        }
                    }
                    window.update(cx, |_, _, cx| {
                        root.update(cx, |app, cx| {
                            app.editing = None;
                            app.current = Some(blank.clone());
                            app.tab = app.initial_tab(app.profile.library.get(&blank).unwrap());
                            cx.notify();
                        })
                    })?;
                    cx.background_executor()
                        .timer(Duration::from_millis(300))
                        .await;
                    for step in 0..9 {
                        if step == 5 {
                            // The weekly entry has its own opening transition.
                            for _ in 0..40 {
                                cx.background_executor()
                                    .timer(Duration::from_millis(16))
                                    .await;
                                if window.update(cx, |_, win, cx| {
                                    win.draw(cx).clear(cx);
                                    root.read(cx).motion.opacity == 1.
                                })? {
                                    break;
                                }
                            }
                        }
                        if step == 7 {
                            for _ in 0..60 {
                                cx.background_executor()
                                    .timer(Duration::from_millis(20))
                                    .await;
                                if window
                                    .update(cx, |_, _, cx| root.read(cx).pending_note.is_none())?
                                {
                                    break;
                                }
                            }
                        }
                        window.update(cx, |_, win, cx| -> Result<()> {
                            win.draw(cx).clear(cx);
                            let app = root.read(cx);
                            let entry =
                                app.profile.library.get(&blank).context("missing meeting")?;
                            match step {
                                0 => {
                                    ensure!(
                                        app.tab == Tab::Transcript
                                            && app
                                                .appearance
                                                .observed_bounds("recording-sections", 1)
                                                .is_none()
                                    );
                                    shot(win, "empty-transcript")?;
                                    select(&root, 1, win, cx)?;
                                }
                                1 => {
                                    ensure!(app.tab == Tab::Note && app.editing.is_none());
                                    ensure!(
                                        app.appearance
                                            .observed_bounds("recording-sections", 1)
                                            .is_none()
                                    );
                                    let field =
                                        app.note_field(entry).context("no blank editor")?.clone();
                                    ensure!(!field.focus_handle(cx).is_focused(win));
                                    let (bounds, _, _) =
                                        field.read(cx).dimensions().context("missing layout")?;
                                    shot(win, "empty-note")?;
                                    check_ink(win, field.read(cx), true)?;
                                    click(
                                        f32::from(bounds.left()) + 42.,
                                        f32::from(bounds.top()) + 12.,
                                        win,
                                        cx,
                                    );
                                    ensure!(field.focus_handle(cx).is_focused(win));
                                    field.update(cx, |e, cx| {
                                        e.replace_text_in_range(None, FIRST, win, cx)
                                    });
                                }
                                2 => {
                                    ensure!(app.editing.is_some() && app.pending_note.is_some());
                                    ensure!(entry.notes.is_empty());
                                    select(&root, 0, win, cx)?;
                                }
                                3 => {
                                    ensure!(app.tab == Tab::Transcript && entry.notes == FIRST);
                                    ensure!(app.editing.is_none() && app.pending_note.is_none());
                                    select(&root, 1, win, cx)?;
                                    shot(win, "saved-note")?;
                                }
                                4 => {
                                    root.update(cx, |app, cx| -> Result<()> {
                                        let mut summary = Entry::new("note", "План на неделю");
                                        summary.status = "ready".into();
                                        summary
                                            .extra
                                            .insert("digestKey".into(), json!("weekly/2025-02-21"));
                                        summary.notes = "Встреча в пятницу".into();
                                        app.current = Some(summary.id.clone());
                                        app.tab = app.initial_tab(&summary);
                                        app.profile.library.put(summary)?;
                                        cx.notify();
                                        Ok(())
                                    })?;
                                }
                                5 => {
                                    ensure!(app.tab == Tab::Note && app.motion.opacity == 1.);
                                    ensure!(
                                        app.appearance
                                            .observed_bounds("recording-tabs", 1)
                                            .is_some()
                                    );
                                    ensure!(
                                        app.appearance
                                            .observed_bounds("recording-tabs", 2)
                                            .is_none()
                                    );
                                    shot(win, "weekly-content")?;
                                    select(&root, 1, win, cx)?;
                                    ensure!(root.read(cx).tab == Tab::Tasks);
                                    select(&root, 0, win, cx)?;
                                    root.update(cx, |app, cx| app.edit_note(win, cx));
                                }
                                6 => {
                                    let field =
                                        app.editing.clone().context("missing edit field")?;
                                    field.update(cx, |editor, cx| {
                                        editor.replace_text_in_range(None, "A", win, cx)
                                    });
                                }
                                7 => {
                                    let field =
                                        app.editing.clone().context("missing edit field")?;
                                    let id = app.current.clone().context("missing weekly note")?;
                                    ensure!(
                                        app.pending_note.is_none()
                                            && app
                                                .profile
                                                .library
                                                .get(&id)
                                                .unwrap()
                                                .notes
                                                .contains('A')
                                    );
                                    root.update(cx, |app, _| {
                                        app.profile
                                            .library
                                            .update(&id, json!({"notes":"Новая версия"}))
                                    })?;
                                    field.update(cx, |editor, cx| {
                                        editor.replace_text_in_range(None, "!", win, cx)
                                    });
                                }
                                _ => {
                                    select(&root, 1, win, cx)?;
                                    let app = root.read(cx);
                                    ensure!(
                                        app.tab == Tab::Note
                                            && app.error.is_some()
                                            && app.pending_note.is_some()
                                    );
                                    let id = app.current.as_ref().unwrap();
                                    ensure!(
                                        app.profile.library.get(id).unwrap().notes
                                            == "Новая версия"
                                    );
                                    ensure!(
                                        app.editing
                                            .as_ref()
                                            .unwrap()
                                            .read(cx)
                                            .value()
                                            .contains('!')
                                    );
                                }
                            }
                            Ok(())
                        })??;
                    }
                    window.update(cx, |_, win, _| win.remove_window())
                }
                .await,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing test result")??;
    let profile = Profile::load_with_args(args)?;
    ensure!(profile.library.get(&saved).context("lost meeting")?.notes == FIRST);
    Ok(())
}
