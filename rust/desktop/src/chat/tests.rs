use super::*;
use crate::compact::render_test::hidden_steps;
use anyhow::{Context as _, Result, ensure};
use resona_library::Library;
use std::{sync::mpsc, time::Duration};

const QUESTION: &str = "Создай, пожалуйста, несколько задач. Первое — проверить смету. Второе — сверить сроки. И третье — подготовить отчёт.";

struct FakeModel {
    reached: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

impl Provider for FakeModel {
    fn send(&self, request: assistant::ChatRequest<'_>) -> assistant::Result<Value> {
        assert!(request.body.to_string().contains("проверить смету"));
        self.reached.send(()).unwrap();
        self.release.recv_timeout(Duration::from_secs(3)).unwrap();
        let content = json!({
            "answer":"Черновой текст провайдера не является отчётом о сохранении.",
            "creations":[
                {"type":"task","title":"Проверить смету"},
                {"type":"task","title":"Сверить сроки"},
                {"type":"task","title":"Подготовить отчёт"}
            ]
        });
        Ok(json!({"choices":[{"finish_reason":"stop","message":{"content":content.to_string()}}]}))
    }
}

fn settings(lib: &mut Library) -> Result<()> {
    lib.update_settings(json!({
        "assistantEnabled":true, "assistantProvider":"openai",
        "assistantModel":"synthetic-model", "keys":{"openai":"test"},
        "showTasks":true, "objectMode":"review", "uiLanguage":"ru"
    }))?;
    Ok(())
}

fn submit(app: &mut Resona, cx: &mut Context<Resona>) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (reached, entered) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    app.chat
        .field
        .update(cx, |field, cx| field.set_value(QUESTION.into(), cx));
    app.ask_with(
        FakeModel {
            reached,
            release: wait,
        },
        cx,
    );
    (entered, release)
}

#[::core::prelude::v1::test]
#[ignore = "hidden GPUI window with synthetic library and gated fake model"]
fn native_chat_commits_three_tasks_after_cancel_and_library_switch() -> Result<()> {
    let other = tempfile::tempdir()?;
    let mut step = 0;
    let mut in_flight = None;
    let mut original = None;
    let mut writer = None;
    hidden_steps(
        |app, cx| app.chat_log(cx),
        move |owner, _, cx| {
            owner.update(cx, |app, cx| -> Result<bool> {
                if step == 0 {
                    settings(&mut app.profile.library)?;
                    app.lang = Language::Ru;
                    app.chat.active = true;
                    in_flight = Some(submit(app, cx));
                    let turn = app.chat.turns.last().context("missing sent message")?;
                    ensure!(turn.request.question == QUESTION);
                    ensure!(matches!(turn.status, TurnStatus::Preparing));
                    ensure!(app.chat.field.read(cx).value().is_empty());
                    step = 1;
                    return Ok(false);
                }
                if let Some((entered, _)) = &in_flight
                    && entered.try_recv().is_err()
                {
                    return Ok(false);
                }
                match step {
                    1 => {
                        ensure!(matches!(app.chat.turns[0].status, TurnStatus::Waiting));
                        app.chat.field.update(cx, |field, cx| {
                            field.set_value("Новый черновик".into(), cx);
                        });
                        app.cancel_chat(cx);
                        ensure!(matches!(app.chat.turns[0].status, TurnStatus::Canceled));
                        ensure!(app.chat.field.read(cx).value() == "Новый черновик");
                        in_flight.take().unwrap().1.send(())?;
                        in_flight = Some(submit(app, cx));
                        step = 2;
                    }
                    2 => {
                        let mut replacement = Library::open_writable(other.path())?;
                        settings(&mut replacement)?;
                        original = Some(std::mem::replace(&mut app.profile.library, replacement));
                        in_flight.take().unwrap().1.send(())?;
                        step = 3;
                    }
                    3 if !app.chat.busy() => {
                        ensure!(app.profile.library.entries().is_empty());
                        ensure!(original.as_ref().unwrap().entries().is_empty());
                        ensure!(matches!(app.chat.turns[1].status, TurnStatus::Failed(_)));
                        ensure!(app.chat.turns[1].request.question == QUESTION);
                        in_flight = Some(submit(app, cx));
                        step = 4;
                    }
                    4 => {
                        writer = Some(app.profile.library.take_writer()?);
                        in_flight.take().unwrap().1.send(())?;
                        step = 5;
                    }
                    5 if !app.chat.busy() => {
                        ensure!(app.profile.library.entries().is_empty());
                        ensure!(
                            app.chat.turns[2]
                                .reply
                                .as_ref()
                                .is_some_and(|r| r.creation.is_some())
                        );
                        ensure!(matches!(app.chat.turns[2].status, TurnStatus::Failed(_)));
                        app.profile.library = writer.take().unwrap();
                        let id = app.chat.turns[2].id;
                        // This provider would wait forever for a signal. Retrying
                        // the validated saved package requires no model call.
                        let (reached, entered) = mpsc::channel();
                        let (release, wait) = mpsc::channel();
                        app.run_chat(
                            id,
                            FakeModel {
                                reached,
                                release: wait,
                            },
                            cx,
                        );
                        in_flight = None;
                        drop((entered, release));
                        step = 6;
                    }
                    6 if !app.chat.busy() => {
                        let turn = &app.chat.turns[2];
                        let id = turn.id;
                        ensure!(
                            turn.created.len() == 3 && turn.created.iter().all(|item| item.created)
                        );
                        ensure!(
                            turn.answer()
                                .is_some_and(|r| r.answer == "Созданы 3 задачи.")
                        );
                        ensure!(app.profile.library.entries().len() == 3);
                        for item in &turn.created {
                            let entry = app
                                .profile
                                .library
                                .get(&item.entry_id)
                                .context("missing created task")?;
                            ensure!(
                                entry
                                    .objects
                                    .iter()
                                    .any(|o| o["id"].as_str() == item.object_id.as_deref()
                                        && o["title"] == item.title)
                            );
                        }
                        app.retry_chat(id, cx);
                        ensure!(!app.chat.busy() && app.profile.library.entries().len() == 3);
                        return Ok(true);
                    }
                    _ => {}
                }
                Ok(false)
            })
        },
    )
}
