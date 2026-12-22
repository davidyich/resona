//! Synthetic dictation goes through consent, the actual timing loop,
//! vocabulary, persistence and the text handoff. No clipboard or network.
use super::{ModelStore, Segment, cleanup, prepare, prepare_text, save, tests::fixture_kind};
use anyhow::{Context as _, Result, ensure};
use gpui::AsyncApp;
use resona_assistant::{ChatRequest, Provider};
use resona_audio::Channel;
use resona_library::Library;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy)]
enum Response {
    Correction,
    SlowCorrection,
    Error,
    BadNumber,
    Timeout,
    Revoked,
}

struct Mock {
    response: Response,
    calls: Arc<AtomicUsize>,
    wait: mpsc::Receiver<()>,
}
impl Provider for Mock {
    fn send(&self, r: ChatRequest<'_>) -> resona_assistant::Result<Value> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let texts: Value =
            serde_json::from_str(r.body["messages"][1]["content"].as_str().unwrap())?;
        assert_eq!(texts, json!({"texts":["проверяем GPUI","встреча в 10"]}));
        assert_eq!(r.max_bytes, 24_000);
        assert!(r.timeout <= cleanup::DICTATION_DEADLINE);
        let number = match self.response {
            Response::Error => return Err(resona_assistant::Error::Http(429)),
            Response::SlowCorrection => {
                assert!(r.timeout > Duration::from_secs(1));
                let _ = self.wait.recv_timeout(Duration::from_millis(1150));
                "10"
            }
            Response::Timeout | Response::Revoked => {
                // Ignore the deadline until the caller has already returned.
                let _ = self.wait.recv_timeout(Duration::from_secs(3));
                "10"
            }
            Response::BadNumber => "11",
            Response::Correction => "10",
        };
        let content =
            json!({"texts":["Проверяем GPUI!",format!("Встреча в {number}.")]}).to_string();
        Ok(json!({"choices":[{"finish_reason":"stop","message":{"content":content}}]}))
    }
}

async fn exercise(cx: &mut AsyncApp) -> Result<()> {
    let path = tempfile::tempdir()?;
    let mut lib = Library::open_writable(path.path())?;
    lib.update_settings(json!({
        "showVocabulary":true,"vocabulary":[{"term":"GPUI","aliases":["джипи"]}],
        "dictationCleanup":true,"cleanupProvider":"openai","cleanupModel":"gpt-6-luna","keys":{"openai":"test"}
    }))?;
    let consent =
        Arc::new(cleanup::Consent::from_settings(lib.settings()).context("missing consent")?);
    let source = |start, text: &str| Segment {
        channel: Channel::Mic,
        start,
        end: start + 40.,
        turn_start: false,
        text: text.into(),
    };
    for response in [
        Response::Correction,
        Response::SlowCorrection,
        Response::BadNumber,
        Response::Error,
        Response::Timeout,
        Response::Revoked,
    ] {
        let id = fixture_kind(&mut lib, "dictation")?;
        let work = prepare(
            &mut lib,
            id.clone(),
            ModelStore::new(path.path()),
            None,
            None,
        )?
        .context("missing request")?;
        let mut transcript = prepare_text(
            lib.settings(),
            true,
            vec![source(50., "встреча в 10"), source(0., "проверяем джипи")],
        );
        let texts = transcript.segments.iter().map(|s| s.text.clone()).collect();
        let calls = Arc::new(AtomicUsize::new(0));
        let (release, wait) = mpsc::channel();
        let mock = Mock {
            calls: calls.clone(),
            wait,
            response,
        };
        let started = Instant::now();
        let allowed = |_: &mut AsyncApp| {
            !matches!(response, Response::Revoked) || calls.load(Ordering::SeqCst) == 0
        };
        let deadline = if matches!(response, Response::Timeout) {
            Duration::from_millis(350)
        } else {
            cleanup::DICTATION_DEADLINE
        };
        let result =
            cleanup::request_with(consent.clone(), texts, cx, deadline, allowed, mock).await;
        let elapsed = started.elapsed();
        let _ = release.send(());
        ensure!(calls.load(Ordering::SeqCst) == 1);
        let corrected = matches!(response, Response::Correction | Response::SlowCorrection);
        use cleanup::CleanupError;
        match response {
            Response::Correction | Response::SlowCorrection => {
                ensure!(result.is_ok(), "{result:?}")
            }
            Response::BadNumber => ensure!(matches!(&result, Err(CleanupError::InvalidText))),
            Response::Error => ensure!(matches!(
                &result,
                Err(CleanupError::Provider(resona_assistant::Error::Http(429)))
            )),
            Response::Timeout => ensure!(matches!(&result, Err(CleanupError::TimedOut))),
            Response::Revoked => ensure!(matches!(&result, Err(CleanupError::Canceled))),
        }
        if let Ok(cleaned) = result {
            transcript.apply_cleanup(cleaned);
        }
        if matches!(response, Response::Timeout) {
            ensure!(
                elapsed >= deadline && elapsed < Duration::from_secs(3),
                "timeout {elapsed:?}"
            );
        } else if matches!(response, Response::SlowCorrection) {
            ensure!(elapsed > Duration::from_secs(1), "delay {elapsed:?}");
        }
        let to_insert = save(
            &mut lib,
            &id,
            transcript,
            &work.previous,
            &work.request.audio,
        )?;
        let expected = if corrected {
            "Проверяем GPUI! Встреча в 10."
        } else {
            "проверяем GPUI встреча в 10"
        };
        ensure!(to_insert == expected);
        let entry = lib.get(&id).context("missing entry")?;
        ensure!(entry.extra["originalDictation"] == "проверяем джипи встреча в 10");
        ensure!(
            entry.segments.len() == 2
                && entry.segments[0].start == 0.
                && entry.segments[1].end == 90.
        );
        eprintln!("{response:?}: {:.1} ms", elapsed.as_secs_f32() * 1000.);
    }
    Ok(())
}

