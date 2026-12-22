use super::*;
use crate::objects::review::render_test::click;
use anyhow::{Context as _, Result, ensure};
mod weekly;
pub(in crate::objects) use weekly::check_weekly_file;

fn form(app: &Resona) -> Result<&Form> {
    let Some(Dialog::Editor(edit)) = &app.objects.dialog else {
        anyhow::bail!("missing object form {:?}", app.error)
    };
    Ok(edit)
}
pub(in crate::objects) fn check_picker(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx, |app, cx| app.new_standalone_object(win, cx));
    win.draw(cx).clear(cx);
    // The trigger is in a dialog with its own entrance animation.
    // Sample the anchor once that parent has reached its resting position.
    std::thread::sleep(std::time::Duration::from_millis(250));
    win.draw(cx).clear(cx);
    let bounds = |key, index, cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds(key, index)
            .context(key)
    };
    let heading = bounds("object-heading", 0, cx)?;
    let trigger = bounds("object-heading", 1, cx)?;
    let close = bounds("object-heading", 2, cx)?;
    ensure!(heading.size.height == trigger.size.height && trigger.size.height == close.size.height);
    let action_offset = bounds("object-form-actions", 2, cx)?.top() - heading.top();
    click(root, "object-heading", 1, win, cx)?;
    win.draw(cx).clear(cx);
    let first = bounds("object-kind-options", 0, cx)?;
    ensure!(bounds("object-heading", 1, cx)? == trigger);
    std::thread::sleep(std::time::Duration::from_millis(250));
    win.draw(cx).clear(cx);
    let menu = bounds("object-kind-options", 0, cx)?;
    ensure!(first.size == menu.size && first.left() == menu.left());
    ensure!(bounds("object-heading", 1, cx)? == trigger);
    ensure!(
        (menu.top() - trigger.bottom() - px(5.)).abs() <= px(1.)
            && menu.right() <= win.viewport_size().width - px(12.),
        "object picker {menu:?} for {trigger:?}"
    );
    ensure!(
        bounds("object-form-actions", 2, cx)?.top() - bounds("object-heading", 0, cx)?.top()
            == action_offset,
        "opening the object type list changed the form layout"
    );
    for key in ["home", "enter"] {
        let keystroke = Keystroke::parse(key)?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
    }
    ensure!(form(root.read(cx))?.kind == "person");
    ensure!(!form(root.read(cx))?.kind_picker.is_open());
    click(root, "object-heading", 1, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("alt-right")?, cx));
    win.draw(cx).clear(cx);
    ensure!(form(root.read(cx))?.kind_picker.is_open());
    ensure!(win.dispatch_keystroke(Keystroke::parse("alt-left")?, cx));
    win.draw(cx).clear(cx);
    ensure!(!form(root.read(cx))?.kind_picker.is_open());
    ensure!(form(root.read(cx))?.kind == "person");
    click(root, "object-heading", 1, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(form(root.read(cx))?.kind_picker.is_open());
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    win.draw(cx).clear(cx);
    ensure!(!form(root.read(cx))?.kind_picker.is_open());
    root.update(cx, |app, cx| {
        app.close_objects_overlay(win, cx);
    });
    Ok(())
}
pub(in crate::objects) fn graph_draft(
    app: &mut Resona,
    title: Option<&str>,
    win: &mut Window,
    cx: &mut Context<Resona>,
) -> Result<()> {
    let edit = form(app)?;
    ensure!(edit.graph_draft.is_some());
    ensure!(edit.relations.related == ["graph-0"]);
    ensure!(edit.title.read(cx).focus_handle(cx).is_focused(win));
    app.choose_object_kind("task", win, cx);
    ensure!(form(app)?.kind == "task" && form(app)?.relations.related == ["graph-0"]);
    app.choose_object_kind("person", win, cx);
    ensure!(form(app)?.kind == "person" && form(app)?.relations.related == ["graph-0"]);
    if let Some(title) = title {
        app.choose_object_kind(NEW_KIND, win, cx);
        let edit = form(app)?;
        edit.title
            .update(cx, |field, cx| field.set_value(title.into(), cx));
        edit.custom_name
            .update(cx, |field, cx| field.set_value("Venue".into(), cx));
        edit.type_description
            .update(cx, |field, cx| field.set_value("Places to meet".into(), cx));
        edit.title.focus_handle(cx).focus(win, cx);
    }
    Ok(())
}

