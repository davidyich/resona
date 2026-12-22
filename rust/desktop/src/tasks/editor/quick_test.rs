use super::{ACTION_HEIGHT, statuses};
use crate::{Page, Phase, Profile, Resona};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, EntityInputHandler, Focusable, KeyUpEvent, Keystroke, PlatformInput,
    TestAppContext, px, size,
};
use serde_json::json;

#[test]
fn three_tasks_without_reopening_the_composer() {
    for lang in ["ru", "en"] {
        exercise(lang, TestAppContext::single()).unwrap();
    }
}

fn exercise(lang: &str, mut cx: TestAppContext) -> Result<()> {
    let root = tempfile::tempdir()?;
    let args = [
        format!("--user-data-dir={}", root.path().display()),
        format!("--lang={lang}"),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({
        "uiLanguage":lang,"onboarded":true,"modelsReviewed":true,"listen":false,
        "showTasks":true,"showObjects":true,"assistantEnabled":false,"autoSync":false,
        "taskStatuses":[{"id":"review","name":"Review"}]
    }))?;
    cx.update(crate::editor::init);
    let handle = cx.open_window(size(px(560.), px(410.)), |win, cx| {
        let mut app = Resona::new(profile, win, cx);
        app.phase = Phase::Library;
        app.page = Page::Tasks;
        app
    });
    let entity = cx.read(|cx| handle.entity(cx))?;
    let window: AnyWindowHandle = handle.into();
    let hit = |key: &'static str, cx: &mut TestAppContext| -> Result<()> {
        cx.update(|cx| {
            window.update(cx, |_, win, cx| -> Result<()> {
                let keystroke = Keystroke::parse(key)?;
                win.dispatch_keystroke(keystroke.clone(), cx);
                win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
                Ok(())
            })
        })??;
        cx.run_until_parked();
        cx.update(|cx| window.update(cx, |_, win, cx| win.draw(cx).clear(cx)))?;
        Ok(())
    };
    cx.update(|cx| {
        window.update(cx, |_, win, cx| {
            entity.update(cx, |app, cx| app.open_task(None, false, win, cx));
            win.draw(cx).clear(cx);
        })
    })?;
    // Check actual GPUI row bounds in both languages on the narrow window.
    cx.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            entity.update(cx, |app, cx| {
                app.tasks.editor.as_mut().unwrap().details = true;
                cx.notify();
            });
            win.draw(cx).clear(cx);
            let observed = &entity.read(cx).appearance;
            let mut bottom = None;
            for (id, index) in [
                ("task-properties", 0),
                ("task-body", 0),
                ("task-body", 1),
                ("task-timing", 0),
                ("task-extra", 0),
                ("task-extra", 1),
                ("task-actions", 1),
            ] {
                let item = observed.observed_bounds(id, index).context(id)?;
                // The aliases wrapper also owns the animated gap below the field.
                let expected = ACTION_HEIGHT
                    + if (id, index) == ("task-body", 0) {
                        8.
                    } else {
                        0.
                    };
                ensure!(
                    item.size.height == px(expected),
                    "{lang} {id} #{index} {item:?}"
                );
                if let Some(bottom) = bottom {
                    ensure!(
                        item.top() == bottom + px(8.),
                        "{lang} {id} #{index} {item:?} follows {bottom:?}"
                    );
                }
                bottom = Some(item.top() + px(ACTION_HEIGHT));
            }
            entity.update(cx, |app, cx| {
                app.tasks.editor.as_mut().unwrap().details = false;
                cx.notify();
            });
            win.draw(cx).clear(cx);
            Ok(())
        })
    })??;
    // The topmost 34 px field must still expose the current caret to the
    // slash menu. A stale scroll inset used to hide it until Details opened.
    cx.update(|cx| {
        window.update(cx, |_, win, cx| {
            let field = entity
                .read(cx)
                .tasks
                .editor
                .as_ref()
                .unwrap()
                .description
                .clone();
            field.focus_handle(cx).focus(win, cx);
            field.update(cx, |editor, cx| {
                editor.replace_text_in_range(None, "/", win, cx)
            });
            win.draw(cx).clear(cx);
        })
    })?;
    for key in ["down", "down", "down", "down", "enter"] {
        hit(key, &mut cx)?;
    }
    cx.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            let form = entity.read(cx).tasks.editor.as_ref().unwrap();
            let field = form.description.clone();
            let title = form.title.clone();
            ensure!(
                field.read(cx).value() == "- [ ] ",
                "first-line slash command failed: {:?}",
                field.read(cx).value()
            );
            field.update(cx, |editor, cx| editor.set_value(String::new(), cx));
            title.focus_handle(cx).focus(win, cx);
            win.draw(cx).clear(cx);
            Ok(())
        })
    })??;
    hit("shift-enter", &mut cx)?;
    ensure!(cx.read(|cx| entity.read(cx).profile.library.entries().is_empty()));
    for (i, title) in ["First", "Second", "Third"].iter().enumerate() {
        let input = cx.update(|cx| {
            window.update(cx, |_, win, cx| -> Result<_> {
                let app = entity.read(cx);
                let form = app.tasks.editor.as_ref().context("missing new task")?;
                ensure!(!form.details && form.added == i);
                ensure!(form.title.focus_handle(cx).is_focused(win));
                ensure!(
                    form.title.read(cx).value().is_empty() && form.tags.read(cx).value().is_empty()
                );
                ensure!(form.minutes == 30 && form.priority == "normal" && form.stage == "todo");
                let input = form.title.clone();
                input.update(cx, |field, cx| field.set_value(title.to_string(), cx));
                win.draw(cx).clear(cx);
                let app = entity.read(cx);
                for id in ["task-timing", "task-properties"] {
                    let left = app.appearance.observed_bounds(id, 0).context(id)?;
                    let right = app.appearance.observed_bounds(id, 1).context(id)?;
                    ensure!(
                        left.right() <= right.left() && right.right() <= win.viewport_size().width
                    );
                    ensure!(
                        left.top() == right.top()
                            && left.size.height == px(ACTION_HEIGHT)
                            && right.size.height == px(ACTION_HEIGHT)
                    );
                }
                Ok(input)
            })
        })??;
        if i == 0 {
            for key in [
                "tab", "space", "down", "down", "enter", "tab", "space", "home", "enter", "tab",
                "tab", "down", "escape", "tab", "space", "end", "enter",
            ] {
                hit(key, &mut cx)?;
            }
            cx.update(|cx| {
                window.update(cx, |_, win, cx| -> Result<()> {
                    let form = entity
                        .read(cx)
                        .tasks
                        .editor
                        .as_ref()
                        .context("popup closed task")?;
                    ensure!(
                        form.minutes == 240 && form.picker.is_none(),
                        "duration selection failed"
                    );
                    ensure!(
                        form.stage == "review" && form.priority == "high",
                        "status or priority selection failed"
                    );
                    input.focus_handle(cx).focus(win, cx);
                    win.draw(cx).clear(cx);
                    Ok(())
                })
            })??;
        }
        hit(if i == 2 { "enter" } else { "shift-enter" }, &mut cx)?;
        ensure!(
            cx.read(|cx| entity.read(cx).profile.library.entries().len()) == i + 1,
            "wrong task count at {i}"
        );
    }
    ensure!(!cx.read(|cx| entity.read(cx).tasks.has_editor()));
    cx.update(|cx| window.update(cx, |_, win, _| win.remove_window()))?;
    drop(entity);
    cx.quit();
    drop(cx);
    let reopened = Profile::load_with_args(args)?;
    let list = statuses(reopened.library.settings(), reopened.lang);
    let saved = super::super::model::tasks(&reopened.library, &list);
    ensure!(saved.len() == 3);
    for title in ["First", "Second", "Third"] {
        let task = saved
            .iter()
            .find(|t| t.topic["title"] == title)
            .context("missing saved task")?;
        let first = title == "First";
        ensure!(task.topic["durationMinutes"] == if first { 240 } else { 30 });
        ensure!(task.topic["priority"] == if first { "high" } else { "normal" });
        ensure!(task.topic["status"] == if first { "review" } else { "todo" });
    }
    Ok(())
}
