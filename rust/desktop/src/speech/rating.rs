//! FLEURS reference results shipped with the app. No inference, device
//! inspection or model download is needed to compare models before installing.
use crate::Language;
use resona_audio::{Kind, speech::ModelId};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
struct Benchmarks {
    weights: HashMap<ModelId, String>,
    samples: HashMap<String, Sample>,
}

#[derive(Deserialize)]
struct Sample {
    words: u32,
    audio_seconds: f64,
    windows_i7: HashMap<ModelId, Modes>,
    apple_m5: HashMap<ModelId, Run>,
}

#[derive(Deserialize)]
struct Modes {
    fixed: Run,
    auto: Run,
}

#[derive(Deserialize)]
struct Run {
    errors: u32,
    seconds: f64,
}

static FLEURS: LazyLock<Benchmarks> = LazyLock::new(|| {
    serde_json::from_str(include_str!("benchmarks.json")).expect("validated FLEURS benchmarks")
});

pub(crate) fn model_rating(id: ModelId, kind: Kind, prefs: &Value, lang: Language) -> String {
    let codes = super::speech_languages(prefs);
    let ui = prefs["uiLanguage"]
        .as_str()
        .and_then(Language::from_code)
        .unwrap_or(lang)
        .code();
    // Use the same sample across the picker. Never substitute a language
    // outside the selected set or mix samples to fabricate a bilingual WER.
    let example = if codes == "auto"
        || (FLEURS.samples.contains_key(ui) && codes.split(',').any(|code| code == ui))
    {
        ui
    } else {
        codes
            .split(',')
            .find(|code| FLEURS.samples.contains_key(*code))
            .unwrap_or_else(|| codes.split(',').next().unwrap_or(ui))
    };
    let missing = lang.t("Нет замера", "Not tested");
    let handy = || {
        id.handy_measurement(example).map(|(seconds, errors)| {
            let details = format!("{} · Handy 4750U", example.to_ascii_uppercase());
            minute(lang, 2. * seconds, errors, &details, example == "zh")
        })
    };
    let Some(sample) = FLEURS.samples.get(example) else {
        return handy().unwrap_or_else(|| missing.into());
    };
    let label = match example {
        "ru" => lang.t("Русский", "Russian"),
        "en" => lang.t("Английский", "English"),
        _ => example,
    };
    // A replacement artifact with the same model ID needs fresh measurements.
    if !id
        .spec()
        .is_some_and(|spec| FLEURS.weights.get(&id) == Some(&spec.sha256))
    {
        return handy().unwrap_or_else(|| format!("{label} · {missing}"));
    }
    let dictation = kind == Kind::Dictation;
    let (run, hardware, detected) = if dictation && let Some(modes) = sample.windows_i7.get(&id) {
        let auto = codes == "auto" || codes.contains(',');
        (
            if auto { &modes.auto } else { &modes.fixed },
            "Win i7",
            auto,
        )
    } else if (!dictation || matches!(id, ModelId::WhisperTurbo | ModelId::WhisperSmall))
        && let Some(run) = sample.apple_m5.get(&id)
    {
        // The M5 measurements are fixed-language references even when
        // the user has selected multiple languages or automatic detection.
        (run, "M5", false)
    } else {
        return format!("{label} · {missing}");
    };
    let rate = 100. * f64::from(run.errors) / f64::from(sample.words);
    let raw = format!("{rate:.2}");
    let percent = raw.trim_end_matches('0').trim_end_matches('.');
    let duration = sample.audio_seconds;
    let elapsed = run.seconds;
    if dictation {
        let code = example.to_ascii_uppercase();
        let mode = match (lang, detected) {
            (Language::Zh, true) => "自动",
            (Language::Zh, false) => "指定",
            (Language::Ru, true) => "авто",
            (Language::Ru, false) => "фикс.",
            (_, true) => "auto",
            (Language::En, false) => "fixed",
            (Language::Es, false) => "fijo",
            (Language::Pt, false) => "fixo",
        };
        let details = format!("{code} {mode} · {hardware}");
        return minute(lang, 60. * elapsed / duration, rate, &details, false);
    }
    let grade = [
        (3.16, "A+"),
        (3.97, "A"),
        (5., "A−"),
        (6.3, "B+"),
        (7.94, "B"),
        (10., "B−"),
        (12.6, "C+"),
        (15.85, "C"),
        (20., "C−"),
        (30., "D"),
    ]
    .into_iter()
    .find_map(|(limit, grade)| (rate < limit).then_some(grade))
    .unwrap_or("F");
    let score = 1 + [8., 16., 32., 64.]
        .into_iter()
        .filter(|x| duration / elapsed >= *x)
        .count();
    let speed = format!("{} {score}/5", lang.t("Скорость", "Speed"));
    match lang {
        Language::Ru => format!(
            "{label} · {grade} ({} % ошибок) · {speed}",
            percent.replace('.', ",")
        ),
        Language::En => format!("{label} · {grade} ({percent}% error) · {speed}"),
        Language::Es => format!(
            "{label} · {grade} ({} % de error) · {speed}",
            percent.replace('.', ",")
        ),
        Language::Pt => format!(
            "{label} · {grade} ({}% de erro) · {speed}",
            percent.replace('.', ",")
        ),
        Language::Zh => format!("{label} · {grade}（错误率 {percent}%）· {speed}"),
    }
}

