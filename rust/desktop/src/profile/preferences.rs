use crate::{Resona, style::Language};
use resona_assistant::default_summary_prompt;
use resona_audio::{Kind, speech::ModelId};
use resona_dictation::PLATFORM;
use resona_library::providers::is_default_summary_prompt;
use serde_json::{Value, json};

pub(super) fn opening_language(marker: Option<&Value>, locale: &str) -> Language {
    marker
        .and_then(|marker| marker["language"].as_str())
        .and_then(Language::from_code)
        .or_else(|| Language::from_code(locale))
        .unwrap_or(Language::En)
}

pub(super) fn initialize(
    prefs: &Value,
    patch: &mut Value,
    lang: Language,
    fresh: bool,
) -> anyhow::Result<()> {
    if fresh {
        // The shared beta defaults are the starting point. Only a genuinely
        // new vault gets the recommendations for the chosen UI language.
        let mut defaults: Value = serde_json::from_str(include_str!("defaults.json"))?;
        defaults["keys"] = json!({
            "openai":"","polza":"","deepseek":"","openrouter":"","token":"","passphrase":""
        });
        defaults["autoTranscribe"] = false.into();
        defaults["uiLanguage"] = lang.code().into();
        defaults["dictation"] = ModelId::recommended(Kind::Dictation, "auto", lang.code())
            .as_str()
            .into();
        defaults["meeting"] = ModelId::recommended(Kind::Meeting, "auto", lang.code())
            .as_str()
            .into();
        let initial = defaults.as_object_mut().unwrap();
        if let Some(fields) = prefs.as_object() {
            initial.extend(fields.clone());
        }
        if let Some(fields) = patch.as_object_mut() {
            initial.append(fields);
        }
        *patch = defaults;
    }

    let field = |key: &str| patch.get(key).unwrap_or(&prefs[key]);
    let default_prompt = field("summaryPrompt")
        .as_str()
        .is_none_or(is_default_summary_prompt);
    let held = PLATFORM.initial_hold(
        field("hotkey"),
        field("handsFreeHotkey")
            .as_str()
            .is_some_and(|s| !s.is_empty()),
    );
    let meeting = field("meetingKeys");
    let keys = ["start", "pause", "stop"].map(|key| meeting[key].as_str().unwrap_or(""));
    let hands_free = PLATFORM.initial_hands_free(field("handsFreeHotkey"), &held, &keys);
    if field("hotkey") != held.as_str() || field("handsFreeHotkey") != hands_free.as_str() {
        patch["hotkey"] = held.into();
        patch["handsFreeHotkey"] = hands_free.into();
    }
    if default_prompt {
        patch["summaryPrompt"] = default_summary_prompt(lang.code()).into();
    }
    Ok(())
}

fn language_patch(prefs: &Value, lang: Language, installed: impl Fn(ModelId) -> bool) -> Value {
    let mut patch = json!({"uiLanguage": lang.code()});
    if prefs["uiLanguage"] == lang.code() {
        return patch;
    }
    for (field, chosen, kind) in [
        ("meeting", "meetingChosen", Kind::Meeting),
        ("dictation", "dictationChosen", Kind::Dictation),
    ] {
        let auto = crate::speech::speech_languages(prefs) == "auto";
        if !auto || prefs[chosen] == true || (kind == Kind::Meeting && prefs[field] == "openai") {
            continue;
        }
        let recommended = ModelId::recommended(kind, "auto", lang.code());
        let selected = crate::speech::selected(prefs, kind);
        if installed(recommended) || !installed(selected) {
            patch[field] = recommended.as_str().into();
        }
    }
    patch
}

