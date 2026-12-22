//! Same synthetic phrase and scoring as desktop/voice-check.ts. A probe
//! never opens a microphone, recording, or playback device.
use super::{Job, openai};
use crate::Language;
use anyhow::{Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use resona_audio::{
    Kind, pcm_from_le,
    speech::{
        Backend, CloudDecoder, ModelId, ModelStore, decode_window,
        native::{Role, Runtime},
        samples_from_pcm,
    },
};
use serde_json::Value;
use std::io::Read;

pub(crate) fn samples(language: &str) -> Result<Vec<i16>> {
    let voice: Value =
        serde_json::from_slice(include_bytes!("../../../../assets/voice-test.json"))?;
    let compressed = STANDARD.decode(voice[language].as_str().unwrap_or_default())?;
    let mut pcm = Vec::new();
    GzDecoder::new(&compressed[..]).read_to_end(&mut pcm)?;
    Ok(pcm_from_le(&pcm)?)
}

fn score(text: &str, english: bool, l: Language) -> Result<String> {
    ensure!(
        !text.trim().is_empty(),
        "{}",
        l.t(
            "Модель не распознала речь в тестовой записи.",
            "No speech detected in the test recording."
        )
    );
    let expected = if english {
        ["speech", "recognition", "test"]
    } else {
        ["здравств", "добр", "утр"]
    };
    let normalized = text.to_lowercase();
    let excerpt = text.chars().take(180).collect::<String>();
    if expected.iter().filter(|w| normalized.contains(*w)).count() < 2 {
        bail!(
            "{}",
            l.t(
                "Тестовая фраза распознана с ошибками. Получилось «{}».",
                "The test phrase contained errors. Received “{}”."
            )
            .replace("{}", &excerpt)
        );
    }
    Ok(l.t(
        "Распознавание работает. Тестовая запись «{}».",
        "Recognition works. Test recording “{}”.",
    )
    .replace("{}", &excerpt))
}

fn activity(runtime: &Runtime, store: &ModelStore, id: ModelId, l: Language) -> Result<String> {
    let mut pcm = samples("ru")?;
    let pause = if id == ModelId::Silero { 24000 } else { 8000 };
    pcm.resize(pcm.len() + pause, 0);
    pcm.extend(samples("en")?);
    let sample = samples_from_pcm(&pcm);
    let path = store
        .resolve(id)?
        .ok_or_else(|| anyhow::anyhow!("Model missing"))?;
    if id == ModelId::Silero {
        let regions = runtime
            .load(&path, Role::Silero, Backend::Cpu, None)?
            .voice(&sample)?;
        ensure!(
            regions.windows(2).any(|p| p[1].start > p[0].end + 8000),
            "{}",
            l.t(
                "Не удалось обнаружить паузу в тестовой записи.",
                "No pause detected in the test recording."
            )
        );
        Ok(
            l.t("Речь и пауза распознаны.", "Speech and silence detected.")
                .into(),
        )
    } else {
        let mut backend = if cfg!(windows) {
            Backend::Vulkan
        } else {
            Backend::Cpu
        };
        let turns = backend.retry(|lane| {
            runtime
                .load(&path, Role::Sortformer, lane, None)?
                .turns(&sample)
        })?;
        ensure!(
            turns.windows(2).any(|p| p[0].1 != p[1].1),
            "{}",
            l.t(
                "Модель не разделила два голоса в тестовой записи.",
                "Two distinct test voices were not detected."
            )
        );
        Ok(l.t(
            "Разделение спикеров работает. Тестовые голоса различены.",
            "Speaker separation works. Two test voices detected.",
        )
        .into())
    }
}

fn local(
    runtime: &Runtime,
    mut backend: Backend,
    store: &ModelStore,
    id: ModelId,
    pcm: &[i16],
    language: &str,
) -> Result<(String, String)> {
    let path = store
        .resolve(id)?
        .ok_or_else(|| anyhow::anyhow!("Model missing"))?;
    Ok(backend.retry(|lane| {
        let mut session = runtime.load(&path, Role::Speech, lane, None)?;
        if id != ModelId::Gigaam {
            session.language(language)?;
        }
        let text = decode_window(&mut session, pcm, id == ModelId::Gigaam4)?
            .into_iter()
            .map(|s| s.text)
            .collect::<Vec<_>>()
            .join(" ");
        let device = session.device();
        let hardware = if device.gpu {
            format!(" · GPU · {} · {}", session.backend(), device.name)
        } else {
            format!(" · CPU · {}", device.name)
        };
        Ok((text, hardware))
    })?)
}

pub(crate) struct Probe {
    id: ModelId,
    language: &'static str,
    locale: Language,
    cloud: Option<openai::Consent>,
}
impl Probe {
    pub fn new(id: ModelId, prefs: &Value, locale: Language) -> Self {
        let language = if prefs["language"] == "en" && id != ModelId::Gigaam {
            "en"
        } else {
            "ru"
        };
        let cloud = if id == ModelId::Openai {
            openai::Consent::from_settings(prefs)
        } else {
            None
        };
        Self {
            id,
            language,
            locale,
            cloud,
        }
    }

    pub fn run(self, store: ModelStore, job: &Job) -> Result<String> {
        let id = self.id;
        let l = self.locale;
        if matches!(id, ModelId::Silero | ModelId::Sortformer) {
            return activity(&Runtime::bundled()?, &store, id, l);
        }
        let pcm = samples(self.language)?;
        let (text, hardware) = if id == ModelId::Openai {
            let approved = self.cloud.ok_or_else(|| {
                anyhow::anyhow!(l.t(
                    "Добавьте ключ OpenAI для проверки модели.",
                    "Add an OpenAI API key to test the model."
                ))
            })?;
            let mut worker = openai::Worker::new(job, &approved, self.language)?;
            let spans = worker.transcribe(&pcm)?;
            (
                spans
                    .into_iter()
                    .map(|s| s.text)
                    .collect::<Vec<_>>()
                    .join(" "),
                String::new(),
            )
        } else {
            let kind = if id == ModelId::Parakeet {
                Kind::Dictation
            } else {
                Kind::Meeting
            };
            let (runtime, backend) = Runtime::for_model(&store, id, kind)?;
            local(&runtime, backend, &store, id, &pcm, self.language)?
        };
        Ok(score(text.trim(), self.language == "en", l)? + &hardware)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn built_in_clips_match_both_languages_and_partial_word_scoring() -> Result<()> {
        for language in ["ru", "en"] {
            let pcm = samples(language)?;
            assert!(pcm.len() > 16000 && pcm.len() < 16000 * 12);
        }
        assert!(score("Здравствуйте, доброго.", false, Language::En).is_ok());
        assert!(score("speech TEST", true, Language::Ru).is_ok());
        assert!(score("recognition", true, Language::En).is_err());
        assert!(score("", false, Language::Ru).is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires isolated checked local GGUF weights and Windows speech DLLs"]
    fn check_both_voice_features_and_local_models() -> Result<()> {
        use std::path::Path;
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        let runtime =
            Runtime::verified(&root.join("node_modules/@transcribe-cpp/win32-x64-cpu-vulkan"))?;
        let store = ModelStore::new(root.join(".artifacts/models"))
            .with_fallback(root.join("rust/crates/audio/target/test-models"))?;
        for id in [ModelId::Silero, ModelId::Sortformer] {
            eprintln!("{id:?} {}", activity(&runtime, &store, id, Language::Ru)?);
        }
        for id in [
            ModelId::Gigaam,
            ModelId::Gigaam4,
            ModelId::WhisperTurbo,
            ModelId::WhisperSmall,
            ModelId::Whisper,
            ModelId::Parakeet,
        ] {
            for code in ["ru", "en"] {
                if code == "en" && id == ModelId::Gigaam {
                    continue;
                }
                let (text, hardware) =
                    local(&runtime, Backend::Vulkan, &store, id, &samples(code)?, code)?;
                eprintln!("{id:?} {code} {hardware}");
                score(&text, code == "en", Language::En)?;
            }
        }
        Ok(())
    }
}