fn minute(lang: Language, seconds: f64, rate: f64, details: &str, characters: bool) -> String {
    let seconds = format!("{seconds:.2}");
    let raw = format!("{rate:.2}");
    let percent = raw.trim_end_matches('0').trim_end_matches('.');
    let time = seconds.replace('.', ",");
    let errors = percent.replace('.', ",");
    let metric = if characters { "CER" } else { "WER" };
    match lang {
        Language::Ru => format!("1 мин за ≈{time} с · {details} · {errors} % ошибок"),
        Language::En => format!("1 min in ≈{seconds} s · {details} · {percent}% {metric}"),
        Language::Es => format!("1 min en ≈{time} s · {details} · {errors} % de error"),
        Language::Pt => format!("1 min em ≈{time} s · {details} · {errors}% de erro"),
        Language::Zh => format!("每分钟≈{seconds} 秒 · {details} · 错误率 {percent}%"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn catalog_ratings_follow_audio_language_and_use_ui_locale() {
        let mut prefs = json!({"language":"auto","uiLanguage":"ru"});
        assert_eq!(
            model_rating(ModelId::Gigaam4, Kind::Meeting, &prefs, Language::Ru),
            "Русский · A (3,68 % ошибок) · Скорость 5/5"
        );
        assert_eq!(
            model_rating(ModelId::Tinyasr, Kind::Dictation, &prefs, Language::Ru),
            "1 мин за ≈0,97 с · RU авто · Win i7 · 4,89 % ошибок"
        );
        prefs["language"] = "en".into();
        assert_eq!(
            model_rating(ModelId::Tinyasr, Kind::Dictation, &prefs, Language::En),
            "1 min in ≈0.52 s · EN fixed · Win i7 · 8.73% WER"
        );
        assert_eq!(
            model_rating(ModelId::WhisperTurbo, Kind::Meeting, &prefs, Language::Ru),
            "Английский · B+ (5,42 % ошибок) · Скорость 2/5"
        );
        assert_eq!(
            model_rating(ModelId::Openai, Kind::Meeting, &prefs, Language::En),
            "English · Not tested"
        );
    }

    #[test]
    fn dictation_compares_one_minute_after_the_language_recommendation() {
        use ModelId::*;
        for (language, ui, ids, seconds) in [
            (
                "ru",
                "en",
                [Gigaam4, Tinyasr, Parakeet],
                ["1.88", "0.53", "3.17"],
            ),
            (
                "auto",
                "ru",
                [Gigaam4, Tinyasr, Parakeet],
                ["1.87", "0.97", "3.15"],
            ),
            (
                "en",
                "ru",
                [Parakeet, Tinyasr, Gigaam4],
                ["3.10", "0.52", "1.84"],
            ),
            (
                "auto",
                "en",
                [Parakeet, Tinyasr, Gigaam4],
                ["3.04", "0.95", "1.95"],
            ),
        ] {
            let prefs = json!({"language": language, "uiLanguage": ui});
            let choices = crate::speech::model_choices(&prefs, Kind::Dictation);
            assert_eq!(choices[..3], ids);
            assert!(!choices.contains(&Whisper));
            for (id, time) in ids.into_iter().zip(seconds) {
                let info = model_rating(id, Kind::Dictation, &prefs, Language::En);
                assert!(info.contains(&format!("≈{time} s")), "{info}");
            }
        }
    }

    #[test]
    fn whisper_references_identify_the_measured_language_and_hardware() {
        for (language, ui, code, turbo, small) in [
            ("ru", "en", "RU", "5.44", "3.22"),
            ("auto", "en", "EN", "5.46", "3.06"),
            ("ru,en", "ru", "RU", "5.44", "3.22"),
            ("ru,es", "es", "RU", "5.44", "3.22"),
        ] {
            let prefs = json!({"language":language,"uiLanguage":ui});
            for (id, seconds) in [
                (ModelId::WhisperTurbo, turbo),
                (ModelId::WhisperSmall, small),
            ] {
                let info = model_rating(id, Kind::Dictation, &prefs, Language::En);
                assert!(
                    info.contains(&format!("≈{seconds} s · {code} fixed · M5")),
                    "{info}"
                );
            }
        }
        let prefs = json!({"language":"ru,en","uiLanguage":"ru"});
        assert_eq!(
            model_rating(ModelId::WhisperTurbo, Kind::Dictation, &prefs, Language::Ru),
            "1 мин за ≈5,44 с · RU фикс. · M5 · 3,78 % ошибок"
        );
        for language in ["uk", "es", "pt", "zh", "es,pt"] {
            let prefs = json!({"language":language,"uiLanguage":"ru"});
            for kind in [Kind::Dictation, Kind::Meeting] {
                assert_eq!(
                    model_rating(ModelId::WhisperTurbo, kind, &prefs, Language::Ru),
                    "Нет замера"
                );
            }
        }
    }

    #[test]
    fn handy_comparisons_use_the_selected_language_and_exact_weights() {
        for (language, id, expected) in [
            ("es,pt", ModelId::CohereNano, "ES · Handy 4750U · 3.31% WER"),
            ("zh", ModelId::CohereNano, "ZH · Handy 4750U · 10.04% CER"),
            ("uk", ModelId::Parakeet, "UK · Handy 4750U · 5.71% WER"),
        ] {
            let prefs = json!({"language": language, "uiLanguage":"ru"});
            let rating = model_rating(id, Kind::Dictation, &prefs, Language::En);
            assert!(rating.ends_with(expected), "{rating}");
            assert_eq!(
                model_rating(ModelId::WhisperTurbo, Kind::Dictation, &prefs, Language::En),
                "Not tested"
            );
        }
    }

    #[test]
    fn reference_runs_match_pinned_weights_and_have_positive_durations() {
        for (id, hash) in &FLEURS.weights {
            assert_eq!(hash, &id.spec().unwrap().sha256, "{id:?}");
        }
        for (language, sample) in &FLEURS.samples {
            assert!(sample.words > 0 && sample.audio_seconds > 0.);
            let runs = sample.apple_m5.iter().chain(
                sample
                    .windows_i7
                    .iter()
                    .flat_map(|(id, modes)| [(id, &modes.fixed), (id, &modes.auto)]),
            );
            for (id, run) in runs {
                assert!(
                    FLEURS.weights.contains_key(id) && run.seconds > 0.,
                    "{language} {id:?}"
                );
            }
        }
    }
}
