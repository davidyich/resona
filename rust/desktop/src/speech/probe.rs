//! Probes use built-in clips and never open a microphone or a personal recording.
use super::{Job, openai};
use crate::Language;
use anyhow::{Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::read::GzDecoder;
use resona_audio::{
    Kind, pcm_from_le,
    speech::{
        Backend, CloudDecoder, ModelId, ModelStore, TinyAsr, decode_window,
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

// TinyASR returns no words for the legacy synthesized voice. Use two
// readings of the same sentence from FLEURS (see THIRD_PARTY_NOTICES.md).
pub(crate) fn tinyasr_sample(language: &str) -> Result<Vec<i16>> {
    Ok(if language == "en" {
        resona_audio::decode(
            include_bytes!("../../../../assets/voice-test-en.flac"),
            72_000,
        )?
    } else {
        resona_audio::decode(
            include_bytes!("../../../../assets/voice-test-ru.flac"),
            72_960,
        )?
    })
}

fn score(text: &str, english: bool, l: Language) -> Result<String> {
    let expected = if english {
        ["speech", "recognition", "test"]
    } else {
        ["здравств", "добр", "утр"]
    };
    check_words(text, expected, l)
}

fn check_words(text: &str, expected: [&str; 3], l: Language) -> Result<String> {
    ensure!(
        !text.trim().is_empty(),
        "{}",
        l.t(
            "Модель не распознала речь в тестовой записи.",
            "No speech detected in the test recording."
        )
    );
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
        let language = if id == ModelId::Tinyasr {
            super::tinyasr_language(prefs)
        } else if id == ModelId::CohereNano
            || (super::speech_languages(prefs) == "en" && id != ModelId::Gigaam)
        {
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
        if id == ModelId::Tinyasr {
            // Only English and Russian reference clips ship with the app.
            // For a Ukrainian-only preference test the model separately.
            let reference = if l == Language::Ru { "ru" } else { "en" };
            let (mode, sample_language) = match self.language {
                "en,uk" => (self.language, "en"),
                "ru,uk" => (self.language, "ru"),
                "ru,en" | "auto" => (self.language, reference),
                "uk" => (reference, reference),
                code => (code, code),
            };
            let pcm = tinyasr_sample(sample_language)?;
            let model = store.models(id, false, false)?;
            let mut session = TinyAsr::load(&model.speech, mode)?;
            let text = decode_window(&mut session, &pcm, false)?
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
                .join(" ");
            let expected = if sample_language == "en" {
                ["distinguish", "verbs", "objects"]
            } else {
                ["различать", "глаголы", "дополнения"]
            };
            let mut report = check_words(&text, expected, l)?;
            if self.language == "uk" {
                report.push_str(l.t(
                    " Встроенный пример на русском. Для диктовки выбран украинский.",
                    " The built-in sample is in English. Dictation is set to Ukrainian.",
                ));
            }
            return Ok(report);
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
            let kind = if matches!(id, ModelId::Parakeet | ModelId::CohereNano) {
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

    #[test]
    #[ignore = "requires the bundled native runtime and isolated Cohere Nano weights"]
    fn cohere_voice_check() -> Result<()> {
        let store = ModelStore::new(std::env::var("RESONA_MODELS")?);
        let prefs = serde_json::json!({"language":"es,pt"});
        let probe = Probe::new(ModelId::CohereNano, &prefs, Language::Es);
        probe.run(store.clone(), &Job::default())?;
        let (runtime, backend) = Runtime::for_model(&store, ModelId::CohereNano, Kind::Dictation)?;
        let (text, _) = local(
            &runtime,
            backend,
            &store,
            ModelId::CohereNano,
            &samples("en")?,
            "auto",
        )?;
        score(&text, true, Language::En)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires resona-tinyasr next to the test executable and isolated RESONA_MODELS"]
    fn tinyasr_voice_check() -> Result<()> {
        let store = ModelStore::new(std::env::var("RESONA_MODELS")?);
        for locale in [Language::Ru, Language::En] {
            for language in ["auto", "ru,en", "en,uk", "ru,uk", "uk"] {
                let prefs = serde_json::json!({"dictation":"tinyasr","language":language});
                let probe = Probe::new(ModelId::Tinyasr, &prefs, locale);
                eprintln!("{}", probe.run(store.clone(), &Job::default())?);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires resona-tinyasr next to the test executable and isolated RESONA_MODELS"]
    fn tinyasr_pair_keeps_ambiguous_russian_fragment_in_russian() -> Result<()> {
        let store = ModelStore::new(std::env::var("RESONA_MODELS")?);
        let model = store.models(ModelId::Tinyasr, false, false)?;
        let pcm = tinyasr_sample("ru")?;
        let recognize = |mode: &str| -> Result<String> {
            let mut session = TinyAsr::load(&model.speech, mode)?;
            Ok(decode_window(&mut session, &pcm[..32_000], false)?
                .into_iter()
                .map(|s| s.text)
                .collect::<Vec<_>>()
                .join(" "))
        };
        let russian = recognize("ru")?;
        ensure!(russian.to_lowercase().contains("различать"));
        ensure!(recognize("ru,en")? == russian);
        ensure!(recognize("en,uk")? != russian);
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