#[test]
#[ignore = "hidden GPUI host with a rejecting insertion target and synthetic audio"]
fn hidden_rejected_insertion_and_silent_retry_keep_the_complete_dictation() -> Result<()> {
    use crate::{compact::render_test::hidden_steps, dictation::Submission};
    use gpui::div;
    let mut id = String::new();
    let mut retried = false;
    let (tx, rx) = mpsc::channel();
    hidden_steps(
        |_, _| div(),
        move |owner, _, cx| {
            owner.update(cx, |app, cx| {
                if id.is_empty() {
                    app.profile.library.update_settings(json!({
                        "showVocabulary":true,"vocabulary":[{"term":"GPUI","aliases":["джипи"]}]
                    }))?;
                    id = fixture_kind(&mut app.profile.library, "dictation")?;
                    app.media.speech.fixture_decoder = Some(Arc::new(|_, _| {
                        Ok(["Проверяем джипи.", "Ещё одно поле. 🗒️"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, text)| Segment {
                                channel: Channel::Mic,
                                start: i as f64 * 50.,
                                end: i as f64 * 50. + 40.,
                                turn_start: false,
                                text: text.into(),
                            })
                            .collect())
                    }));
                    app.enqueue_transcription(
                        id.clone(),
                        Some(Submission::Rejected(tx.clone())),
                        cx,
                    );
                    return Ok(false);
                }
                if app.transcription_percent(&id).is_some() {
                    return Ok(false);
                }
                let entry = app
                    .profile
                    .library
                    .get(&id)
                    .context("dictation disappeared")?;
                ensure!(
                    entry.status == "ready" && entry.segments.len() == 2,
                    "{:?}",
                    app.error
                );
                ensure!(
                    entry.extra.get("originalDictation")
                        == Some(&json!("Проверяем джипи. Ещё одно поле. 🗒️"))
                );
                ensure!(
                    entry.segments[0].text == "Проверяем GPUI."
                        && entry.segments[1].text == "Ещё одно поле. 🗒️"
                );
                let error = app
                    .error
                    .as_deref()
                    .context("missing recipient or silence warning")?;
                if retried {
                    ensure!(error.contains("No speech detected"), "{error}");
                    ensure!(super::no_speech_detected(entry));
                    ensure!(
                        rx.try_recv().is_err(),
                        "silent retry unexpectedly attempted insertion"
                    );
                    return Ok(true);
                }
                ensure!(error.contains("saved in Dictations"), "{error}");
                ensure!(!super::no_speech_detected(entry));
                ensure!(rx.try_recv()? == "Проверяем GPUI. Ещё одно поле. 🗒️");
                app.media.speech.fixture_decoder = Some(Arc::new(|_, _| Ok(vec![])));
                app.enqueue_transcription(id.clone(), Some(Submission::Rejected(tx.clone())), cx);
                retried = true;
                Ok(false)
            })
        },
    )
}

#[test]
#[ignore = "runs GPUI timers in an isolated process without windows or system clipboard access"]
fn simulated_dictation_cleanup() -> Result<()> {
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        cx.spawn(async move |cx| {
            let checked = exercise(cx).await;
            *out.borrow_mut() = Some(checked);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("test host closed")?
}
