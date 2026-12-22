use super::export::Export;
use super::*;
use crate::{Page, markdown::REFERENCE_HIT, objects::review::render_test::mouse};

fn capture(_win: &mut Window, _name: &str) -> Result<()> {
    #[cfg(feature = "gpu-probe")]
    if let Some(dir) = std::env::var_os("RESONA_UI_ARTIFACTS") {
        _win.render_to_image()?
            .save(std::path::PathBuf::from(dir).join(format!("attachment-{_name}.png")))?;
    }
    Ok(())
}

async fn wait_for_export(
    window: AnyWindowHandle,
    root: &Entity<Resona>,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    for _ in 0..100 {
        if window.update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            form(root.read(cx)).is_ok_and(|f| !matches!(f.export, Export::Pending))
        })? {
            return Ok(());
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    anyhow::bail!("attachment export timed out")
}

fn click_reference(topic: Option<&str>, win: &mut Window, cx: &mut App) -> Result<()> {
    REFERENCE_HIT.take();
    win.refresh();
    win.draw(cx).clear(cx);
    let (link, pos) = REFERENCE_HIT.take().context("missing material link")?;
    ensure!(link.topic.as_deref() == topic, "{link:?} at {pos:?}");
    mouse(pos, true, win, cx);
    mouse(pos, false, win, cx);
    Ok(())
}

