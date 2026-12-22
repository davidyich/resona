use super::{Language, Reference, Resona};
use crate::detail::Tab;
use crate::{Page, Phase, Profile};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, EntityInputHandler, Focusable, Keystroke, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Window, WindowBounds,
    WindowOptions, prelude::*, px,
};
use resona_assistant::{ChatRequest, Provider};
use resona_library::Entry;
use serde_json::Value;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "uses a hidden GPUI window on Windows D3D11"]
fn native_chat() -> Result<()> {
    let temp = tempfile::Builder::new().prefix("resona-chat-").tempdir()?;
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
        "assistantEnabled":true,"assistantProvider":"deepseek","assistantModel":"deepseek-v4-pro","keys":{"deepseek":"LOCAL_MOCK"},"autoIndex":false,"objectMode":"review","showObjects":true,"showTasks":true
    }))?;

    let mut record = Entry::new("meeting", "Синтетическое совещание");
    record.status = "ready".into();
    record.notes = "Original".into();
    record.objects =
        vec![json!({"id":"primary","type":"project","title":"Atlas","aliases":["Артём"],"at":0})];
    let id = record.id.clone();
    let saved = id.clone();
    lib.put(record)?;
    for i in 0..55 {
        let mut e = Entry::new("note", &format!("Fixture {i}"));
        e.status = "ready".into();
        e.notes = format!("Some content {i}");
        e.created_at -= 86_400_000 * (i + 1);
        lib.put(e)?;
    }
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
                    app.tab = Tab::Note;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            *out.borrow_mut() = Some(
                async {
                    let window: AnyWindowHandle = open.await?.into();
                    let root = window.update(cx, |v, _, _| {
                        v.downcast::<Resona>().ok().context("missing chat root")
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

                    for step in [
                        begin, pick, objects, document, edit, send_unsaved, discard, stale, finish, task,
                    ] {
                        window.update(cx, |_, win, cx| step(&root, win, cx))??;
                        for _ in 0..120 {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(8))
                                .await;
                            let ready = window.update(cx, |_, win, cx| {
                                win.draw(cx).clear(cx);
                                let app = root.read(cx);
                                !app.chat.busy() && app.chat.mentions.building.is_none()
                            })?;
                            if ready {
                                break;
                            }
                        }
                    }
                    let target=gpui::size(px(560.),px(410.));
                    window.update(cx,|_,win,_|win.resize(target))?;
                    for _ in 0..50{
                        if window.update(cx, |_,win,_|(win.viewport_size().height-target.height).abs()<px(2.))?{break;}
                        cx.background_executor().timer(std::time::Duration::from_millis(10)).await;
                    }
                    for lang in [Language::En,Language::Ru]{
                        for theme in ["light","dark"]{
                            for glass in [false,true]{
                                window.update(cx,|_,win,cx|{
                                    root.update(cx,|app,cx|{
                                        app.lang=lang;
                                        app.save_setting(json!({"uiLanguage":lang.code(),"glass":glass,"theme":theme}),cx);
                                        app.chat.references=vec![Reference::object(app.current.as_ref().unwrap(),"primary")];
                                    });
                                    let text="line ".repeat(400);
                                    type_query(&root,&text,text.len(),win,cx);
                                })?;
                                for _ in 0..50{
                                    cx.background_executor().timer(std::time::Duration::from_millis(5)).await;
                                    if window.update(cx,|_,win,cx|{win.draw(cx).clear(cx);root.read(cx).chat.mentions.building.is_none()})?{break;}
                                }
                                window.update(cx,|_,win,cx|measure(&root,win,cx,glass))??;
                            }
                        }
                    }
                    window.update(cx, |_, win, cx| {
                        crate::chat::recipes::verify_picker(&root, win, cx)?;
                        crate::chat::sources::verify_popup(&root, win, cx)?;
                        win.remove_window();
                        Ok::<_, anyhow::Error>(())
                    })??;
                    Ok::<_, anyhow::Error>(())
                }
                .await,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing chat result")??;
    let loaded = Profile::load_with_args(args)?;
    let entry = loaded.library.get(&saved).context("missing recording")?;
    ensure!(entry.notes == "Original\n\n## Saved");
    let entries = loaded.library.entries();
    ensure!(entries.len() == 59 && entries.iter().any(|e| e.title == "New project"));
    let task = entries
        .iter()
        .find(|e| e.title == "Follow up")
        .context("missing task")?;
    let topic = &task.objects[0];
    ensure!(
        topic["assignee"] == "Ada"
            && topic["priority"] == "high"
            && topic["durationMinutes"] == 45
            && topic["tags"] == json!(["Urgent"])
    );
    let file = entries
        .into_iter()
        .find(|e| e.title == "Brief")
        .context("missing confirmed document")?;
    ensure!(file.objects[0]["file"]["name"] == "Reviewed.md");
    Ok(())
}

struct Mock(Value);
impl Provider for Mock {
    fn send(&self, r: ChatRequest<'_>) -> resona_assistant::Result<Value> {
        let q: Value = serde_json::from_str(r.body["messages"][1]["content"].as_str().unwrap())?;
        assert!(!q.to_string().contains("LOCAL_MOCK"));
        if self.0.get("mode").is_some() {
            let expected = if self.0["text"] == "## Discard" {
                "Unsaved"
            } else {
                "Original"
            };
            assert_eq!(q["notes"], expected);
            assert!(q.get("history").is_none());
        } else {
            assert_eq!(q["sources"].as_array().unwrap().len(), 1);
            assert!(q["sources"][0].to_string().contains("Atlas"));
        }
        Ok(json!({"choices":[{"message":{"content":self.0.to_string()}}]}))
    }
}
fn bounds(app: &Resona, key: &'static str, index: usize) -> Result<Bounds<Pixels>> {
    app.appearance
        .observed_bounds(key, index)
        .with_context(|| format!("missing {key} {index}"))
}
fn mouse(position: Point<Pixels>, down: bool, win: &mut Window, cx: &mut App) {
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
fn click(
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

fn key(key: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
    ensure!(
        win.dispatch_keystroke(Keystroke::parse(key)?, cx),
        "unhandled {key}"
    );
    win.draw(cx).clear(cx);
    Ok(())
}
fn type_query(root: &Entity<Resona>, text: &str, caret: usize, win: &mut Window, cx: &mut App) {
    root.update(cx, |app, cx| {
        app.chat.active = true;
        app.search_open = true;
        app.chat.mentions.changed();
        app.chat.field.update(cx, |field, cx| {
            field.set_value(text.into(), cx);
            field.place_caret(caret, win, cx);
            field.focus_handle(cx).focus(win, cx);
        });
        cx.notify();
    });
    win.draw(cx).clear(cx);
}
fn begin(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).chat_available());
    type_query(root, "abc@example.com", 15, win, cx);
    ensure!(!root.read(cx).chat.mentions.open());
    type_query(root, "@", 1, win, cx);
    ensure!(root.read(cx).chat.mentions.open());
    Ok(())
}
fn pick(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let m = &root.read(cx).chat.mentions;
    ensure!(m.rows.len() == 50 && m.active == 0 && m.catalog.len() == 57);
    key("up", win, cx)?;
    let m = &root.read(cx).chat.mentions;
    ensure!(
        m.active == 49 && m.scroll.offset().y < px(0.),
        "last suggestion did not scroll into view"
    );
    key("down", win, cx)?;
    ensure!(root.read(cx).chat.mentions.scroll.offset().y == px(0.));
    key("down", win, cx)?;
    key("tab", win, cx)?;
    let app = root.read(cx);
    let id = app.current.as_ref().unwrap().clone();
    ensure!(
        app.chat.references == [Reference::object(&id, "primary")]
            && app.chat.field.read(cx).value().is_empty()
    );
    key("backspace", win, cx)?;
    ensure!(root.read(cx).chat.references.is_empty());
    type_query(root, "@no-match", 9, win, cx);
    ensure!(root.read(cx).chat.mentions.rows.is_empty());
    key("escape", win, cx)?;
    ensure!(root.read(cx).search_open && !root.read(cx).chat.mentions.open());
    let prefix = "Создай MD-файл ";
    let q = format!("{prefix}@артем!");
    type_query(root, &q, q.len() - 1, win, cx);
    ensure!(root.read(cx).chat.mentions.rows.len() == 1);
    key("tab", win, cx)?;
    let app = root.read(cx);
    ensure!(
        app.chat.references == [Reference::object(&id, "primary")]
            && app.chat.field.read(cx).value() == format!("{prefix}!")
            && app.chat.field.read(cx).mention_caret() == Some(prefix.len())
    );
    root.update(cx, |app, cx| {
        app.ask_with(Mock(json!({
        "answer":"## Decision\n\n- One\n- Two\n\n| A | B |\n| --- | --- |\n| C | D |\n\n[1]",
        "proposal":{"type":"project","title":"Артём","description":"Draft"},
        "document":{"title":"Brief","name":"Brief.md","content":"# Decisions\n\n- Item"}
    })),cx)
    });
    Ok(())
}
fn objects(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let app = root.read(cx);
    ensure!(app.chat.turns.len() == 1, "reply {:?}", app.error);
    ensure!(
        app.chat.turns[0]
            .answer()
            .is_some_and(|r| r.document.is_some() && r.proposal.is_some())
    );
    ensure!(app.profile.library.entries().len() == 56);
    click(root, "chat-review-proposal", 0, win, cx)?;
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| app.test_chat_project(cx))?;
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).profile.library.entries().len() == 57);
    Ok(())
}
fn document(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let app = root.read(cx);
    ensure!(
        app.chat.turns[0]
            .answer()
            .is_some_and(|r| r.proposal.is_none())
    );
    root.update(cx, |app, cx| {
        app.chat.active = true;
        app.search_open = true;
        cx.notify();
    });
    win.draw(cx).clear(cx);
    click(root, "chat-review-document", 0, win, cx)?;
    ensure!(root.read(cx).objects.has_editor());
    click(root, "document-actions", 0, win, cx)?;
    ensure!(
        !root.read(cx).objects.has_editor() && root.read(cx).profile.library.entries().len() == 57
    );
    root.update(cx, |app, _| app.search_open = true);
    win.draw(cx).clear(cx);
    click(root, "chat-review-document", 0, win, cx)?;
    root.update(cx, |app, cx| app.test_document_name("../bad.md", cx));
    win.draw(cx).clear(cx);
    click(root, "document-actions", 1, win, cx)?;
    ensure!(root.read(cx).profile.library.entries().len() == 57);
    root.update(cx, |app, cx| app.test_document_name("Reviewed.md", cx));
    win.draw(cx).clear(cx);
    click(root, "document-actions", 1, win, cx)?;
    ensure!(root.read(cx).chat.turns[0].file.is_some() && root.read(cx).objects.has_editor());
    Ok(())
}
fn request_edit(root: &Entity<Resona>, text: &str, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| {
        app.request_note_edit(win, cx);
        ensure!(app.chat.note_edit.is_some() && app.chat.references.len() == 1);
        app.ask_with(Mock(json!({"mode":"append","text":text})), cx);
        Ok(())
    })
}
fn edit(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| {
        app.close_objects_overlay(win, cx);
        app.close_objects_overlay(win, cx);
        app.lang = Language::Ru;
        app.save_setting(json!({"theme":"dark","glass":true,"uiLanguage":"ru"}), cx);
        app.edit_note(win, cx);
        app.editing.as_ref().unwrap().update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..8), "Unsaved", win, cx);
        });
    });
    Ok(())
}
fn send_unsaved(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    ensure!(root.read(cx).pending_note.is_some());
    type_query(root, "Draft", 5, win, cx);
    request_edit(root, "## Discard", win, cx)?;
    let app = root.read(cx);
    ensure!(app.pending_note.is_none() && app.chat.drafts.contains(app.current.as_ref().unwrap()));
    Ok(())
}
fn discard(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let app = root.read(cx);
    ensure!(
        app.chat.turns.len() == 2 && app.chat.field.read(cx).value() == "Draft",
        "edit {:?}",
        app.error
    );
    root.update(cx, |app, cx| {
        app.apply_note_edit(1, win, cx);
        ensure!(app.editing.as_ref().unwrap().read(cx).value() == "Unsaved\n\n## Discard");
        let entry = app
            .profile
            .library
            .get(app.current.as_ref().unwrap())
            .unwrap();
        ensure!(entry.notes == "Original");
        app.resolve_note(false, cx);
        ensure!(app.editing.is_none());
        Ok::<_, anyhow::Error>(())
    })?;
    request_edit(root, "## Stale", win, cx)
}
fn stale(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(app.chat.turns.len() == 3);
        let id = app.current.as_ref().unwrap().clone();
        app.profile
            .library
            .update(&id, json!({"description":"Another version"}))?;
        app.apply_note_edit(2, win, cx);
        ensure!(app.error.take().is_some() && app.editing.is_none());
        Ok(())
    })?;
    request_edit(root, "## Saved", win, cx)
}
fn finish(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(app.chat.turns.len() == 4);
        app.apply_note_edit(3, win, cx);
        ensure!(app.chat.turns[3].applied);
        app.resolve_note(true, cx);
        ensure!(!app.search_open);
        Ok(())
    })?;
    // Applying a change focuses the note, closing the popup. Reopen the
    // composer as a user would, after the editor's focus event is delivered.
    win.draw(cx).clear(cx);
    let size = win.viewport_size();
    let input = Point::new(size.width / 2., size.height - px(62.));
    mouse(input, true, win, cx);
    mouse(input, false, win, cx);
    ensure!(root.read(cx).search_open && root.read(cx).chat.field.focus_handle(cx).is_focused(win));
    click(root, "chat-actions", 2, win, cx)?;
    ensure!(
        root.read(cx).chat.turns.is_empty() && root.read(cx).chat.field.read(cx).value() == "Draft"
    );
    type_query(root, "Suggest a task", 14, win, cx);
    root.update(cx,|app,cx|{
        app.chat.references.push(Reference::object(app.current.as_ref().unwrap(),"primary"));
        app.ask_with(Mock(json!({"answer":"Confirm [project](#resona-object-primary) first.","proposal":{"type":"task","title":"Follow up","priority":"high","durationMinutes":45,"assignee":"Ada","tags":["#Urgent","urgent"]}})),cx)
    });
    Ok(())
}
fn task(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    ensure!(root.read(cx).chat.turns.len() == 1);
    click(root, "chat-review-proposal", 0, win, cx)?;
    ensure!(
        root.read(cx).tasks.has_editor() && root.read(cx).profile.library.entries().len() == 58
    );
    click(root, "task-actions", 2, win, cx)?;
    ensure!(
        !root.read(cx).tasks.has_editor()
            && root.read(cx).chat.turns[0]
                .answer()
                .is_some_and(|r| r.proposal.is_none())
    );
    crate::markdown::REFERENCE_HIT.take();
    type_query(root, "", 0, win, cx);
    let (link, center) = crate::markdown::REFERENCE_HIT
        .take()
        .context("missing assistant link")?;
    ensure!(link.topic.as_deref() == Some("primary"));
    mouse(center, true, win, cx);
    mouse(center, false, win, cx);
    ensure!(root.read(cx).objects.has_editor() && !root.read(cx).search_open);
    key("escape", win, cx)?;
    ensure!(!root.read(cx).objects.has_editor());
    Ok(())
}
fn measure(root: &Entity<Resona>, win: &mut Window, cx: &mut App, glass: bool) -> Result<()> {
    let app = root.read(cx);
    ensure!(
        (win.viewport_size().height - px(410.)).abs() < px(2.),
        "unexpected viewport {:?}",
        win.viewport_size()
    );
    ensure!(
        app.palette.glass == glass,
        "requested glass={glass}, got {}",
        app.palette.glass
    );
    let controls = [
        bounds(app, "chat-actions", 2)?,
        bounds(app, "chat-actions", 3)?,
    ];
    ensure!(
        controls.iter().all(|b| b.top() >= px(0.)
            && b.right() <= win.viewport_size().width
            && b.size.height == px(32.))
            && controls
                .windows(2)
                .all(|p| p[0].top() == p[1].top() && p[0].right() <= p[1].left()),
        "chat actions {controls:?}"
    );
    ensure!(
        app.chat.log.bounds().top() >= controls[0].bottom()
            && app.dock_clearance >= px(132.)
            && app.chat.log.bounds().bottom() <= win.viewport_size().height - app.dock_clearance,
        "chat bounds {:?}, composer clearance {:?}",
        app.chat.log.bounds(),
        app.dock_clearance
    );
    Ok(())
}
