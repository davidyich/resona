use super::*;
use anyhow::{Context as _, Result, ensure};
use resona_assistant::{ChatRequest, Provider};

fn style(app: &Resona) -> &StyleEdit {
    let Some(Dialog::Style(edit)) = &app.objects.dialog else {
        panic!("missing type dialog")
    };
    edit
}
fn item(app: &Resona, key: &str) -> Result<CatalogType> {
    type_catalog(&app.profile.library)
        .into_iter()
        .find(|t| t.key == key)
        .with_context(|| format!("missing type {key}"))
}
fn set(editor: &Entity<Editor>, value: &str, cx: &mut App) {
    editor.update(cx, |field, cx| field.set_value(value.to_owned(), cx));
}
fn press(win: &mut Window, key: &'static str, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    ensure!(
        win.dispatch_keystroke(Keystroke::parse(key)?, cx),
        "unhandled {key}"
    );
    win.draw(cx).clear(cx);
    Ok(())
}

pub(in crate::objects) fn builtin(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        app.manage_object_types(cx);
        app.edit_style(Some(item(app, "file")?), Action::Edit, win, cx);
        let style = style(app);
        ensure!(!style.describe() && !style.custom());
        ensure!(style.query.read(cx).focus_handle(cx).is_focused(win));
        set(&style.query, "partnership", cx);
        Ok(())
    })?;
    press(win, "enter", cx)?;
    ensure!(style(root.read(cx)).symbol == "Handshake");
    press(win, "escape", cx)?;
    ensure!(matches!(root.read(cx).objects.dialog, Some(Dialog::Types)));
    root.update(cx, |app, cx| app.close_objects_overlay(win, cx));
    Ok(())
}