impl Resona {
    pub(crate) fn test_chat_project(&mut self, cx: &mut Context<Self>) -> Result<()> {
        ensure!(form(self)?.title.read(cx).value() == "Артём");
        self.save_object_form(cx);
        ensure!(form(self)?.error.is_some());
        form(self)?
            .title
            .update(cx, |field, cx| field.set_value("New project".into(), cx));
        self.save_object_form(cx);
        ensure!(!self.objects.has_editor());
        Ok(())
    }
}

pub(in crate::objects) fn start(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        let lib = &mut app.profile.library;
        let entry = Entry::new("meeting", "Синтетическое совещание");
        let id = entry.id.clone();
        let data = "\u{feff}# Проверка\r\n".as_bytes();
        let fid = Uuid::new_v4().to_string();
        lib.put(entry)?;
        lib.add_attachment(&id, &fid, data, None)?;
        lib.update(
            &id,
            json!({"status":"ready","segments":[
          {"channel":"mic","start":560,"end":1110,"text":"Участник"},
          {"channel":"system","start":560,"end":1310,"text":"Другой участник"}
        ],"objects":[{"id":"draft","title":"Материал","type":"file","at":0,
            "file":{"id":fid,"name":"Синтетика.md","mime":"text/markdown","size":data.len()}}]}),
        )?;
        app.current = Some(id.clone());
        app.tab = Tab::Transcript;
        app.new_recording_object(&id, Some(1), "term", win, cx);
        let edit = form(app)?;
        ensure!(edit.title.read(cx).focus_handle(cx).is_focused(win));
        edit.title
            .update(cx, |field, cx| field.set_value("Термин".into(), cx));
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        let id = app.current.clone().context("missing meeting")?;
        app.save_object_form(cx);
        ensure!(!app.objects.has_editor(), "segment save {:?}", app.error);
        let saved = app
            .profile
            .library
            .get(&id)
            .context("missing saved meeting")?;
        let topic = saved.objects.get(1).context("missing attached object")?;
        let attached = string(&topic["id"]).to_owned();
        ensure!(
            topic["title"] == "Термин"
                && topic["at"].as_f64() == Some(560.)
                && topic["channel"] == "system"
        );
        app.open_object(&id, "draft", cx);
        form(app)?.title.update(cx, |field, cx| {
            field.set_value("Обновлённый материал".into(), cx)
        });
        app.open_object(&id, &attached, cx);
        ensure!(
            form(app)?.blocked(cx)
                && form(app)?
                    .original
                    .as_ref()
                    .is_some_and(|t| t.id() == "draft")
        );
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| {
        app.open_material(win, cx);
        app.close_objects_overlay(win, cx);
        app.open_material(win, cx);
    });
    win.draw(cx).clear(cx);
    Ok(())
}

pub(in crate::objects) fn waiting(app: &Resona) -> bool {
    form(app).is_ok_and(|f| {
        f.material
            .as_ref()
            .is_some_and(|s| s.saving || (s.content.is_none() && s.error.is_none()))
    })
}

