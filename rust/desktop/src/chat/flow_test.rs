use super::{Provider, Resona, TurnStatus};
use crate::{Language, Page, Phase, Profile};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, TestAppContext, px, size};
use serde_json::{Value, json};
use std::time::Duration;

struct Three;

impl Provider for Three {
    fn send(&self, request: resona_assistant::ChatRequest<'_>) -> resona_assistant::Result<Value> {
        let prompt: Value =
            serde_json::from_str(request.body["messages"][1]["content"].as_str().unwrap())?;
        assert_eq!(
            prompt["creationRequest"],
            json!([{"type":"task","min":3,"max":3}])
        );
        let result = json!({"creations":[
            {"type":"task","title":"Проверить план"},
            {"type":"task","title":"Заказать билеты"},
            {"type":"task","title":"Назначить встречу"}
        ]});
        Ok(json!({"choices":[{"message":{"content":result.to_string()}}]}))
    }
}

#[test]
fn explicit_request_saves_three_tasks_and_reports_only_durable_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", dir.path().display()),
        "--lang=ru".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({
        "listen":false, "autoSync":false,"onboarded":true, "modelsReviewed":true,
        "showTasks":true, "assistantEnabled":true, "assistantProvider":"openai",
        "assistantModel":"synthetic-model", "keys":{"openai":"test"}, "objectMode":"off",
        "uiLanguage":"ru"
    }))?;
    let mut cx = TestAppContext::single();
    cx.update(crate::editor::init);
    let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
        let mut app = Resona::new(profile, win, cx);
        app.lang = Language::Ru;
        app.phase = Phase::Library;
        app.page = Page::Tasks;
        app
    });
    let window: AnyWindowHandle = handle.into();
    let request = "Создай, пожалуйста, несколько задач. Первое — проверить план. Второе — заказать билеты. И третье — назначить встречу.";
    cx.update(|cx| {
        handle.update(cx, |app, _, cx| -> Result<()> {
            app.chat.active = true;
            app.chat.hint_hidden = true;
            app.chat
                .field
                .update(cx, |field, cx| field.set_value(request.into(), cx));
            app.ask_with(Three, cx);
            let turn = app.chat.turns.last().context("missing pending message")?;
            ensure!(matches!(turn.status, TurnStatus::Preparing));
            ensure!(app.search_open && app.chat.busy() && turn.request.question == request);
            ensure!(app.chat.field.read(cx).value().is_empty());
            app.chat
                .field
                .update(cx, |field, cx| field.set_value("Новый вопрос".into(), cx));
            Ok(())
        })
    })??;
    cx.run_until_parked();
    cx.update(|cx| window.update(cx, |_, win, cx| win.draw(cx).clear(cx)))?;
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    let ids = cx.update(|cx| {
        handle.update(cx, |app, win, cx| -> Result<Vec<String>> {
            ensure!(!app.chat.busy());
            let reply = app.chat.turns.last().context("missing reply")?;
            ensure!(
                reply
                    .answer()
                    .is_some_and(|r| r.answer == "Созданы 3 задачи."),
                "missing creation receipt: {:?}",
                app.error
            );
            ensure!(app.chat.field.read(cx).value() == "Новый вопрос");
            ensure!(
                reply.created.len() == 3 && reply.created.iter().all(|item| item.kind == "task")
            );
            let ids = reply
                .created
                .iter()
                .map(|item| item.entry_id.clone())
                .collect();
            win.remove_window();
            Ok(ids)
        })
    })??;
    cx.quit();
    drop(cx);
    let saved = Profile::load_with_args(args)?;
    ensure!(saved.library.entries().len() == 3);
    for id in ids {
        let record = saved.library.get(&id).context("missing created task")?;
        ensure!(record.objects.len() == 1 && record.objects[0]["type"] == "task");
    }
    Ok(())
}