pub(in crate::objects) async fn check_weekly_file(
    window: AnyWindowHandle,
    root: &Entity<Resona>,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let copy = temp.path().join("Brief.md");
    let path = copy.clone();
    let (target, report) = window.update(cx, |_, win, cx| -> Result<_> {
        let ids =
            root.update(cx, |app, cx| -> Result<_> {
                let lib = &mut app.profile.library;
                let mut note = Entry::new("note", "Review checklist");
                note.status = "ready".into();
                let target = note.id.clone();
                lib.put(note)?;
                let data = format!("[Old title](#resona-entry-{target})");
                let meeting = Entry::new("meeting", "Launch meeting");
                let id = meeting.id.clone();
                let fid = Uuid::new_v4().to_string();
                lib.put(meeting)?;
                lib.add_attachment(&id, &fid, data.as_bytes(), None)?;
                lib.update(&id, json!({"status":"ready","objects":[
                {"id":"weekly-file","title":"Brief","type":"file","at":0,
                 "file":{"id":fid,"name":"Brief.md","mime":"text/markdown","size":data.len()}}
            ]}))?;
                let mut report = Entry::new("note", "Weekly summary");
                report.status = "ready".into();
                report
                    .extra
                    .insert("digestKey".into(), json!("weekly/2026-12-18"));
                report.extra.insert("dayKey".into(), json!("2026-12-18"));
                report.notes = format!(
                    "Report{}",
                    resona_assistant::summary_materials(
                        &[lib.get(&id).unwrap()],
                        &lib.entries(),
                        resona_assistant::Locale::En
                    )
                );
                let report_id = report.id.clone();
                lib.put(report)?;
                app.page = Page::Library;
                app.tab = Tab::Note;
                app.current = Some(report_id.clone());
                cx.notify();
                Ok((target, report_id))
            })?;
        click_reference(Some("weekly-file"), win, cx)?;
        root.update(cx, |app, cx| {
            app.export_to(async move { Ok(Some(path)) }, cx);
            app.export_to(async { panic!("opened a duplicate picker") }, cx);
        });
        ensure!(matches!(form(root.read(cx))?.export, Export::Pending));
        Ok(ids)
    })??;
    wait_for_export(window, root, cx).await?;
    let original = std::fs::read_to_string(&copy)?;
    ensure!(original == format!("[Old title](#resona-entry-{target})"));
    window.update(cx, |_, win, cx| {
        capture(win, "object")?;
        click(root, "material-file", 2, win, cx)
    })??;
    for _ in 0..100 {
        if !window.update(cx, |_, _, cx| waiting(root.read(cx)))? {
            break;
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(10))
            .await;
    }
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        let state = form(root.read(cx))?
            .material
            .as_ref()
            .context("missing Markdown file")?;
        ensure!(
            state.error.is_none() && state.content.is_some(),
            "{:?}",
            state.error
        );
        let field = state.editor.clone();
        let scroll = state.scroll.clone();
        let initial = field.read(cx).value().to_owned();
        ensure!(initial.contains(&target));

        field.update(cx, |field, cx| {
            field.set_value("A paragraph in the Markdown attachment.\n\n".repeat(90), cx);
        });
        win.refresh();
        win.draw(cx).clear(cx);
        click(root, "material-actions", 0, win, cx)?;
        ensure!(
            form(root.read(cx))?.material.as_ref().unwrap().preview,
            "could not open preview"
        );
        let action = root
            .read(cx)
            .appearance
            .observed_bounds("material-actions", 0)
            .context("missing attachment edit action")?;
        let panel_origin = scroll.bounds().origin;
        win.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: scroll.bounds().center(),
                delta: ScrollDelta::Pixels(point(px(0.), px(-1200.))),
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        ensure!(
            scroll.offset().y < px(-300.),
            "the Markdown preview did not scroll"
        );
        let mut expected = action;
        expected.origin += scroll.bounds().origin - panel_origin;
        ensure!(
            root.read(cx)
                .appearance
                .observed_bounds("material-actions", 0)
                == Some(expected)
        );
        ensure!(action.bottom() < win.viewport_size().height);
        click(root, "material-actions", 0, win, cx)?;

        ensure!(
            !form(root.read(cx))?.material.as_ref().unwrap().preview,
            "could not return to edit"
        );
        field.focus_handle(cx).focus(win, cx);
        field.update(cx, |field, cx| {
            field.set_value(String::new(), cx);
            field.replace_text_in_range(None, "@", win, cx)
        });
        for _ in 0..2 {
            win.refresh();
            win.draw(cx).clear(cx);
        }
        let search = field
            .read(cx)
            .reference_search_field()
            .context("missing file @ picker")?;
        capture(win, "picker")?;
        ensure!(search.focus_handle(cx).is_focused(win));
        search.update(cx, |field, cx| {
            field.replace_text_in_range(None, "Review checklist", win, cx)
        });
        win.draw(cx).clear(cx);
        ensure!(win.dispatch_keystroke(Keystroke::parse("enter")?, cx));
        let draft = field.read(cx).value().to_owned();
        ensure!(
            draft.contains(&target) && draft.contains("Review checklist"),
            "{draft:?}"
        );
        click(root, "material-actions", 0, win, cx)?;
        capture(win, "preview")?;
        click_reference(None, win, cx)?;
        ensure!(root.read(cx).current.as_ref() == Some(&report));
        ensure!(
            form(root.read(cx))?
                .material
                .as_ref()
                .is_some_and(|s| s.preview && s.editor.read(cx).value() == draft)
        );
        click(root, "material-actions", 0, win, cx)?;
        field.update(cx, |field, cx| field.set_value(initial, cx));
        win.draw(cx).clear(cx);
        click(root, "material-actions", 0, win, cx)?;
        click_reference(None, win, cx)?;
        let app = root.read(cx);
        ensure!(
            app.current.as_ref() == Some(&target) && !app.objects.has_editor(),
            "clean attachment link did not navigate: {:?}",
            app.error
        );
        Ok(())
    })??;
    let path = copy.clone();
    window.update(cx, |_, _, cx| root.update(cx, |app, cx| -> Result<()> {
        let mut remote = Entry::new("meeting", "Remote only");
        remote.status = "ready".into();
        let id = remote.id.clone();
        remote.objects.push(json!({"id":"missing-file","type":"file","title":"Remote","at":0,
            "file":{"id":Uuid::new_v4().to_string(),"name":"Remote.md","mime":"text/markdown","size":12}}));
        app.profile.library.put(remote)?;
        app.open_object(&id, "missing-file", cx);
        app.export_to(async move { Ok(Some(path)) }, cx);
        Ok(())
    }))??;
    wait_for_export(window, root, cx).await?;
    ensure!(std::fs::read_to_string(copy)? == original);
    window.update(cx, |_, win, _| capture(win, "remote"))??;
    window.update(cx, |_, win, cx| root.update(cx, |app, cx| -> Result<()> {
        ensure!(matches!(form(app)?.export, Export::Failed(message) if message.contains("устройстве") || message.contains("device")));
        app.export_to(async { Ok(None) }, cx);
        app.close_objects_overlay(win, cx);
        Ok(())
    }))?
}
