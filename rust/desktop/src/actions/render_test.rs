use super::Action;
use crate::{
    Language, Palette, Resona,
    compact::render_test::{click, hidden},
    speech::Job,
};
use anyhow::{Result, ensure};
use gpui::{App, Context, Div, Entity, Window, div, prelude::*, px};
use resona_audio::{encode, speech::ModelId};
use resona_library::Entry;
use serde_json::json;
use std::sync::Arc;

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    let mut group = div().size_full().relative();
    if let Some(e) = app
        .current
        .as_deref()
        .and_then(|id| app.profile.library.get(id))
    {
        group = group.child(
            div()
                .absolute()
                .left(px(300.))
                .top(px(12.))
                .child(app.asr_action(e, true, cx)),
        );
    }
    group.children(app.confirm_dialog(cx))
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let id = root.update(cx, |app, cx| -> Result<String> {
        app.refresh_models();
        app.models.fixture_installed(ModelId::Gigaam4);
        app.models.fixture_installed(ModelId::WhisperTurbo);
        let mut entry = Entry::new("meeting", "Synthetic");
        entry.status = "ready".into();
        let id = entry.id.clone();
        let lib = &mut app.profile.library;
        lib.update_settings(json!({"meeting":"gigaam4","language":"ru"}))?;
        lib.put(entry)?;
        lib.write_audio(&id, "mic-000000.flac", &encode(&[10; 1600])?)?;
        lib.update(
            &id,
            json!({"tracks":[{"name":"mic-000000.flac","channel":"mic","samples":1600,"start":0}],
            "duration":100,"segments":[{"channel":"mic","start":0,"end":100,"text":"original"}]}),
        )?;
        app.current = Some(id.clone());
        // Hold the queue in memory. Confirm never starts an actual decoder.
        app.asr = Some(("unrelated".to_owned(), Arc::new(Job::default())));
        cx.notify();
        Ok(id)
    })?;
    let mut previous = None;
    for (lang, dark) in [(Language::Ru, true), (Language::En, false)] {
        root.update(cx, |app, cx| {
            app.lang = lang;
            app.palette = Palette::new(dark);
            cx.notify();
        });
        win.refresh();
        win.draw(cx).clear(cx);
        // Opposite edges of the same 34 px arrow must yield the same menu.
        click(if dark { 340. } else { 365. }, 28., win, cx);
        ensure!(
            matches!(
                root.read(cx).confirm.as_ref().map(|d| &d.action),
                Some(Action::Pick(_))
            ),
            "model menu missed"
        );
        let menu = root
            .read(cx)
            .appearance
            .observed_bounds("transcription-model-menu", 0)
            .unwrap();
        ensure!(
            menu.top() == px(51.) && menu.right() == px(370.),
            "model menu detached: {menu:?}"
        );
        ensure!(previous.is_none_or(|bounds| bounds == menu));
        previous = Some(menu);
        click(222., 132., win, cx);
        ensure!(
            matches!(
                root.read(cx).confirm.as_ref().map(|d| &d.action),
                Some(Action::Retry(ModelId::WhisperTurbo))
            ),
            "one-off model not selected"
        );
        root.update(cx, |app, cx| {
            app.apply_confirm(win, cx);
            assert_eq!(app.transcription_percent(&id), Some(0));
            assert_eq!(
                app.profile.library.get(&id).unwrap().segments[0].text,
                "original"
            );
            app.cancel_transcription(&id);
            assert!(app.transcription_percent(&id).is_none());
            assert_eq!(app.profile.library.settings()["meeting"], "gigaam4");
            assert_eq!(app.profile.library.get(&id).unwrap().status, "ready");
            cx.notify();
        });
        win.refresh();
        win.draw(cx).clear(cx);
        click(317., 28., win, cx);
        ensure!(
            matches!(
                root.read(cx).confirm.as_ref().map(|d| &d.action),
                Some(Action::Retry(ModelId::Gigaam4))
            ),
            "default model changed"
        );
        root.update(cx, |app, cx| {
            app.close_confirm(win, cx);
        });
    }
    root.update(cx, |app, _| {
        app.asr = None;
    });
    Ok(())
}

#[test]
#[ignore = "uses the hidden GPUI host with a blocked transcription queue"]
fn hidden_one_off_model_selection() -> Result<()> {
    hidden(render, exercise)
}
