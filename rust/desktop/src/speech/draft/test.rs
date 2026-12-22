use super::{DictationPass, Job};
use crate::{compact::render_test::hidden_steps, dictation::engine::isolated_pool, speech::config};
use anyhow::{Context as _, Result, ensure};
use gpui::div;
use resona_audio::{BLOCK, Kind, SAMPLE_RATE, encode};
use resona_library::{Entry, Library};
use serde_json::json;
use std::{fs, path::Path};

fn add(lib: &mut Library, id: &str, pcm: &[i16]) -> Result<()> {
    let entry = lib.get(id).context("no dictation")?;
    let mut tracks = entry.tracks.clone();
    let name = format!("mic-{:06}.flac", tracks.len());
    let start = entry.duration;
    lib.write_audio(id, &name, &encode(pcm)?)?;
    tracks.push(resona_library::Track {
        name,
        start,
        samples: pcm.len(),
        channel: "mic".into(),
        extra: Default::default(),
    });
    let duration = start + pcm.len() as f64 / 16.;
    lib.update(id, json!({"tracks":tracks, "duration":duration}))?;
    Ok(())
}

#[test]
#[ignore = "isolated CPU dictation worker in a hidden GPUI host, synthetic FLAC only"]
fn hidden_incremental_dictation_matches_a_full_pass() -> Result<()> {
    let (tmp, pool, voice) = isolated_pool()?;
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.artifacts/models");
    let mut pcm = vec![0; 68 * SAMPLE_RATE];
    for start in [0, 19, 33, 41, 55, 64] {
        let start = start * SAMPLE_RATE;
        pcm[start..start + voice.len()].copy_from_slice(&voice);
    }
    let mut id = String::new();
    let mut step = 0;
    let result = hidden_steps(
        |_, _| div(),
        move |owner, _, cx| {
            owner.update(cx, |app, cx| {
                match step {
                    0 => {
                        let dir = app.profile.models();
                        fs::create_dir_all(&dir)?;
                        for name in ["gigaam-v4-e2e-rnnt-Q8_0.gguf", "silero-vad-v6.2-F32.gguf"] {
                            fs::copy(models.join(name), dir.join(name))?;
                        }
                        app.profile.library.update_settings(
                            json!({"dictation":"gigaam4","language":"ru","silence":true}),
                        )?;
                        let entry = Entry::new("dictation", "Synthetic");
                        id = entry.id.clone();
                        app.profile.library.put(entry)?;
                        app.media.speech.pool = pool.clone();
                        app.warm_dictation(&id, cx);
                        add(&mut app.profile.library, &id, &pcm[..BLOCK])?;
                        app.media
                            .speech
                            .saved_dictation(&id, &app.profile.library, cx);
                        let pass = DictationPass {
                            through: 0,
                            preparing: true,
                        };
                        ensure!(!pass.ready(22_999.937_5) && pass.ready(23_000.));
                    }
                    1 | 2 => {
                        let draft = app
                            .media
                            .speech
                            .draft
                            .as_ref()
                            .context("missing live draft")?;
                        let rx = draft.running.as_ref().context("missing background task")?;
                        if rx.is_empty() && !rx.is_closed() {
                            return Ok(false);
                        }
                        if step == 1 {
                            add(&mut app.profile.library, &id, &pcm[BLOCK..2 * BLOCK])?;
                        }
                        app.media
                            .speech
                            .saved_dictation(&id, &app.profile.library, cx);
                        let draft = app.media.speech.draft.as_ref().unwrap();
                        // Run node rust/crates/audio/tests/reference-dictation.mjs with the
                        // beta.16 implementation to reproduce these sample offsets and spans.
                        let expected = if step == 1 { 301_312 } else { 637_312 };
                        ensure!(
                            draft.prefix.through == expected && draft.prefix.segments.len() == 1,
                            "window {step}, through {} after {} segments",
                            draft.prefix.through,
                            draft.prefix.segments.len()
                        );
                        ensure!(app.profile.library.get(&id).unwrap().segments.is_empty());
                        eprintln!(
                            "Complete window {step} through sample {}",
                            draft.prefix.through
                        );
                        if step == 1 {
                            ensure!(draft.running.is_some());
                            step += 1;
                            return Ok(false);
                        }
                        ensure!(draft.running.is_none());
                        add(&mut app.profile.library, &id, &pcm[2 * BLOCK..])?;
                        // Key-up while a complete third window is still being decoded.
                        app.media
                            .speech
                            .saved_dictation(&id, &app.profile.library, cx);
                        let draft = app.media.speech.draft.as_ref().unwrap();
                        ensure!(draft.running.is_some());
                        app.profile
                            .library
                            .update(&id, json!({"status":"pending"}))?;
                        let task = draft.job.clone();
                        app.enqueue_transcription(id.clone(), None, cx);
                        ensure!(app.media.speech.draft.is_none());
                        ensure!(
                            app.media
                                .speech
                                .dictation
                                .as_ref()
                                .is_some_and(|(_, job)| std::sync::Arc::ptr_eq(&task, job))
                        );
                    }
                    3 => {
                        if app.transcription_percent(&id).is_some() {
                            return Ok(false);
                        }
                        let e = app.profile.library.get(&id).unwrap();
                        ensure!(
                            e.status == "ready" && e.segments.len() == 2,
                            "{:?}",
                            app.error
                        );
                        let reference = pool.recognize(
                            config(
                                app.profile.library.settings(),
                                app.profile.model_store(),
                                Kind::Dictation,
                            ),
                            &app.profile.library.audio_source(&id)?,
                            e.duration,
                            &Job::default(),
                        )?;
                        ensure!(e.segments.len() == reference.len());
                        for (s, (text, start, end)) in reference.iter().zip([
                            ("Здравствуйте, доброго утра.", 280., 3344.),
                            ("Здравствуйте.", 55344., 58304.),
                        ]) {
                            ensure!(
                                s.text == text && s.start == start && s.end == end,
                                "different beta.16 reference span, {}–{}",
                                s.start,
                                s.end
                            );
                        }
                        for (inc, full) in e.segments.iter().zip(&reference) {
                            ensure!(
                                inc.text == full.text
                                    && inc.start == full.start
                                    && inc.end == full.end
                                    && inc.channel == "mic"
                                    && !full.turn_start,
                                "different segment starting at {}",
                                inc.start
                            );
                        }
                        eprintln!(
                            "Exact match across {} segments in {} ms",
                            reference.len(),
                            e.duration
                        );
                        pool.release();
                        return Ok(true);
                    }
                    _ => unreachable!(),
                }
                step += 1;
                Ok(false)
            })
        },
    );
    drop(tmp);
    result
}