pub(in crate::objects) fn save(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        let state = form(app)?.material.as_ref().context("no Markdown file")?;
        ensure!(state.error.is_none(), "{:?}", state.error);
        ensure!(state.editor.read(cx).value() == "# Проверка\n");
        state.editor.focus_handle(cx).focus(win, cx);
        state.editor.update(cx, |field, cx| {
            field.set_value("# Дополнение\n\n**Итоги**\n".into(), cx)
        });
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    root.update(cx, |app, _| -> Result<()> {
        let Some(Dialog::Editor(edit)) = &mut app.objects.dialog else {
            anyhow::bail!("Escape lost a draft")
        };
        edit.material
            .as_mut()
            .context("dirty editor closed on Escape")?
            .preview = true;
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| app.save_material(cx));
    win.draw(cx).clear(cx);
    Ok(())
}

pub(in crate::objects) fn verify(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        let edit = form(app)?;
        ensure!(
            edit.material.is_none(),
            "save failed {:?}",
            edit.material.as_ref().map(|m| m.error)
        );
        ensure!(edit.title.read(cx).value() == "Обновлённый материал");
        app.save_object_form(cx);
        ensure!(!app.objects.has_editor(), "form stale {:?}", app.error);
        let id = app.current.as_ref().context("missing entry")?;
        let entry = app
            .profile
            .library
            .get(id)
            .context("missing updated meeting")?;
        ensure!(entry.objects[0]["title"] == "Обновлённый материал");
        let fid = string(&entry.objects[0]["file"]["id"]);
        ensure!(
            app.profile.library.read_markdown_attachment(id, fid)?.text
                == "\u{feff}# Дополнение\r\n\r\n**Итоги**\r\n"
        );
        let id = id.clone();
        let attached = string(&entry.objects[1]["id"]).to_owned();
        app.open_object(&id, &attached, cx);
        let Some(Dialog::Editor(edit)) = &mut app.objects.dialog else {
            anyhow::bail!("missing entry dialog")
        };
        edit.sources_expanded = true;
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        let id = app.current.clone().context("missing meeting")?;
        app.open_object(&id, "draft", cx);
        ensure!(app.objects.cursor == 1);
        form(app)?.title.focus_handle(cx).focus(win, cx);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("alt-left")?, cx));
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(app.objects.cursor == 0 && form(app)?.title.read(cx).value() == "Термин");
        let id = app.current.clone().context("missing meeting")?;
        let entry = app.profile.library.get(&id).context("missing source")?;
        ensure!(segment_index(&entry.segments, 560., Some("system")) == Some(1));
        ensure!(segment_index(&entry.segments, 600., Some("mic")) == Some(0));
        ensure!(segment_index(&entry.segments, 1500., Some("missing")).is_none());
        app.show_source(id.clone(), Some(560.), Some("system"), cx);
        ensure!(app.objects.source.as_deref() == Some(&id) && app.tab == Tab::Transcript);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        let id = app.current.clone().context("missing source recording")?;
        app.restore_object(win, cx);
        ensure!(form(app)?.title.read(cx).value() == "Термин");
        app.close_objects_overlay(win, cx);
        app.current = Some(id.clone());
        app.new_recording_object(&id, Some(0), "term", win, cx);
        app.choose_object_kind(NEW_KIND, win, cx);
        let edit = form(app)?;
        edit.title
            .update(cx, |field, cx| field.set_value("Институт".into(), cx));
        edit.custom_name
            .update(cx, |field, cx| field.set_value("Учреждение".into(), cx));
        ensure!(!edit.valid(&type_catalog(&app.profile.library), cx));
        edit.type_description.update(cx, |field, cx| {
            field.set_value("Название учреждения".into(), cx)
        });
        edit.relations
            .query
            .update(cx, |field, cx| field.set_value("Новый проект".into(), cx));
        edit.relations.query.focus_handle(cx).focus(win, cx);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    for key in ["down", "up", "enter"] {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled relation key {key}"
        );
        win.draw(cx).clear(cx);
    }
    root.update(cx, |app, cx| -> Result<()> {
        let edit = form(app)?;
        ensure!(
            edit.relations.created.len() == 1 && edit.relations.related.len() == 1,
            "missing relation"
        );
        ensure!(edit.relations.created[0]["type"] == "project");
        ensure!(
            !groups(&app.profile.library)
                .iter()
                .any(|g| g.primary.topic["title"] == "Новый проект")
        );
        app.save_object_form(cx);
        ensure!(!app.objects.has_editor(), "new type save {:?}", app.error);
        let all = groups(&app.profile.library);
        let created = all
            .iter()
            .find(|g| g.primary.topic["title"] == "Институт")
            .context("missing custom institution")?;
        ensure!(
            created.primary.topic["customType"] == "Учреждение"
                && created.primary.topic["channel"] == "mic"
        );
        let project = all
            .iter()
            .find(|g| g.primary.topic["title"] == "Новый проект")
            .context("missing related project")?;
        ensure!(created.links == [project.key.clone()] && project.links == [created.key.clone()]);
        let id = app.current.clone().context("missing meeting")?;
        app.new_recording_object(&id, Some(1), "term", win, cx);
        app.choose_object_kind("task", win, cx);
        ensure!(!app.objects.has_editor() && app.tasks.has_editor());
        app.close_tasks_overlay(win, cx);
        let mut tasks = Entry::new("meeting", "Скрытые объекты");
        tasks.status = "ready".into();
        tasks.objects = vec![
            json!({"id":"hidden","title":"Термин","type":"term","at":0}),
            json!({"id":"visible","title":"Созвониться","type":"task","at":0}),
        ];
        let id = tasks.id.clone();
        app.profile.library.put(tasks)?;
        app.save_setting(json!({"showObjects":false,"showTasks":true}), cx);
        app.tab = Tab::Tasks;
        app.current = Some(id);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx)
            .appearance
            .observed_bounds("recording-objects", 1)
            .is_none()
    );
    click(root, "recording-objects", 0, win, cx)?;
    ensure!(
        root.read(cx).tasks.has_editor() && !root.read(cx).objects.has_editor(),
        "task did not open when objects are hidden"
    );
    root.update(cx, |app, cx| {
        app.close_tasks_overlay(win, cx);
        app.save_setting(json!({"showObjects":true}), cx);
    });
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx)
            .appearance
            .observed_bounds("recording-objects", 1)
            .is_some()
    );
    Ok(())
}

