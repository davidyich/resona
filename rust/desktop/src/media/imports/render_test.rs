//! Exercise the real FFmpeg worker, queue UI and file persistence on local
//! WAV fixtures. Only recognition is stubbed to force errors and retries.
use super::{Filter, Phase};
use crate::{
    Palette, Resona,
    compact::render_test::{click, hidden_steps},
};
use anyhow::{Context as _, Result, ensure};
use gpui::{Context, Div, div, prelude::*, px};
use resona_audio::{
    Channel, decode,
    speech::{ModelId, Segment},
    wav_header,
};
use serde_json::json;
use std::{
    fs,
    sync::{Arc, Mutex},
};

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .child(app.status_footer(cx))
        .children(app.import_errors(cx))
}

fn target(app: &Resona, group: &'static str, index: usize) -> Result<(f32, f32)> {
    let b = app
        .appearance
        .observed_bounds(group, index)
        .context("missing import control")?;
    let sync = app
        .appearance
        .observed_bounds("status-footer", 1)
        .context("missing storage control")?;
    ensure!(
        b.size.height == px(24.)
            && b.center().y == sync.center().y
            && b.left() >= px(0.)
            && b.right() <= sync.left(),
        "import action outside footer: {b:?}, sync {sync:?}"
    );
    Ok((b.center().x.into(), b.center().y.into()))
}