impl Resona {
    pub(crate) fn set_ui_language(&mut self, lang: Language) -> anyhow::Result<()> {
        let patch = language_patch(self.profile.library.settings(), lang, |id| {
            self.models
                .available()
                .iter()
                .any(|m| m.id == id && m.installed)
        });
        self.profile.initialize(patch, lang)?;
        self.lang = lang;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_profiles_use_green_without_overwriting_an_existing_accent() -> anyhow::Result<()> {
        for language in Language::ALL {
            let mut initial = json!({});
            initialize(&json!({}), &mut initial, language, true)?;
            assert_eq!(initial["accent"], "green");
            let mut imported = json!({});
            initialize(&json!({"accent":"blue"}), &mut imported, language, true)?;
            assert_eq!(imported["accent"], "blue");
            let mut edit = json!({"theme":"dark"});
            initialize(&imported, &mut edit, language, false)?;
            assert!(edit.get("accent").is_none());
        }
        Ok(())
    }

    #[test]
    fn installation_language_overrides_the_system_locale() {
        for (locale, lang) in [
            ("es-MX", Language::Es),
            ("pt_BR", Language::Pt),
            ("zh-Hans-CN", Language::Zh),
        ] {
            assert_eq!(opening_language(None, locale), lang);
            assert_eq!(
                opening_language(Some(&json!({"language":lang.code()})), "ru-RU"),
                lang
            );
        }
        for locale in ["RU", "ru_RU", "ru-KZ"] {
            assert!(opening_language(None, locale) == Language::Ru);
            assert!(opening_language(Some(&json!({"language":"en"})), locale) == Language::En);
        }
        for locale in ["ruzz", "uk-UA", "en-RU", ""] {
            assert!(opening_language(None, locale) == Language::En);
            assert!(opening_language(Some(&json!({"language":"ru"})), locale) == Language::Ru);
        }
    }

    #[test]
    fn fresh_chinese_profile_starts_with_multilingual_speech_models() -> anyhow::Result<()> {
        let mut initial = json!({});
        initialize(&json!({}), &mut initial, Language::Zh, true)?;
        assert_eq!(initial["uiLanguage"], "zh");
        assert_eq!(initial["dictation"], "cohereNano");
        assert_eq!(initial["meeting"], "whisperTurbo");
        Ok(())
    }

    #[test]
    fn ui_language_updates_only_automatic_speech_recommendations() {
        let mut prefs =
            json!({"uiLanguage":"ru","language":"ru,en","meeting":"gigaam4","dictation":"gigaam4"});
        assert_eq!(
            language_patch(&prefs, Language::Zh, |_| true),
            json!({"uiLanguage":"zh"})
        );
        prefs["language"] = "auto".into();
        assert_eq!(
            language_patch(&prefs, Language::Zh, |_| true),
            json!({"uiLanguage":"zh","meeting":"whisperTurbo","dictation":"cohereNano"})
        );
        prefs["meetingChosen"] = true.into();
        assert_eq!(
            language_patch(&prefs, Language::Zh, |_| true),
            json!({"uiLanguage":"zh","dictation":"cohereNano"})
        );
    }

    #[test]
    fn changing_languages_preserves_custom_prompts_and_explicit_models() -> anyhow::Result<()> {
        let prefs = json!({
            "uiLanguage":"ru", "language":"auto", "summaryPrompt":"Список участников",
            "meeting":"openai", "dictation":"gigaam4", "dictationChosen":true,
            "hotkey":"Alt+KeyF", "handsFreeHotkey":"Alt+KeyH",
        });
        let mut patch = language_patch(&prefs, Language::En, |_| true);
        initialize(&prefs, &mut patch, Language::En, false)?;
        assert_eq!(patch, json!({"uiLanguage":"en"}));
        let mut prefs = prefs;
        prefs["summaryPrompt"] = default_summary_prompt("ru").into();
        prefs["language"] = "ru".into();
        prefs["dictationChosen"] = false.into();
        let mut patch = language_patch(&prefs, Language::En, |_| true);
        initialize(&prefs, &mut patch, Language::En, false)?;
        assert_eq!(
            patch,
            json!({"uiLanguage":"en","summaryPrompt":default_summary_prompt("en")})
        );
        Ok(())
    }
}
