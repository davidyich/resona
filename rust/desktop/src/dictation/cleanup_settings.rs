use super::cleanup::{self, CleanupError, Consent};
use crate::{
    Resona,
    editor::{Editor, EditorEvent},
    style::{Language, icon},
    workspace::Page,
};
use gpui::{prelude::*, *};
use resona_assistant::PROVIDERS;
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};

#[cfg(all(test, windows))]
mod render_test;
mod view;

#[derive(Clone, PartialEq)]
struct Fields {
    enabled: bool,
    provider: &'static str,
    model: String,
    prompt: String,
}

fn default_model(id: &str) -> &'static str {
    if id == "openai" {
        cleanup::DEFAULT_MODEL
    } else {
        ""
    }
}

impl Fields {
    fn read(prefs: &Value) -> Self {
        let provider = PROVIDERS
            .into_iter()
            .find(|&id| prefs["cleanupProvider"] == id)
            .unwrap_or("openai");
        Self {
            enabled: prefs["dictationCleanup"] == true,
            provider,
            model: prefs["cleanupModel"]
                .as_str()
                .unwrap_or_else(|| default_model(provider))
                .into(),
            prompt: prefs["cleanupPrompt"].as_str().unwrap_or_default().into(),
        }
    }

    fn validate(&self, key: &str, l: Language) -> Result<(), &'static str> {
        if self.enabled && (self.model.trim().is_empty() || key.trim().is_empty()) {
            return Err(l.t(
                "Укажите модель и API-ключ для обработки диктовки.",
                "Enter a model and API key for dictation cleanup.",
            ));
        }
        if self.enabled && (key.len() > 8192 || !key.bytes().all(|c| c.is_ascii_graphic())) {
            return Err(l.t("Проверьте API-ключ.", "Check the API key."));
        }
        if self.model.encode_utf16().count() > 200 || self.prompt.encode_utf16().count() > 6000 {
            return Err(l.t(
                "Название модели должно быть до 200 символов, промпт до 6000.",
                "Use up to 200 characters for the model name and 6000 for the prompt.",
            ));
        }
        Ok(())
    }

    fn patch(&self, base: &Self) -> Value {
        let mut patch = json!({});
        if self.enabled != base.enabled {
            patch["dictationCleanup"] = self.enabled.into();
        }
        if self.provider != base.provider {
            patch["cleanupProvider"] = self.provider.into();
        }
        if self.model != base.model {
            patch["cleanupModel"] = self.model.clone().into();
        }
        if self.prompt != base.prompt {
            patch["cleanupPrompt"] = self.prompt.clone().into();
        }
        patch
    }
}

pub(super) struct Form {
    base: Fields,
    revision: u64,
    enabled: bool,
    language: Language,
    selected: &'static str,
    model: Entity<Editor>,
    prompt: Entity<Editor>,
    open: bool,
    cursor: crate::picker::Cursor,
    check: Option<Task<()>>,
    status: Option<String>,
}

fn model_placeholder(id: &str, l: Language) -> &'static str {
    if id == "openai" {
        cleanup::DEFAULT_MODEL
    } else {
        l.t("API ID выбранного провайдера", "API ID from your provider")
    }
}