#[test]
#[ignore = "uses the hidden Windows GPUI host, bundled FFmpeg and synthetic WAV files"]
fn hidden_import_queue() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let paths: Vec<_> = (1..=4)
        .map(|i| temp.path().join(format!("клип {i}.wav")))
        .collect();
    for (i, path) in paths.iter().enumerate() {
        let mut bytes = wav_header(2400)?.to_vec();
        let sample = (i as i16 + 1) * 101;
        for _ in 0..2400 {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        fs::write(path, bytes)?;
    }
    let missing = temp.path().join("not-media.txt");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut stage = 0;
    let mut saved = Vec::new();
    hidden_steps(render, move |owner, win, cx| {
        let app = owner.read(cx);
        if app.imports_busy() {
            return Ok(false);
        }
        let batch = app.media.queue.0.as_ref();
        match stage {
            0 => {
                let log = calls.clone();
                owner.update(cx, |app, cx| -> Result<()> {
                    app.profile.size.width = px(480.);
                    app.palette = Palette::new(false).with_glass();
                    ensure!(
                        app.import_badge(&resona_library::Entry::new("meeting", "Live"))
                            .is_none()
                    );
                    app.refresh_models();
                    app.models.fixture_installed(ModelId::Gigaam4);
                    app.models.fixture_installed(ModelId::WhisperTurbo);
                    app.profile.library.update_settings(json!({
                        "meeting":"gigaam4",
                        "language":"ru",
                        "showVocabulary":true,
                        "vocabulary":[{"term":"Signal","aliases":["сигнал"]}]
                    }))?;
                    app.media.speech.fixture_decoder = Some(Arc::new(move |model, source| {
                        let track = &source.tracks()[0];
                        let data = source.read_audio(&track.name)?;
                        let pcm = decode(&data, track.samples)?;
                        let mut calls = log.lock().unwrap();
                        let first_attempt = !calls.contains(&(model, pcm[0]));
                        calls.push((model, pcm[0]));
                        anyhow::ensure!(
                            !(pcm[0] == 202 && first_attempt),
                            "synthetic recognition error"
                        );
                        Ok(vec![Segment {
                            channel: Channel::System,
                            start: 0.,
                            end: 150.,
                            turn_start: false,
                            text: format!("СИГНАЛ {}, сигнальный", pcm[0]),
                        }])
                    }));
                    app.filter = Filter::All;
                    app.enqueue(std::slice::from_ref(&paths[0]), cx);
                    app.filter = Filter::Note;
                    app.enqueue(&[missing.clone(), paths[1].clone()], cx);
                    ensure!(app.imports_busy());
                    let s = app.media.queue.0.as_ref().unwrap();
                    ensure!(s.total == 3 && s.completed == 0 && s.phase == Phase::Reading);
                    Ok(())
                })?;
            }
            1 => {
                let s = batch.context("missing completed queue")?;
                ensure!(
                    s.phase == Phase::Complete
                        && s.total == 3
                        && s.completed == 3
                        && s.issues.len() == 1
                        && s.pending.len() == 2,
                    "first import {:?} / {} / {:?}",
                    s.phase,
                    s.pending.len(),
                    s.issues
                );
                saved = s.pending.clone();
                let a = app.profile.library.get(&saved[0]).context("meeting")?;
                let b = app.profile.library.get(&saved[1]).context("note")?;
                ensure!(a.kind == "meeting" && b.kind == "note" && a.title == "клип 1");
                ensure!(a.extra["source"] == "Импорт" && app.import_badge(a).is_some());
                ensure!(a.tracks.len() == 1 && b.tracks.len() == 1);
                ensure!(calls.lock().unwrap().is_empty());
                win.draw(cx).clear(cx);
                let (x, y) = target(owner.read(cx), "import-controls", 0)?;
                click(x, y, win, cx);
                ensure!(
                    owner.read(cx).media.queue.0.as_ref().unwrap().details,
                    "issues did not open"
                );
                owner.update(cx, |app, cx| app.close_import_dialog(win, cx));
                owner.update(cx, |app, cx| {
                    app.palette = Palette::new(true).with_glass();
                    app.enqueue(std::slice::from_ref(&paths[2]), cx)
                });
            }
            2 => {
                let s = batch.unwrap();
                ensure!(
                    s.pending.len() == 3 && s.total == 4 && s.issues.len() == 1,
                    "consecutive drops"
                );
                saved = s.pending.clone();
                // The originals are no longer available when the user asks to
                // transcribe. The queue must use only stored FLAC and IDs.
                for path in &paths[..3] {
                    fs::rename(path, path.with_extension("moved"))?;
                }
                win.draw(cx).clear(cx);
                let (x, y) = target(owner.read(cx), "import-actions", 1)?;
                click(x + 7., y + 4., win, cx);
                ensure!(
                    owner
                        .read(cx)
                        .media
                        .queue
                        .0
                        .as_ref()
                        .unwrap()
                        .menu
                        .is_some(),
                    "one-off menu did not open"
                );
                let menu = owner
                    .read(cx)
                    .appearance
                    .observed_bounds("transcription-model-menu", 0)
                    .context("import model menu")?;
                ensure!(
                    (px(y) - px(12.) - menu.bottom() - px(5.)).abs() <= px(1.),
                    "import menu {menu:?} near {y}"
                );
                click(x - 36., y - 50., win, cx);
                let current = owner.read(cx).media.queue.0.as_ref().unwrap();
                ensure!(
                    current.model == Some(ModelId::WhisperTurbo) && current.total == 3,
                    "wrong one-off model {:?}",
                    current.model
                );
            }
            3 => {
                let s = batch.unwrap();
                ensure!(
                    s.completed == 3
                        && s.ready == 2
                        && s.retryable == 1
                        && s.pending == [saved[1].clone()],
                    "ASR summary {} {} {} {:?}",
                    s.completed,
                    s.ready,
                    s.retryable,
                    s.issues
                );
                ensure!(app.profile.library.settings()["meeting"] == "gigaam4");
                ensure!(
                    *calls.lock().unwrap()
                        == [
                            (ModelId::WhisperTurbo, 101),
                            (ModelId::WhisperTurbo, 202),
                            (ModelId::WhisperTurbo, 303)
                        ]
                );
                owner.update(cx, |app, cx| {
                    app.transcribe_imports(ModelId::WhisperTurbo, cx)
                });
            }
            4 => {
                ensure!(batch.is_none(), "single successful retry remains visible");
                ensure!(calls.lock().unwrap().len() == 4);
                ensure!(calls.lock().unwrap()[3] == (ModelId::WhisperTurbo, 202));
                for (id, sample) in saved.iter().zip([101, 202, 303]) {
                    let e = app.profile.library.get(id).unwrap();
                    ensure!(e.status == "ready" && e.tracks.len() == 1);
                    ensure!(
                        e.segments.len() == 1
                            && e.segments[0].text == format!("Signal {sample}, сигнальный")
                    );
                }
                owner.update(cx, |app, cx| -> Result<()> {
                    app.palette = Palette::new(true);
                    app.profile
                        .library
                        .update_settings(json!({"autoTranscribe":true}))?;
                    app.enqueue(&[paths[3].clone(), paths[3].clone()], cx);
                    app.profile
                        .library
                        .update_settings(json!({"meeting":"whisperTurbo"}))?;
                    app.enqueue(std::slice::from_ref(&paths[3]), cx);
                    Ok(())
                })?;
            }
            5 => {
                let s = batch.unwrap();
                ensure!(s.ready == 3 && s.total == 3 && s.model == Some(ModelId::Gigaam4));
                ensure!(calls.lock().unwrap()[4..] == [(ModelId::Gigaam4, 404); 3]);
                let entries = app.profile.library.entries();
                ensure!(entries.len() == 6);
                ensure!(entries.iter().filter(|e| !saved.contains(&e.id)).all(
                    |e| e.segments.len() == 1 && e.segments[0].text == "Signal 404, сигнальный"
                ));
                owner.update(cx, |app, cx| {
                    app.palette = Palette::new(false);
                    app.enqueue(&[paths[3].clone(), paths[3].clone()], cx);
                    app.stop_imports(cx);
                });
            }
            6 => {
                let s = batch.unwrap();
                ensure!(s.phase == Phase::Stopped && s.completed == 0 && s.issues.is_empty());
                ensure!(app.profile.library.entries().len() == 6);
                ensure!(calls.lock().unwrap().len() == 7);
                win.draw(cx).clear(cx);
                let (x, y) = target(owner.read(cx), "import-controls", 2)?;
                click(x, y, win, cx);
                ensure!(owner.read(cx).media.queue.0.is_none(), "dismiss missed");
                return Ok(true);
            }
            _ => unreachable!(),
        }
        stage += 1;
        Ok(false)
    })
}