struct Fixture;
impl Provider for Fixture {
    fn send(&self, request: ChatRequest<'_>) -> resona_assistant::Result<Value> {
        let content: Value =
            serde_json::from_str(request.body["messages"][1]["content"].as_str().unwrap())?;
        assert_eq!(content["customTypes"], json!(["Партнёр"]));
        let answer = json!({"summary":"Новая встреча","objects":[
            {"type":"custom","customType":"Партнёр","title":"Компания","quote":"Компания","line":0},
            {"type":"term","title":"Собрание","quote":"Собрание","line":0}
        ]});
        Ok(json!({"choices":[{"message":{"content":answer.to_string()}}]}))
    }
}
pub(in crate::objects) fn create(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx, |app, cx| app.manage_object_types(cx));
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        app.edit_style(None, Action::Edit, win, cx);
        let edit = style(app);
        ensure!(edit.name.read(cx).focus_handle(cx).is_focused(win));
        set(&edit.name, "Проект", cx);
        set(&edit.description, "Организации и компании", cx);
        ensure!(edit.issue(app.lang, cx).is_some());
        ensure!(!edit.valid(app.lang, cx));
        set(&edit.name, "Партнёр", cx);
        ensure!(edit.valid(app.lang, cx));
        edit.query.read(cx).focus_handle(cx).focus(win, cx);
        set(&edit.query, "партнерство", cx);
        Ok(())
    })?;
    press(win, "enter", cx)?;
    ensure!(style(root.read(cx)).symbol == "Handshake");
    root.update(cx, |app, cx| set(&style(app).query, "", cx));
    press(win, "down", cx)?;
    press(win, "end", cx)?;
    let app = root.read(cx);
    let edit = style(app);
    let last = edit.icons.handles.len() - 1;
    let viewport = edit.scroll.bounds();
    ensure!(
        edit.scroll.offset().y < px(0.),
        "the type panel did not scroll"
    );
    ensure!(edit.icons.handles[last].is_focused(win));
    let last_row = app
        .appearance
        .observed_bounds("topic-symbols", 1)
        .context("missing last icon row")?;
    ensure!(
        last_row.bottom() <= viewport.bottom(),
        "the last icon is below the viewport"
    );
    press(win, "home", cx)?;
    let app = root.read(cx);
    let edit = style(app);
    ensure!(edit.icons.handles[0].is_focused(win));
    let first_row = app
        .appearance
        .observed_bounds("topic-symbols", 0)
        .context("missing first icon row")?;
    ensure!(
        first_row.top() >= viewport.top(),
        "the first icon is above the viewport"
    );
    press(win, "down", cx)?;
    press(win, "up", cx)?;
    root.update(cx, |app, cx| -> Result<()> {
        let Some(Dialog::Style(edit)) = &mut app.objects.dialog else {
            unreachable!()
        };
        edit.color = "purple".into();
        app.save_style(cx);
        ensure!(
            matches!(app.objects.dialog, Some(Dialog::Types)),
            "save failed {:?}",
            app.error
        );
        let lib = &mut app.profile.library;
        let saved = &lib.settings()["topicStyles"][0];
        ensure!(saved["color"] == "purple" && saved["icon"] == "Handshake");
        lib.update_settings(
            json!({"assistantEnabled":true, "provider":"deepseek","keys":{"deepseek":"SYNTHETIC"},
            "models":{"deepseek":"deepseek-v4-flash"},"objectMode":"review","autoIndex":false}),
        )?;
        app.close_objects_overlay(win, cx);
        app.open_settings(crate::settings::Tab::Analysis, cx);
        app.open_extraction(false, win, cx);
        Ok(())
    })?;
    press(win, "end", cx)?;
    press(win, "down", cx)?;
    press(win, "up", cx)?;
    press(win, "home", cx)?;
    root.update(cx,|app,cx|->Result<()>{
        app.toggle_extraction(2,cx);
        app.close_objects_overlay(win,cx);
        let lib=&mut app.profile.library;
        ensure!(lib.settings()["excludedAnalysisTypes"]==json!(["term"]));
        lib.create_object(json!({"type":"person","title":"Иван","at":0,"id":"person-1"}))?;
        lib.create_object(json!({"type":"custom","customType":"Партнёр","title":"Фирма","at":0,"id":"vendor","related":["person-1"]}))?;
        let mut entry=Entry::new("meeting","Синтетика");
        entry.status="ready".into();
        entry.segments=serde_json::from_value(json!([{"channel":"mic","start":0,"end":1200,"text":"Собрание. Компания."}]))?;
        let id=entry.id.clone();
        lib.put(entry)?;
        app.current=Some(id.clone());
        app.page=crate::Page::Objects;
        app.tab=Tab::Transcript;
        app.run_analysis(&id,true,Fixture,cx);
        ensure!(app.cancel_analysis(&id,cx));
        app.run_analysis(&id,true,Fixture,cx);
        ensure!(app.is_analyzing(&id),"{:?}",app.error);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    Ok(())
}

pub(in crate::objects) fn merge(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(
            !app.analysis_busy() && app.tab == Tab::Note,
            "analysis failed {:?}",
            app.error
        );
        let id = app.current.take().context("missing recording")?;
        let entry = app.profile.library.get(&id).context("missing analysis")?;
        ensure!(entry.notes.contains("Новая встреча"));
        let suggestions = list(extra(entry, "suggestions"));
        ensure!(
            suggestions.len() == 1 && suggestions[0]["type"] == "custom",
            "{suggestions:?}"
        );
        let source = item(app, "custom:партнёр")?;
        ensure!((source.count, source.pending) == (1, 1));
        app.objects.filter.clear();
        app.objects.filter.toggle("project");
        app.objects.filter.toggle(&source.key);
        app.edit_style(Some(source), Action::Edit, win, cx);
        set(&style(app).name, "Контрагент", cx);
        app.save_style(cx);
        let renamed = item(app, "custom:контрагент")?;
        ensure!(
            app.objects.filter.selected(&renamed.key)
                && app.objects.filter.selected("project")
                && !app.objects.filter.selected("custom:партнёр")
        );
        app.edit_style(Some(renamed), Action::Merge, win, cx);
        ensure!(!style(app).valid(app.lang, cx));
        style(app).destination.trigger().focus(win, cx);
        Ok(())
    })?;
    press(win, "down", cx)?;
    ensure!(style(root.read(cx)).destination.is_open());
    press(win, "escape", cx)?;
    ensure!(!style(root.read(cx)).destination.is_open());
    root.update(cx, |app, cx| -> Result<()> {
        let Some(Dialog::Style(edit)) = &mut app.objects.dialog else {
            unreachable!()
        };
        for key in ["file", "task", "link", "custom:контрагент"] {
            edit.target = Some(key.to_owned());
            ensure!(!edit.valid(app.lang, cx));
        }
        edit.target = Some("project".into());
        app.save_style(cx);
        ensure!(app.objects.filter == "project" && item(app, "custom:контрагент").is_err());
        let target = item(app, "project")?;
        ensure!((target.count, target.pending) == (2, 1));
        app.close_objects_overlay(win, cx);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    Ok(())
}
