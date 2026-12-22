use crate::{
    Language, Palette, compact::render_test::hidden_steps, dictation::engine::isolated_bundle,
    speech::probe::samples,
};
use anyhow::{Context as _, Result, ensure};
use gpui::WindowId;
use resona_audio::{encode, speech::Backend};
use resona_library::Entry;
use serde_json::json;
use std::{env, fs, path::Path, process::Command, sync::Arc};

const CHILD: &str = "RESONA_TEST_MEETING_STATS_MODE";

#[test]
#[ignore = "isolated models, CPU and Vulkan, hidden GPUI only"]
fn hidden_last_meeting_stats() -> Result<()> {
    if let Ok(mode) = env::var(CHILD) {
        return exercise(mode == "broken-cuda");
    }
    let tmp = isolated_bundle()?;
    let exe = tmp.path().join("stats-tests.exe");
    fs::copy(env::current_exe()?, &exe)?;
    for mode in ["cpu", "broken-cuda"] {
        let result = Command::new(&exe)
            .args([
                "--exact",
                "speech::performance::test::hidden_last_meeting_stats",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, mode)
            .env(
                "RESONA_GIGAAM_BACKEND",
                if mode == "cpu" { "cpu" } else { "" },
            )
            .current_dir(tmp.path())
            .output()?;
        let detail = String::from_utf8_lossy(&result.stderr);
        eprintln!("{mode} {detail}");
        ensure!(
            result.status.success(),
            "{mode}: {}",
            String::from_utf8_lossy(&result.stdout)
        );
    }
    Ok(())
}

fn exercise(broken: bool) -> Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.artifacts/models");
    let mut id = String::new();
    let mut prior = None;
    hidden_steps(
        |app, cx| app.testing(cx),
        move |owner, win, cx| {
            let window = win.window_handle().window_id();
            if id.is_empty() {
                owner.update(cx, |app,cx| -> Result<()> {
                    ensure!(app.last_meeting_stats(window).is_none());
                    let models = app.profile.models();
                    fs::create_dir_all(&models)?;
                    for name in ["gigaam-v4-e2e-rnnt-Q8_0.gguf","silero-vad-v6.2-F32.gguf"] {
                        fs::copy(source.join(name), models.join(name))?;
                    }
                    if broken {
                        let cuda = models.join("cuda-0.6.0-12.8.1");
                        fs::create_dir(&cuda)?;
                        fs::write(cuda.join("ggml-cuda.dll"), b"invalid fixture")?;
                    }
                    let lib = &mut app.profile.library;
                    lib.update_settings(json!({"meeting":"gigaam4","language":"ru","separate":false,"silence":true}))?;
                    let mut e = Entry::new("meeting","Synthetic");
                    e.status = "pending".into();
                    id = e.id.clone();
                    lib.put(e)?;
                    let pcm = samples("ru")?;
                    let file = "mic-000000.flac";
                    lib.write_audio(&id,file,&encode(&pcm)?)?;
                    lib.update(&id,json!({
                        "duration":pcm.len() as f64/16.,
                        "tracks":[{"name":file,"channel":"mic","start":0,"samples":pcm.len()}]
                    }))?;
                    app.enqueue_transcription(id.clone(),None,cx);
                    Ok(())
                })?;
                return Ok(false);
            }
            let app = owner.read(cx);
            if app.transcription_percent(&id).is_some() {
                return Ok(false);
            }
            let e = app.profile.library.get(&id).context("missing meeting")?;
            ensure!(
                e.status == "ready" && !e.segments.is_empty(),
                "{:?}",
                app.error
            );
            let row = app
                .media
                .speech
                .last_meeting
                .clone()
                .context("missing Test row")?;
            if let Some(first) = &prior {
                ensure!(
                    Arc::ptr_eq(first, &row),
                    "failed retry erased the last completed run"
                );
                return Ok(true);
            }
            ensure!(app.last_meeting_stats(window).is_some());
            ensure!(
                app.last_meeting_stats(WindowId::from(window.as_u64() + 1))
                    .is_none()
            );
            let stats = &row.measured;
            ensure!(
                stats.encode_ms > 0.
                    && stats.decode_ms > 0.
                    && stats.peak_rss() > 0
                    && row.elapsed_ms > 0.
            );
            let expected = if broken { "Vulkan · " } else { "CPU · " };
            ensure!(
                stats.devices.len() == 1 && stats.devices[0].starts_with(expected),
                "{stats:?}"
            );
            ensure!(stats.fallback == broken.then_some(Backend::Cuda));
            for (lang, dark) in [(Language::En, false), (Language::Ru, true)] {
                owner.update(cx, |app, cx| {
                    app.lang = lang;
                    app.palette = Palette::new(dark);
                    cx.notify();
                });
                win.refresh();
                win.draw(cx).clear(cx);
                ensure!(row.elapsed(lang).starts_with("00:03 "));
                let detail = row.details(lang);
                ensure!(detail.contains(lang.t("МиБ", "MiB")));
                ensure!(detail.contains(lang.t("Распознавание ·", "Recognition ·")));
                ensure!(
                    detail
                        .contains(lang.t("Фрагментов одновременно ·", "Peak parallel fragments ·"))
                );
                ensure!(!detail.contains(lang.t("Разделение голосов", "Speaker separation")));
                ensure!(
                    detail
                        .ends_with(lang.t("Этапы могут идти параллельно.", "Stages can overlap."))
                );
            }
            eprintln!(
                "{} · {:?} · {} · {}",
                stats.devices[0],
                stats.fallback,
                row.elapsed(Language::En),
                row.details(Language::En)
            );
            prior = Some(row);
            owner.update(cx, |app, cx| {
                app.media.speech.fixture_decoder = Some(Arc::new(|_, _| Ok(Vec::new())));
                app.enqueue_transcription(id.clone(), None, cx);
            });
            Ok(false)
        },
    )
}