impl Form {
    fn new(base: Fields, revision: u64, l: Language, cx: &mut Context<Resona>) -> Self {
        let model = cx.new(|cx| {
            Editor::new(
                base.model.clone(),
                model_placeholder(base.provider, l).into(),
                false,
                cx,
            )
            .label(l.t("Модель · API ID", "Model · API ID"))
        });
        let standard = cleanup::standard(l);
        let text = if base.prompt.is_empty() {
            standard
        } else {
            &base.prompt
        };
        let prompt = cx.new(|cx| {
            Editor::new(text.to_owned(), standard.into(), true, cx)
                .label(l.t("Промпт диктовки", "Dictation prompt"))
        });
        for field in [&model, &prompt] {
            cx.subscribe(field, |app, _, event, cx| {
                if *event == EditorEvent::Change
                    && let Some(form) = &mut app.dictation.cleanup
                {
                    form.status = None;
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            enabled: base.enabled,
            selected: base.provider,
            language: l,
            base,
            revision,
            model,
            prompt,
            open: false,
            cursor: Default::default(),
            check: None,
            status: None,
        }
    }

    fn fields(&self, cx: &App) -> Fields {
        let text = self.prompt.read(cx).value();
        let prompt = if text != self.base.prompt && text == cleanup::standard(self.language) {
            ""
        } else {
            text
        };
        Fields {
            enabled: self.enabled,
            provider: self.selected,
            model: self.model.read(cx).value().trim().into(),
            prompt: prompt.into(),
        }
    }
}

impl Resona {
    pub(super) fn refresh_cleanup(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Settings {
            self.dictation.cleanup = None;
            return;
        }
        let revision = self.profile.library.revision();
        let lang = self.lang;
        let old = self.dictation.cleanup.as_mut();
        if let Some(form) = old.as_ref()
            && form.language == lang
            && form.revision == revision
        {
            return;
        }
        let base = Fields::read(self.profile.library.settings());
        let mut fields = base.clone();
        if let Some(form) = old {
            if form.language == lang && form.base == base {
                form.revision = revision;
                return;
            }
            // Keep unsaved changes while shared settings refresh or the user
            // changes language. An empty prompt follows the selected locale.
            let edited = form.fields(cx);
            if edited.enabled != form.base.enabled {
                fields.enabled = edited.enabled;
            }
            if edited.provider != form.base.provider || edited.model != form.base.model {
                fields.provider = edited.provider;
                fields.model = edited.model;
            }
            if edited.prompt != form.base.prompt {
                fields.prompt = edited.prompt;
            }
        }
        let mut next = Form::new(fields, revision, lang, cx);
        next.base = base;
        self.dictation.cleanup = Some(next);
    }

    pub(crate) fn cleanup_provider(&self) -> Option<&'static str> {
        self.dictation
            .cleanup
            .as_ref()
            .filter(|form| form.enabled)
            .map(|form| form.selected)
    }

    pub(crate) fn cleanup_dirty(&self, cx: &App) -> bool {
        self.dictation
            .cleanup
            .as_ref()
            .is_some_and(|form| form.fields(cx) != form.base)
    }

    pub(crate) fn cleanup_patch(&self, cx: &App) -> Result<Value, &'static str> {
        let Some(form) = &self.dictation.cleanup else {
            return Ok(json!({}));
        };
        let fields = form.fields(cx);
        if fields == form.base {
            return Ok(json!({}));
        }
        fields.validate(&self.provider_key(fields.provider, cx), self.lang)?;
        Ok(fields.patch(&form.base))
    }

    pub(crate) fn cleanup_saved(&mut self, cx: &mut Context<Self>) {
        self.dictation.cleanup = None;
        self.refresh_cleanup(cx);
    }

    fn cleanup_candidate(&self, cx: &App) -> Result<Consent, &'static str> {
        let invalid = self.lang.t(
            "Проверьте модель и API-ключ.",
            "Check the model and API key.",
        );
        let form = self.dictation.cleanup.as_ref().ok_or(invalid)?;
        let fields = form.fields(cx);
        let key = self.provider_key(fields.provider, cx);
        fields.validate(&key, self.lang)?;
        let prefs = json!({
            "dictationCleanup": fields.enabled,
            "cleanupProvider": fields.provider,
            "cleanupModel": fields.model,
            "cleanupPrompt": fields.prompt,
            "uiLanguage":self.lang.code(),
            "keys":{(fields.provider):key}
        });
        Consent::from_settings(&prefs).ok_or(invalid)
    }