#[::core::prelude::v1::test]
#[ignore = "uses a hidden GPUI window on Windows D3D11"]
fn native_relations() -> Result<()> {
    use crate::{Page, Phase, Profile, editor};
    use std::{cell::RefCell, rc::Rc};
    let temp = tempfile::Builder::new()
        .prefix("resona-relations-ui-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
        "--size=560x820".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    let lib = &mut profile.library;
    lib.update_settings(json!({
        "listen":false,"autoSync":false,"cliEnabled":false,"schedules":{},"recipes":[],"events":[],
        "meetingKeys":{},"assistantEnabled":false,"autoIndex":false,"onboarded":true,
        "modelsReviewed":true,"showObjects":true,"showTasks":true,"theme":"light","uiLanguage":"en"
    }))?;
    let a=lib.create_object(json!({"id":"a","type":"person","title":"Anna","at":0,
        "related":["b","task"],"description":"Ask [@Ben **B**](#resona-object-b) and [@Task](#resona-object-task)."}))?;
    let b = lib.create_object(json!({"id":"b","type":"person","title":"Ben","at":0}))?;
    let task = lib.create_object(json!({"id":"task","type":"task","title":"Task","at":0}))?;
    let mut copy = Entry::new("meeting", "Duplicate");
    copy.status = "ready".into();
    copy.objects = vec![json!({"id":"a2","title":"Anna","type":"person","at":0,"related":["b"]})];
    lib.put(copy)?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        editor::init(cx);
        let opened = cx.open_window(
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
                    app.page = Page::Objects;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let run = async {
                let window: AnyWindowHandle = opened.await?.into();
                let viewport = size(px(560.), px(820.));
                window.update(cx, |_, win, _| win.resize(viewport))?;
                for _ in 0..50 {
                    if window.update(cx, |_, win, _| win.viewport_size().width > px(550.))? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                let root = window.update(cx, |root, _, _| {
                    root.downcast::<Resona>()
                        .ok()
                        .context("missing relation root")
                })??;
                window.update(cx, |_, win, cx| {
                    long_object_description_scrolls(&root, win, cx)
                })??;
                window.update(cx, |_, win, cx| {
                    crate::objects::documents::long_document_preview_scrolls(&root, win, cx)
                })??;
                window.update(cx, |_, win, cx| verify_links(&root, &a, &b, win, cx))??;
                // Input subscriptions are delivered between GPUI updates.
                window.update(cx, |_, win, cx| mention_anna(&root, win, cx))??;
                window.update(cx, |_, win, cx| {
                    persist_links(&root, &a, &b, &task, win, cx)
                })??;
                // The first frame mounts the fields, but the link is still clipped.
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(220))
                    .await;
                window.update(cx, |_, win, cx| unlink_task(&root, &a, win, cx))??;
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            *out.borrow_mut() = Some(run);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing relation result")??;
    let profile = Profile::load_with_args(args)?;
    let all = groups(&profile.library);
    ensure!(
        all.iter().all(|g| g.links.is_empty()),
        "links reappeared after reopen"
    );
    let anna = all
        .iter()
        .find(|g| g.primary.id() == "a")
        .context("missing Anna")?;
    ensure!(anna.primary.topic["description"] == "Ask Ben **B** and Task.");
    Ok(())
}

fn long_object_description_scrolls(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let text = format!(
        "{}End of description.",
        "A long description paragraph.\n\n".repeat(90)
    );
    let (description, title, scroll) = root.update(cx, |app, cx| -> Result<_> {
        app.object_form(None, cx);
        let edit = form(app)?;
        edit.description
            .update(cx, |field, cx| field.set_value("First block".into(), cx));
        edit.description.focus_handle(cx).focus(win, cx);
        Ok((
            edit.description.clone(),
            edit.title.clone(),
            edit.scroll.clone(),
        ))
    })?;
    for _ in 0..2 {
        win.draw(cx).clear(cx);
    }
    let (short_bounds, _, _) = description
        .read(cx)
        .dimensions()
        .context("missing short description layout")?;
    let grip = description
        .read(cx)
        .block_grip_bounds()
        .context("missing block grip")?;
    ensure!(grip.left() == short_bounds.left() - px(22.) && grip.size.width == px(20.));
    click_position(grip.center(), win, cx);
    let actions = crate::editor::Editor::revealed_block_rows(&description, win, cx);
    let below = actions.get(1).context("missing Insert below")?;
    click_position(below.center(), win, cx);
    let blocks = crate::editor::Editor::revealed_block_rows(&description, win, cx);
    ensure!(blocks.len() == 8, "could not choose a block type");
    click_position(blocks[6].center(), win, cx);
    ensure!(description.read(cx).value() == "First block\n\n```\n\n```");
    ensure!(description.focus_handle(cx).is_focused(win));
    ensure!(win.dispatch_keystroke(Keystroke::parse("ctrl-z")?, cx));
    win.draw(cx).clear(cx);
    for key in ["f2", "enter", "escape", "escape"] {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled {key}"
        );
        for _ in 0..2 {
            win.draw(cx).clear(cx);
        }
        ensure!(
            root.read(cx).objects.has_editor(),
            "block menu closed the form at {key}"
        );
    }
    ensure!(description.read(cx).value() == "First block");
    ensure!(description.focus_handle(cx).contains_focused(win, cx));
    description.update(cx, |field, cx| {
        field.focus_handle(cx).focus(win, cx);
        field.select_all_text(win, cx);
        field.replace_text_in_range(None, &text, win, cx);
        field.place_caret(0, win, cx);
    });
    win.draw(cx).clear(cx);
    let (bounds, _, _) = description
        .read(cx)
        .dimensions()
        .context("missing description layout")?;
    ensure!(bounds.size.height > short_bounds.size.height);
    ensure!(bounds.size.height > scroll.bounds().size.height);
    let save_button = || {
        root.read(cx)
            .appearance
            .observed_bounds("object-form-actions", 2)
    };
    let initial_action = save_button().context("missing save action")?;
    let initial_title = root
        .read(cx)
        .appearance
        .observed_bounds("object-heading", 0)
        .context("missing title")?;
    // The entire modal slides in by 5px. Measure against its scrollport,
    // so the test still catches any movement of the actions within it.
    let panel_origin = scroll.bounds().origin;
    ensure!(initial_action.bottom() < win.viewport_size().height);

    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: point(bounds.center().x, bounds.top() + px(24.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-160.))),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    let after_wheel = scroll.offset().y;
    ensure!(
        after_wheel < px(0.),
        "the description swallowed panel scrolling"
    );
    ensure!(win.dispatch_keystroke(Keystroke::parse("ctrl-end")?, cx));
    for _ in 0..2 {
        win.refresh();
        win.draw(cx).clear(cx);
    }
    let end = text.encode_utf16().count();
    let last = description
        .update(cx, |field, cx| {
            field.bounds_for_range(end - 1..end, bounds, win, cx)
        })
        .context("missing final text position")?;
    ensure!(scroll.offset().y < after_wheel);
    ensure!(last.top() >= scroll.bounds().top() && last.bottom() <= scroll.bounds().bottom());
    ensure!(description.focus_handle(cx).is_focused(win));
    let final_action = root
        .read(cx)
        .appearance
        .observed_bounds("object-form-actions", 2);
    let mut expected = initial_action;
    expected.origin += scroll.bounds().origin - panel_origin;
    ensure!(
        final_action == Some(expected),
        "action moved from {initial_action:?} to {final_action:?}"
    );
    let mut expected = initial_title;
    expected.origin += scroll.bounds().origin - panel_origin;
    ensure!(
        root.read(cx)
            .appearance
            .observed_bounds("object-heading", 0)
            == Some(expected)
    );
    click(root, "object-heading", 0, win, cx)?;
    ensure!(
        title.focus_handle(cx).is_focused(win),
        "could not focus the title after scrolling"
    );
    root.update(cx, |app, cx| {
        app.objects.dismiss();
        app.focus.focus(win, cx);
        cx.notify();
    });
    Ok(())
}

fn remove_chip(root: &Entity<Resona>, index: usize, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    let bounds = root
        .read(cx)
        .appearance
        .observed_bounds("related-objects", index)
        .context("missing linked object")?;
    ensure!(
        bounds.size.height == px(FIELD_HEIGHT) && bounds.size.width >= px(144.),
        "bad chip size {bounds:?}"
    );
    let position = point(bounds.right() - px(18.), bounds.center().y);
    ensure!(
        position.x < win.viewport_size().width && position.y < win.viewport_size().height,
        "offscreen unlink {bounds:?}"
    );
    win.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    click_position(position, win, cx);
    let edit = form(root.read(cx))?;
    ensure!(
        edit.relations.query.focus_handle(cx).is_focused(win),
        "unlink lost keyboard focus"
    );
    Ok(())
}

fn click_position(position: Point<Pixels>, win: &mut Window, cx: &mut App) {
    let button = MouseButton::Left;
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
}

fn object_action(root: &Entity<Resona>, save: bool, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    let count = (0..8)
        .take_while(|i| {
            root.read(cx)
                .appearance
                .observed_bounds("object-form-actions", *i)
                .is_some()
        })
        .count();
    ensure!(count >= 2, "missing form actions");
    click(
        root,
        "object-form-actions",
        count - if save { 1 } else { 2 },
        win,
        cx,
    )?;
    win.draw(cx).clear(cx);
    Ok(())
}

fn verify_links(
    root: &Entity<Resona>,
    a: &str,
    b: &str,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let revision = root.read(cx).profile.library.revision();
    root.update(cx, |app, cx| app.open_object(b, "b", cx));
    win.draw(cx).clear(cx);
    click(root, "related-objects", 0, win, cx)?;
    win.draw(cx).clear(cx);
    let linked = form(root.read(cx))?;
    ensure!(linked.title.read(cx).value() == "Anna");
    ensure!(linked.title.focus_handle(cx).is_focused(win));
    root.update(cx, |app, cx| app.navigate_object(false, win, cx));
    ensure!(form(root.read(cx))?.title.read(cx).value() == "Ben");
    remove_chip(root, 0, win, cx)?;
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(
            form(app)?.relations.unlinked.len() == 1,
            "incoming unlink was not staged"
        );
        app.open_object(a, "a", cx);
        ensure!(
            form(app)?.blocked(cx),
            "navigation dropped an incoming-only change"
        );
        ensure!(app.profile.library.revision() == revision);
        Ok(())
    })?;
    object_action(root, false, win, cx)?;
    ensure!(!root.read(cx).objects.has_editor(), "cancel left form open");
    ensure!(root.read(cx).profile.library.revision() == revision);
    root.update(cx, |app, cx| app.open_object(a, "a", cx));
    remove_chip(root, 0, win, cx)?;
    let edit = form(root.read(cx))?;
    ensure!(
        edit.description.read(cx).value() == "Ask Ben **B** and [@Task](#resona-object-task).",
        "formatted label changed: {:?}",
        edit.description.read(cx).value()
    );
    ensure!(edit.relations.related == ["task"]);
    object_action(root, false, win, cx)?;
    ensure!(root.read(cx).profile.library.revision() == revision);
    root.update(cx, |app, cx| {
        app.lang = Language::Ru;
        app.save_setting(json!({"theme":"dark"}), cx);
        app.open_object(b, "b", cx)
    });
    remove_chip(root, 0, win, cx)?;
    Ok(())
}

