use super::{Language, Resona, Review, Tab};
use crate::{Page, Phase, Profile};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, Window, WindowBounds, WindowOptions, point,
    prelude::*, px,
};
use resona_library::Entry;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "uses a hidden GPUI window on Windows D3D11"]
fn native_suggestions() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-suggestions-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
        "--size=560x670".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    let lib = &mut profile.library;
    lib.update_settings(json!({
        "listen":false,"cliEnabled":false,"autoSync":false,"recipes":[],"schedules":{},"events":[],
        "meetingKeys":{},"modelsReviewed":true,"onboarded":true,"uiLanguage":"en","theme":"light",
        "assistantEnabled":false,"autoIndex":false,"objectMode":"manual","showObjects":true,"showTasks":false
    }))?;
    let mut record = Entry::new("meeting", "Синтетическое совещание");
    record.status = "ready".into();
    record.notes = "Alias и описание".into();
    record.extra.insert("suggestions".into(),json!([
        {"id":"s0","type":"project","title":"Alias","at":0,"origin":"analysis","noteQuote":"Alias","related":["s1"]},
        {"id":"s1","type":"project","title":"Новый","at":0,"origin":"analysis","related":["s0"]},
        {"id":"s2","type":"term","title":"Слово","at":0,"origin":"analysis"},
        {"id":"s3","type":"term","title":"Архив","at":0,"origin":"analysis"},
        {"id":"s4","type":"person","title":"Ada","at":0,"origin":"analysis"},
        {"id":"s5","type":"person","title":"Grace","at":0,"origin":"analysis"},
        {"id":"s6","type":"person","title":"James","at":0,"origin":"analysis"},
        {"id":"s7","type":"person","title":"Frank","at":0,"origin":"analysis"},
        {"id":"s8","type":"task","title":"Задача","at":0,"origin":"analysis"}
    ]));
    let id = record.id.clone();
    let saved = id.clone();
    lib.put(record)?;
    lib.create_object(json!({"id":"canonical","type":"project","title":"Canonical","aliases":["Alias"],"at":0,"origin":"manual"}))?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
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
                    app.page = Page::Library;
                    app.current = Some(id);
                    app.tab = Tab::Tasks;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            *out.borrow_mut() = Some(
                async {
                    let window: AnyWindowHandle = open.await?.into();
                    let root = window.update(cx, |v, _, _| {
                        v.downcast::<Resona>().ok().context("missing review root")
                    })??;

                    let target = gpui::size(px(560.), px(670.));
                    window.update(cx, |_, win, _| win.resize(target))?;
                    for _ in 0..50 {
                        if window.update(cx, |_, win, _| {
                            (win.viewport_size().width - target.width).abs() < px(2.)
                                && (win.viewport_size().height - target.height).abs() < px(2.)
                        })? {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(10))
                            .await;
                    }
                    window.update(cx, |_, win, cx| exercise(&root, win, cx))??;
                    window.update(cx, |_, win, _| win.remove_window())?;
                    Ok::<_, anyhow::Error>(())
                }
                .await,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing review result")??;
    let loaded = Profile::load_with_args(args)?;
    let entry = loaded.library.get(&saved).context("missing recording")?;
    ensure!(
        entry.objects.len() == 1
            && entry.objects[0]["id"] == "s1"
            && entry.objects[0]["related"] == json!(["canonical"])
    );
    let links = &entry.extra["objectLinks"];
    ensure!(
        links[0]["topicId"] == "canonical"
            && links[0]["noteQuote"] == "Alias"
            && links[0]["related"] == json!(["s1"])
    );
    let pending = entry.extra["suggestions"].as_array().unwrap();
    ensure!(
        pending.len() == 5
            && pending.last().unwrap()["id"] == "s8"
            && !pending.iter().any(|i| i["type"] == "term")
    );
    Ok(())
}