    fn probe_cleanup(
        &mut self,
        provider: impl resona_assistant::Provider + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.profile.library.is_preview()
            || self
                .dictation
                .cleanup
                .as_ref()
                .is_none_or(|f| !f.enabled || f.check.is_some())
        {
            return;
        }
        let consent = match self.cleanup_candidate(cx) {
            Ok(consent) => Arc::new(consent),
            Err(message) => {
                self.error = Some(message.into());
                cx.notify();
                return;
            }
        };
        // Testing an unsaved provider must never opt future dictation into
        // cloud processing. Only the sample phrase leaves this form.
        let form = self.dictation.cleanup.as_mut().unwrap();
        form.status = None;
        let serial = form.model.entity_id();
        let l = self.lang;
        form.check = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            let input = l.t(
                "доброе утро встреча начнётся в 10",
                "good morning the meeting starts at 10",
            );
            let current = |app: &Resona, cx: &App| {
                app.page == Page::Settings
                    && !app.profile.library.is_preview()
                    && app
                        .dictation
                        .cleanup
                        .as_ref()
                        .is_some_and(|form| form.model.entity_id() == serial)
                    && app.cleanup_candidate(cx).as_ref().ok() == Some(consent.as_ref())
            };
            let response = cleanup::request_with(
                consent.clone(),
                vec![input.into()],
                cx,
                cleanup::CHECK_DEADLINE,
                |cx| this.update(cx, |app, cx| current(app, cx)).unwrap_or(false),
                provider,
            )
            .await;
            let _ = this.update(cx, |app, cx| {
                let still_current = current(app, cx);
                if let Some(form) = &mut app.dictation.cleanup
                    && form.model.entity_id() == serial
                {
                    form.check = None;
                    if still_current {
                        form.status =
                            Some(probe_status(l, response, started.elapsed().as_millis()));
                    }
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
}

fn probe_status(l: Language, result: Result<Vec<String>, CleanupError>, ms: u128) -> String {
    use resona_assistant::Error as ProviderError;

    match result {
        Ok(_) => match l {
            Language::Ru => format!("Тестовая фраза обработана за {ms} мс."),
            Language::En => format!("Sample processed in {ms} ms."),
            Language::Es => format!("Ejemplo procesado en {ms} ms."),
            Language::Pt => format!("Amostra processada em {ms} ms."),
            Language::Zh => format!("示例处理用时 {ms} 毫秒。"),
        },
        Err(CleanupError::TimedOut) => {
            let seconds = cleanup::CHECK_DEADLINE.as_secs();
            match l {
                Language::Ru => format!("Модель не ответила за {seconds} с. Повторите проверку."),
                Language::En => format!("No response within {seconds} seconds. Try again."),
                Language::Es => format!("Sin respuesta en {seconds} segundos. Inténtalo de nuevo."),
                Language::Pt => format!("Sem resposta em {seconds} segundos. Tente novamente."),
                Language::Zh => format!("模型在 {seconds} 秒内未响应。请重试。"),
            }
        }
        Err(CleanupError::Canceled) => l.t("Проверка отменена.", "Check canceled.").into(),
        Err(CleanupError::Provider(ProviderError::Message(message))) => message.into(),
        Err(CleanupError::Provider(ProviderError::Connection)) => l
            .t(
                "Не удалось связаться с провайдером.",
                "Could not reach the provider.",
            )
            .into(),
        Err(CleanupError::Provider(ProviderError::Http(code))) => match l {
            Language::Ru => format!("Провайдер вернул HTTP {code}."),
            Language::En => format!("The provider returned HTTP {code}."),
            Language::Es => format!("El proveedor devolvió el código HTTP {code}."),
            Language::Pt => format!("O provedor retornou o código HTTP {code}."),
            Language::Zh => format!("服务商返回了 HTTP 状态码 {code}。"),
        },
        Err(_) => l
            .t(
                "Модель не вернула подходящий текст. Проверьте, поддерживает ли она ответы в JSON.",
                "The model did not return usable text. Check that it supports JSON responses.",
            )
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn model_check_reports_the_outcome_instead_of_guessing_from_elapsed_time() {
        assert_eq!(
            probe_status(Language::En, Ok(vec!["Sample.".into()]), 2_500),
            "Sample processed in 2500 ms."
        );
        assert_eq!(
            probe_status(
                Language::En,
                Err(CleanupError::Provider(resona_assistant::Error::Http(401))),
                2_500,
            ),
            "The provider returned HTTP 401."
        );
        assert_eq!(
            probe_status(Language::Ru, Err(CleanupError::TimedOut), 25_001),
            "Модель не ответила за 25 с. Повторите проверку."
        );
    }
}
