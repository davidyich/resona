use crate::{Page, Profile, Resona, editor, setup::Phase};
use anyhow::{Context as _, Result, ensure};
use gpui::Focusable;
use gpui::{
    AnyWindowHandle, App, Entity, EntityInputHandler, Keystroke, ListOffset, Window, WindowOptions,
    prelude::*, px, size,
};
use resona_library::Entry;
use serde_json::json;
use std::{cell::RefCell, rc::Rc, time::Duration};

#[test]
#[ignore = "uses a hidden GPUI window with D3D11 and synthetic search data"]
fn native_search() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut profile = Profile::load_with_args([
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=ru".into(),
        "--size=560x410".into(),
    ])?;
    profile.phase = Phase::Library;
    profile.library.update_settings(
        json!({"showDictations":false,"listen":false,"autoSync":false,"cliEnabled":false}),
    )?;
    let mut entry = Entry::new("meeting", "Синтетическая запись");
    let id = entry.id.clone();
    entry.status = "ready".into();
    entry.notes = "Проверка прототипа в заметке".into();
    entry.description = Some("Проверка прототипа в описании".into());
    entry.segments = serde_json::from_value(json!([
        {"start":50,"end":300,"channel":"mic","text":"а".repeat(780)},
        {"start":8000,"end":9500,"channel":"system","text":"Проверка прототипа в разговоре."}
    ]))?;
    profile.library.put(entry)?;
    let mut hidden = Entry::new("dictation", "Проверка прототипа");
    hidden.notes = "Проверка прототипа в скрытой диктовке".into();
    hidden.status = "ready".into();
    profile.library.put(hidden)?;
    for i in 1..=16 {
        let mut note = Entry::new("note", &format!("Keyboard {i}"));
        note.status = "ready".into();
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
                ..Default::default()
            },
            move |win, cx| cx.new(|cx| Resona::new(profile, win, cx)),
        );
        cx.spawn(async move |cx| {
            let test = async {
                let window: AnyWindowHandle = open.await?.into();
                let viewport = size(px(560.), px(410.));
                window.update(cx, |_, win, _| win.resize(viewport))?;
                for step in 0..=30 {
                    let mut done = false;
                    for _ in 0..150 {
                        cx.background_executor()
                            .timer(Duration::from_millis(12))
                            .await;
                        done = window.update(cx, |root, win, cx| {
                            if win.viewport_size() != viewport {
                                return Ok(false);
                            }
                            let app = root.downcast::<Resona>().ok().context("missing view")?;
                            exercise(&app, &id, step, win, cx)
                        })??;
                        if done {
                            break;
                        }
                    }
                    ensure!(done, "search step {step} timed out");
                }
                window.update(cx, |_, win, _| win.remove_window())?;
                anyhow::Ok(())
            }
            .await;
            *out.borrow_mut() = Some(test);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("no GPUI result")?
}

fn exercise(
    root: &Entity<Resona>,
    id: &str,
    step: usize,
    win: &mut Window,
    cx: &mut App,
) -> Result<bool> {
    let press = |key: &'static str, win: &mut Window, cx: &mut App| -> Result<()> {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled {key}"
        );
        Ok(())
    };
    win.draw(cx).clear(cx);
    let search = root.read(cx).search.clone();
    let input = |text: &str, win: &mut Window, cx: &mut App| {
        search.update(cx, |field, cx| {
            field.replace_text_in_range(None, text, win, cx)
        })
    };
    match step {
        0 => press("ctrl-л", win, cx)?,
        1 => {
            ensure!(root.read(cx).search_open && search.focus_handle(cx).is_focused(win));
            input("Проверка", win, cx);
            press("shift-enter", win, cx)?;
            input("прототипа", win, cx);
        }
        2 => {
            let app = root.read(cx);
            ensure!(search.read(cx).value() == "Проверка\nпрототипа");
            let (bounds, lines, height) = search.read(cx).dimensions().context("missing input")?;
            ensure!(
                lines == 2 && height == px(22.) && bounds.size.height == height * 2.,
                "two visible lines: {bounds:?} {lines} {height:?}"
            );
            if app.hits.is_empty() {
                return Ok(false);
            }
            ensure!(app.hits.len() == 1 && app.hits[0].id == id);
            press("up", win, cx)?;
            ensure!(
                search.focus_handle(cx).is_focused(win),
                "up inside a multiline query left the editor"
            );
            search.update(cx, |field, cx| {
                field.place_caret(field.value().len(), win, cx)
            });
            press("down", win, cx)?;
            ensure!(root.read(cx).find.options[0].is_focused(win));
            win.draw(cx).clear(cx);
            press("up", win, cx)?;
            ensure!(search.focus_handle(cx).is_focused(win));
            win.draw(cx).clear(cx);
            press("enter", win, cx)?;
        }
        3 => {
            let app = root.read(cx);
            ensure!(app.page == Page::Search && !app.search_open);
            if app.search_scroll().is_none() {
                return Ok(false);
            }
            ensure!(app.find.full.len() == 3 && app.find.full.iter().all(|h| h.id == id));
            let hit = app
                .find
                .full
                .iter()
                .find(|h| h.at == Some(8000.))
                .context("missing timestamp")?
                .clone();
            root.update(cx, |app, cx| app.follow_hit(&hit, win, cx));
        }
        4 => {
            let app = root.read(cx);
            ensure!(
                app.current.as_deref() == Some(id)
                    && app
                        .reader
                        .selection()
                        .is_some_and(|(selected, _)| selected == 1)
            );
            press("alt-left", win, cx)?;
        }
        5 => {
            let app = root.read(cx);
            ensure!(app.current.is_none() && app.page == Page::Search && app.find.full.len() == 3);
            press("alt-right", win, cx)?;
        }
        6 => {
            let app = root.read(cx);
            ensure!(app.current.as_deref() == Some(id));
            ensure!(
                app.reader
                    .selection()
                    .is_some_and(|(selected, _)| selected == 1),
                "forward navigation lost the matched turn"
            );
            press("escape", win, cx)?;
        }
        7 => {
            ensure!(root.read(cx).page == Page::Search && root.read(cx).current.is_none());
            root.update(cx, |app, cx| {
                let stale = app
                    .find
                    .full
                    .iter()
                    .find(|h| h.field == "notes")
                    .context("missing note hit")?
                    .clone();
                app.profile
                    .library
                    .update(id, json!({"notes":"Обновлённая заметка"}))?;
                ensure!(
                    app.search_scroll().is_none(),
                    "old results survived the edit"
                );
                app.follow_hit(&stale, win, cx);
                ensure!(app.current.is_none(), "an old result could still be opened");
                anyhow::Ok(())
            })?;
        }
        8 => {
            let app = root.read(cx);
            if app.find.full.len() != 2 {
                return Ok(false);
            }
            ensure!(app.find.full.iter().all(|hit| hit.field != "notes"));
            press("ctrl-k", win, cx)?;
        }
        9 => input("Обновлённая", win, cx),
        10 => {
            let app = root.read(cx);
            if app.hits.is_empty() {
                return Ok(false);
            }
            ensure!(search.read(cx).value() == "Обновлённая" && app.hits[0].field == "notes");
            press("escape", win, cx)?;
        }
        11 => {
            ensure!(!root.read(cx).search_open && root.read(cx).page == Page::Search);
            press("alt-left", win, cx)?;
        }
        12 => {
            ensure!(root.read(cx).page == Page::Library);
            press("alt-right", win, cx)?;
        }
        13 => {
            ensure!(
                root.read(cx).page == Page::Search
                    && root.read(cx).find.query == "Проверка\nпрототипа"
                    && search.read(cx).value() == "Проверка\nпрототипа"
            );
            press("ctrl-k", win, cx)?;
        }
        14 => input(&"Длинный запрос ".repeat(110), win, cx),
        15 => {
            let (bounds, lines, _) = search.read(cx).dimensions().context("missing long input")?;
            ensure!(
                lines > 6 && (bounds.size.height - px(88.4)).abs() <= px(1.),
                "query height: {bounds:?} {lines} lines"
            );
            press("ctrl-a", win, cx)?;
            input("Одна строка", win, cx);
        }
        16 => {
            let (bounds, lines, _) = search
                .read(cx)
                .dimensions()
                .context("missing short input")?;
            ensure!(lines == 1 && bounds.size.height == px(22.));
            press("ctrl-a", win, cx)?;
            input("Keyboard", win, cx);
        }
        17 => {
            if root.read(cx).hits.len() != 16 {
                return Ok(false);
            }
            press("ctrl-a", win, cx)?;
            press("down", win, cx)?;
            ensure!(
                search.focus_handle(cx).is_focused(win),
                "selection was stolen by a suggestion"
            );
            search.update(cx, |field, cx| field.place_caret(2, win, cx));
            press("up", win, cx)?;
            ensure!(root.read(cx).find.options[15].is_focused(win));
        }
        18 => {
            let list = &root.read(cx).find.matches_scroll;
            if list.offset().y >= px(0.) {
                return Ok(false);
            }
            ensure!(
                list.bounds().size.height <= px(187.),
                "suggestions cover the dock: {:?}",
                list.bounds()
            );
            press("down", win, cx)?;
            ensure!(root.read(cx).find.options[15].is_focused(win));
            press("up", win, cx)?;
            ensure!(root.read(cx).find.options[14].is_focused(win));
            win.draw(cx).clear(cx);
            press("escape", win, cx)?;
            ensure!(!root.read(cx).search_open && root.read(cx).focus.is_focused(win));
        }
        19 => press("ctrl-k", win, cx)?,
        20 => input("Keyboar", win, cx),
        21 => {
            if root.read(cx).hits.len() != 16 {
                return Ok(false);
            }
            ensure!(root.read(cx).find.matches_scroll.offset().y == px(0.));
            press("down", win, cx)?;
            ensure!(root.read(cx).find.options[0].is_focused(win));
        }
        22 => {
            let target = root.read(cx).hits[0].id.clone();
            press("enter", win, cx)?;
            ensure!(
                !root.read(cx).search_open
                    && root.read(cx).current.as_deref() == Some(target.as_str())
            );
        }
        23 => root.update(cx, |app, cx| app.show_results("Keyboard".into(), win, cx)),
        24 => {
            let app = root.read(cx);
            let Some(list) = app.search_scroll() else {
                return Ok(false);
            };
            ensure!(list.item_count() == 17);
            list.scroll_to(ListOffset {
                item_ix: 6,
                offset_in_item: px(8.),
            });
        }
        25 => {
            ensure!(root.read(cx).find.result_top().item_ix == 6);
            root.update(cx, |app, cx| {
                app.show_results("Обновлённая".into(), win, cx)
            });
        }
        26 => {
            let app = root.read(cx);
            if app.search_scroll().is_none() {
                return Ok(false);
            }
            ensure!(app.find.full.len() == 1 && app.find.full[0].field == "notes");
            press("back", win, cx)?;
        }
        27 => {
            let app = root.read(cx);
            if app.search_scroll().is_none() {
                return Ok(false);
            }
            ensure!(search.read(cx).value() == "Keyboard" && app.find.full.len() == 16);
            ensure!(
                app.find.result_top()
                    == ListOffset {
                        item_ix: 6,
                        offset_in_item: px(8.)
                    }
            );
            press("forward", win, cx)?;
        }
        28 => {
            let app = root.read(cx);
            if app.search_scroll().is_none() {
                return Ok(false);
            }
            ensure!(
                search.read(cx).value() == "Обновлённая"
                    && app.find.result_top() == ListOffset::default()
            );
            let hit = app
                .find
                .full
                .first()
                .context("missing edited note")?
                .clone();
            root.update(cx, |app, cx| app.follow_hit(&hit, win, cx));
        }
        29 => {
            let app = root.read(cx);
            ensure!(app.current.as_deref() == Some(id));
            ensure!(app.tab == crate::detail::Tab::Note);
            press("back", win, cx)?;
        }
        30 => {
            let app = root.read(cx);
            ensure!(app.current.is_none() && app.page == Page::Search);
            ensure!(app.find.query == "Обновлённая" && app.find.full.len() == 1);
        }
        _ => unreachable!(),
    }
    Ok(true)
}