fn mention_anna(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let field = form(root.read(cx))?.description.clone();
    field.focus_handle(cx).focus(win, cx);
    win.draw(cx).clear(cx);
    field.update(cx, |field, cx| {
        field.replace_text_in_range(None, "@", win, cx)
    });
    for _ in 0..2 {
        win.refresh();
        win.draw(cx).clear(cx);
    }
    let search = field
        .read(cx)
        .reference_search_field()
        .context("missing @ popup")?;
    ensure!(search.focus_handle(cx).is_focused(win));
    search.update(cx, |field, cx| {
        field.replace_text_in_range(None, "Anna", win, cx)
    });
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("enter")?, cx));
    Ok(())
}

fn persist_links(
    root: &Entity<Resona>,
    a: &str,
    b: &str,
    task: &str,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    win.draw(cx).clear(cx);
    let field = form(root.read(cx))?.description.clone();
    ensure!(
        form(root.read(cx))?.relations.unlinked.is_empty(),
        "mention did not restore grouped edge: {:?}, open={} pending={:?}",
        field.read(cx).value(),
        field.read(cx).reference_open(),
        form(root.read(cx))?.relations.unlinked
    );
    remove_chip(root, 0, win, cx)?;
    ensure!(field.read(cx).value().trim() == "Anna");
    let before = root.read(cx).profile.library.revision();
    root.update(cx, |app, _| app.fixture_analysis(a));
    object_action(root, true, win, cx)?;
    ensure!(
        root.read(cx).profile.library.revision() == before && root.read(cx).objects.has_editor(),
        "analysis did not block the reverse side"
    );
    root.update(cx, |app, cx| {
        app.cancel_analysis(a, cx);
        app.error = None;
    });
    object_action(root, true, win, cx)?;
    let app = root.read(cx);
    ensure!(!app.objects.has_editor(), "save failed {:?}", app.error);
    ensure!(app.profile.library.get(b).unwrap().objects[0]["description"] == "Anna");
    ensure!(app.profile.library.get(a).unwrap().objects[0]["related"] == json!(["task"]));
    root.update(cx, |app, cx| app.edit_task_by_id(task, "task", win, cx));
    win.draw(cx).clear(cx);
    click(root, "task-timing", 2, win, cx)
}

fn unlink_task(root: &Entity<Resona>, a: &str, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    let bounds = root
        .read(cx)
        .appearance
        .observed_bounds("related-objects", 0)
        .context("missing incoming task link after opening Details")?;
    ensure!(bounds.size.height == px(34.) && bounds.size.width >= px(31.));
    let unlink = point(bounds.right() - px(15.5), bounds.center().y);
    ensure!(unlink.x < win.viewport_size().width && unlink.y < win.viewport_size().height);
    click_position(unlink, win, cx);
    click(root, "task-actions", 3, win, cx)?;
    win.draw(cx).clear(cx);
    let app = root.read(cx);
    ensure!(!app.tasks.has_editor(), "task save failed");
    ensure!(app.profile.library.get(a).unwrap().objects[0]["related"] == json!([]));
    Ok(())
}