fn review(app: &Resona) -> &Review {
    &app.objects.review
}
fn bounds(app: &Resona, key: &'static str, index: usize) -> Result<Bounds<Pixels>> {
    app.appearance
        .observed_bounds(key, index)
        .with_context(|| format!("missing {key} {index}"))
}
pub(in crate::objects) fn mouse(
    position: Point<Pixels>,
    down: bool,
    win: &mut Window,
    cx: &mut App,
) {
    let button = MouseButton::Left;
    win.dispatch_event(
        if down {
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            })
        },
        cx,
    );
    win.draw(cx).clear(cx);
}
pub(crate) fn click(
    root: &Entity<Resona>,
    key: &'static str,
    index: usize,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let center = bounds(root.read(cx), key, index)?.center();
    ensure!(
        center.y > px(0.) && center.y < win.viewport_size().height,
        "offscreen {key} {index} {center:?}"
    );
    mouse(center, true, win, cx);
    mouse(center, false, win, cx);
    Ok(())
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    {
        let s = review(root.read(cx));
        ensure!(
            s.rows.len() == 8
                && s.rows[0]["existingId"] == "canonical"
                && s.rows[0]["title"] == "Canonical",
            "rows {} at {:?}",
            s.rows.len(),
            win.viewport_size()
        );
        s.scroll.set_offset(point(
            px(0.),
            s.scroll.offset().y + px(160.) - s.bounds.borrow()[0].top(),
        ));
    }
    win.draw(cx).clear(cx);
    let at = |i: usize, cx: &App| review(root.read(cx)).bounds.borrow()[i].center();
    mouse(at(0, cx), true, win, cx);
    ensure!(review(root.read(cx)).label(Language::En) == "Link");
    for i in [2, 1] {
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: at(i, cx),
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        ensure!(
            review(root.read(cx)).selected.len() == i + 1,
            "drag range {i} {:?}",
            review(root.read(cx)).selected
        );
    }
    mouse(at(1, cx), false, win, cx);
    ensure!(review(root.read(cx)).drag.is_none());
    review(root.read(cx)).focus[3].clone().focus(win, cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("shift-space")?, cx));
    win.draw(cx).clear(cx);
    ensure!(review(root.read(cx)).selected.len() == 4);
    for l in [Language::En, Language::Ru] {
        for theme in ["light", "dark"] {
            for glass in [false, true] {
                root.update(cx, |app, cx| {
                    app.lang = l;
                    app.save_setting(
                        json!({"theme":theme,"glass":glass,"uiLanguage":l.code()}),
                        cx,
                    );
                });
                win.draw(cx).clear(cx);
                let app = root.read(cx);
                let p = app.palette;
                ensure!(
                    p.glass == glass && (p.ink.l > 0.5) == (theme == "dark"),
                    "glass unsupported for {theme} {glass}"
                );
                ensure!(if glass {
                    p.secondary.a < 0.1 && p.panel.a < 0.1 && p.active.a > p.panel.a
                } else {
                    p.secondary.a == 1. && p.panel.a == 1.
                });
                for (id, left, right) in [("review-tools", 0, 2), ("review-actions", 1, 2)] {
                    let a = bounds(app, id, left)?;
                    let b = bounds(app, id, right)?;
                    ensure!(
                        a.right() <= b.left()
                            && a.top() == b.top()
                            && a.size.height == px(36.)
                            && b.size.height == px(36.)
                            && b.right() <= win.viewport_size().width,
                        "misaligned {id} {a:?} {b:?}"
                    );
                }
            }
        }
    }
    click(root, "review-tools", 0, win, cx)?;
    ensure!(review(root.read(cx)).choosing);
    let previous = review(root.read(cx)).selected.clone();
    ensure!(win.dispatch_keystroke(Keystroke::parse("down")?, cx));
    win.draw(cx).clear(cx);
    ensure!(review(root.read(cx)).choosing && review(root.read(cx)).selected == previous);
    ensure!(win.dispatch_keystroke(Keystroke::parse("enter")?, cx));
    win.draw(cx).clear(cx);
    ensure!(review(root.read(cx)).selected.is_empty() && review(root.read(cx)).visible == [0, 1]);
    click(root, "review-tools", 2, win, cx)?;
    ensure!(review(root.read(cx)).label(Language::En) == "Apply");
    click(root, "review-actions", 1, win, cx)?;
    ensure!(review(root.read(cx)).rejecting);
    click(root, "review-actions", 2, win, cx)?;
    ensure!(!review(root.read(cx)).rejecting && review(root.read(cx)).all_visible());
    root.update(cx, |app, cx| -> Result<()> {
        app.profile.library.update(
            &app.current.clone().unwrap(),
            json!({"description":"New data"}),
        )?;
        app.review_submit(false, cx);
        ensure!(review(app).error.is_some() && review(app).selected.len() == 2);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    click(root, "review-actions", 2, win, cx)?;
    ensure!(review(root.read(cx)).rows.len() == 6 && review(root.read(cx)).filter.is_empty());
    click(root, "review-tools", 0, win, cx)?;
    let previous = review(root.read(cx)).selected.clone();
    ensure!(win.dispatch_keystroke(Keystroke::parse("down")?, cx));
    win.draw(cx).clear(cx);
    ensure!(review(root.read(cx)).choosing && review(root.read(cx)).selected == previous);
    ensure!(win.dispatch_keystroke(Keystroke::parse("enter")?, cx));
    win.draw(cx).clear(cx);
    click(root, "review-tools", 2, win, cx)?;
    ensure!(
        review(root.read(cx)).label(Language::En) == "Add"
            && review(root.read(cx)).selected.len() == 2
    );
    click(root, "review-actions", 1, win, cx)?;
    click(root, "review-actions", 3, win, cx)?;
    ensure!(review(root.read(cx)).rows.len() == 4 && review(root.read(cx)).selected.is_empty());
    root.update(cx, |app, cx| {
        app.save_setting(json!({"objectMode":"off"}), cx)
    });
    win.draw(cx).clear(cx);
    ensure!(review(root.read(cx)).rows.is_empty());
    Ok(())
}
