//! Same FLEURS samples and Apple M5 measurements as ui/model-accuracy.tsx.
//! These are the catalog ratings, independent of the current machine.
use crate::Language;
use resona_audio::speech::ModelId;
use serde_json::Value;

pub(crate) fn model_rating(id: ModelId, prefs: &Value, lang: Language) -> String {
    use ModelId::*;
    let russian = match prefs["language"].as_str() {
        Some("en") => false,
        Some("ru") => true,
        _ => prefs["uiLanguage"].as_str().unwrap_or(lang.code()) == "ru",
    };
    let (label, words, duration) = if russian {
        (lang.t("Русский", "Russian"), 1984., 1208.46)
    } else {
        (lang.t("Английский", "English"), 2177., 993.94)
    };
    let (errors, elapsed) = match (russian, id) {
        (true, Gigaam4) => (73., 10.413),
        (true, Parakeet) => (86., 27.533),
        (true, Whisper) => (71., 238.537),
        (true, WhisperTurbo) => (75., 109.628),
        (true, WhisperSmall) => (211., 64.78),
        (false, Gigaam4) => (125., 9.019),
        (false, Parakeet) => (115., 19.568),
        (false, Whisper) => (113., 194.265),
        (false, WhisperTurbo) => (118., 90.382),
        (false, WhisperSmall) => (164., 50.733),
        _ => return format!("{label} · {}", lang.t("Нет замера", "Not tested")),
    };
    let rate = 100. * errors / words;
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
    let speed = 1 + [8., 16., 32., 64.]
        .into_iter()
        .filter(|x| duration / elapsed >= *x)
        .count();
    let raw = format!("{rate:.2}");
    let percent = raw.trim_end_matches('0').trim_end_matches('.');
    match lang {
        Language::Ru => format!(
            "{label} · {grade} ({} % ошибок) · Скорость {speed}/5",
            percent.replace('.', ",")
        ),
        Language::En => format!("{label} · {grade} ({percent}% error) · Speed {speed}/5"),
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
            model_rating(ModelId::Gigaam4, &prefs, Language::Ru),
            "Русский · A (3,68 % ошибок) · Скорость 5/5"
        );
        prefs["language"] = "en".into();
        assert_eq!(
            model_rating(ModelId::WhisperTurbo, &prefs, Language::Ru),
            "Английский · B+ (5,42 % ошибок) · Скорость 2/5"
        );
        assert_eq!(
            model_rating(ModelId::Openai, &prefs, Language::En),
            "English · Not tested"
        );
    }
}
