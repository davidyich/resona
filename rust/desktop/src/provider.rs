//! Analysis and chat have independent model maps. Each provider has one
//! credential, shared with scheduled summaries, voice and dictation cleanup.
use crate::{
    Page, Resona,
    editor::{Editor, EditorEvent},
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use resona_assistant::{
    HttpProvider, Model, PROVIDERS, Provider, default_analysis_prompt, default_model,
    default_summary_prompt, effort_choices, provider_preferences, summary_prompt,
};
use serde_json::{Value, json};
use std::sync::Arc;

mod controls;
#[cfg(all(test, windows))]
mod render_test;
pub(crate) mod type_options;
mod view;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Analysis,
    Chat,
}
use Target::*;
impl Target {
    fn provider(self) -> &'static str {
        match self {
            Analysis => "provider",
            Chat => "assistantProvider",
        }
    }
    fn models(self) -> &'static str {
        match self {
            Analysis => "models",
            Chat => "assistantModels",
        }
    }
    fn effort(self) -> &'static str {
        match self {
            Analysis => "effort",
            Chat => "assistantEffort",
        }
    }
    fn title(self, l: Language) -> &'static str {
        match self {
            Analysis => l.t("Модель анализа · API ID", "Analysis model · API ID"),
            Chat => l.t("Модель чата · API ID", "Chat model · API ID"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Provider(Target),
    Effort(Target),
    Mode,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prompt {
    Analysis,
    Summary,
}
impl Prompt {
    fn field(self) -> &'static str {
        match self {
            Self::Analysis => "analysisPrompt",
            Self::Summary => "summaryPrompt",
        }
    }
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Analysis => l.t("Базовый промпт анализа", "Base analysis prompt"),
            Self::Summary => l.t("Промпт выжимки", "Summary prompt"),
        }
    }
    fn standard(self, l: Language) -> &'static str {
        match self {
            Self::Analysis => default_analysis_prompt(l.code()),
            Self::Summary => default_summary_prompt(l.code()),
        }
    }
    fn display(self, prefs: &Value, l: Language) -> &str {
        match self {
            Self::Analysis => prefs["analysisPrompt"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.standard(l)),
            Self::Summary => summary_prompt(prefs),
        }
    }
}

const PROMPTS: [Prompt; 2] = [Prompt::Analysis, Prompt::Summary];
const OPTIONS: [&str; 4] = ["autoIndex", "assistantEnabled", "objectMode", "cliEnabled"];
pub(crate) const NAMES: [&str; 4] = ["OpenAI", "Polza.ai", "OpenRouter", "DeepSeek"];

pub(crate) fn effort_name(id: &str, l: Language) -> &'static str {
    match id {
        "none" => l.t("Без рассуждений", "Off"),
        "low" => l.t("Низкая · быстрее", "Low · faster"),
        "medium" => l.t("Средняя", "Medium"),
        "high" => l.t("Высокая", "High"),
        _ => l.t("Как у модели", "Model default"),
    }
}

fn index(v: &Value) -> usize {
    PROVIDERS.iter().position(|&id| v == id).unwrap_or_default()
}

struct Secret {
    field: Entity<Editor>,
    changed: bool,
    saved: bool,
}
impl Secret {
    fn value<'a>(&'a self, id: &str, prefs: &'a Value, cx: &'a App) -> &'a str {
        if self.changed || !self.field.read(cx).value().is_empty() {
            self.field.read(cx).value().trim()
        } else {
            prefs["keys"][id].as_str().unwrap_or("").trim()
        }
    }
    fn new(i: usize, saved: bool, l: Language, cx: &mut Context<Resona>) -> Self {
        let hint = if saved {
            l.t(
                "Сохранён · введите для замены",
                "Saved · enter a replacement",
            )
        } else {
            l.t("Вставьте сюда ключ", "Paste your API key here")
        };
        let label = format!("{}{}", l.t("Ключ ", "API key for "), NAMES[i]);
        Self {
            field: editor("", hint, label, true, false, Some(i), cx),
            changed: false,
            saved,
        }
    }
}

fn editor(
    value: &str,
    placeholder: &str,
    label: impl Into<SharedString>,
    secret: bool,
    multiline: bool,
    key: Option<usize>,
    cx: &mut Context<Resona>,
) -> Entity<Editor> {
    let field = cx.new(|cx| {
        let e = Editor::new(value.into(), placeholder.into(), multiline, cx).label(label);
        if secret { e.sensitive() } else { e }
    });
    cx.subscribe(&field, move |app, field, event, cx| {
        if let Some(form) = &mut app.provider
            && *event == EditorEvent::Change
        {
            if let Some(i) = key
                && form.keys[i].field == field
            {
                form.keys[i].changed = true;
            }
            form.invalidate();
            cx.notify();
        }
    })
    .detach();
    field
}

pub struct ProviderForm {
    lang: Language,
    revision: Option<u64>,
    base: Value,
    choices: Value,
    models: [[Entity<Editor>; 4]; 2],
    keys: [Secret; 4],
    prompts: [Entity<Editor>; 2],
    picker: Option<Picker>,
    cursor: crate::picker::Cursor,
    check: Option<(Target, Arc<()>)>,
    status: Option<(Target, bool, String)>,
}

fn has_key(prefs: &Value, i: usize) -> bool {
    prefs["keys"][PROVIDERS[i]]
        .as_str()
        .is_some_and(|s| !s.trim().is_empty())
}

fn snapshot(prefs: &Value, l: Language) -> Value {
    let mut base = provider_preferences(prefs, &Value::Null);
    base["objectMode"] = prefs["objectMode"].as_str().unwrap_or("review").into();
    base["autoIndex"] = (prefs["autoIndex"] == true).into();
    base["assistantEnabled"] = (prefs["assistantEnabled"] == true).into();
    base["cliEnabled"] = (prefs["cliEnabled"] == true).into();
    for target in [Analysis, Chat] {
        for id in PROVIDERS {
            let k = target.effort();
            base[k][id] = prefs[k][id].as_str().unwrap_or("auto").into();
        }
    }
    for p in PROMPTS {
        base[p.field()] = p.display(prefs, l).into();
    }
    base
}

impl ProviderForm {
    #[cfg(all(test, windows))]
    pub(crate) fn fixture_key(&mut self, provider: &str, value: &str, cx: &mut App) {
        let i = PROVIDERS.iter().position(|&id| id == provider).unwrap();
        let secret = &mut self.keys[i];
        secret
            .field
            .update(cx, |field, cx| field.set_value(value.into(), cx));
        secret.changed = true;
        self.invalidate();
    }

    pub fn from_settings(
        prefs: &Value,
        provider: Option<&'static str>,
        l: Language,
        cx: &mut Context<Resona>,
    ) -> Self {
        let base = snapshot(prefs, l);
        let mut choices = base.clone();
        if let Some(id) = provider {
            choices["assistantProvider"] = id.into();
        }
        let models = [Analysis, Chat].map(|target| {
            PROVIDERS.map(|id| {
                let text = base[target.models()][id].as_str().unwrap_or("");
                editor(
                    text,
                    default_model(id).unwrap_or(""),
                    target.title(l),
                    false,
                    false,
                    None,
                    cx,
                )
            })
        });
        let prompts = PROMPTS.map(|prompt| {
            let text = base[prompt.field()].as_str().unwrap_or("");
            editor(
                text,
                prompt.standard(l),
                prompt.label(l),
                false,
                true,
                None,
                cx,
            )
        });
        Self {
            lang: l,
            revision: None,
            base,
            choices,
            models,
            prompts,
            keys: std::array::from_fn(|i| Secret::new(i, has_key(prefs, i), l, cx)),
            picker: None,
            cursor: Default::default(),
            check: None,
            status: None,
        }
    }

    fn selected(&self, target: Target) -> usize {
        index(&self.choices[target.provider()])
    }

    fn invalidate(&mut self) {
        self.status = None;
        self.check = None;
    }

    // Reconcile independent background settings updates without replacing
    // pending edits. Never retain an old value of a saved credential.
    fn refresh(&mut self, prefs: &Value, l: Language, cx: &mut Context<Resona>) {
        let next = snapshot(prefs, l);
        let language = self.lang != l;
        for (i, slot) in self.keys.iter_mut().enumerate() {
            let saved = has_key(prefs, i);
            if saved != slot.saved || language {
                let mut new = Secret::new(i, saved && !slot.changed, l, cx);
                new.saved = saved;
                if slot.changed || !slot.field.read(cx).value().is_empty() {
                    let text = slot.field.read(cx).value().to_owned();
                    new.field.update(cx, |field, cx| field.set_value(text, cx));
                    new.changed = true;
                }
                *slot = new;
            }
        }
        if next == self.base && !language {
            return;
        }
        for key in OPTIONS {
            if self.base[key] == self.choices[key] {
                self.choices[key] = next[key].clone();
            }
        }
        for target in [Analysis, Chat] {
            let k = target.provider();
            if self.choices[k] == self.base[k] {
                self.choices[k] = next[k].clone();
            }
            let (m, e) = (target.models(), target.effort());
            for (i, id) in PROVIDERS.into_iter().enumerate() {
                if self.choices[e][id] == self.base[e][id] {
                    self.choices[e][id] = next[e][id].clone();
                }
                let field = &mut self.models[target as usize][i];
                let edited = field.read(cx).value();
                let text = if self.base[m][id] == edited {
                    next[m][id].as_str().unwrap_or("")
                } else {
                    edited
                };
                if language {
                    let text = text.to_owned();
                    *field = editor(
                        &text,
                        default_model(id).unwrap_or(""),
                        target.title(l),
                        false,
                        false,
                        None,
                        cx,
                    );
                } else if text != edited {
                    let text = text.to_owned();
                    field.update(cx, |field, cx| field.set_value(text, cx));
                }
            }
        }
        for prompt in PROMPTS {
            let field = &mut self.prompts[prompt as usize];
            let edited = field.read(cx).value();
            let text = if self.base[prompt.field()] == edited {
                next[prompt.field()].as_str().unwrap_or("")
            } else if edited == prompt.standard(self.lang) {
                prompt.standard(l)
            } else {
                edited
            };
            if language {
                let text = text.to_owned();
                *field = editor(
                    &text,
                    prompt.standard(l),
                    prompt.label(l),
                    false,
                    true,
                    None,
                    cx,
                );
            } else if text != edited {
                let text = text.to_owned();
                field.update(cx, |field, cx| field.set_value(text, cx));
            }
        }
        self.lang = l;
        self.base = next;
        self.invalidate();
    }

    fn patch(&self, cx: &App) -> Value {
        let mut changes = json!({});
        for key in OPTIONS {
            if self.base[key] != self.choices[key] {
                changes[key] = self.choices[key].clone();
            }
        }
        for target in [Analysis, Chat] {
            let (p, m, e) = (target.provider(), target.models(), target.effort());
            if self.choices[p] != self.base[p] {
                changes[p] = self.choices[p].clone();
            }
            for (i, id) in PROVIDERS.into_iter().enumerate() {
                let text = self.models[target as usize][i].read(cx).value();
                if self.base[m][id] != text {
                    changes[m][id] = text.into();
                }
                if self.choices[e][id] != self.base[e][id] {
                    changes[e][id] = self.choices[e][id].clone();
                }
            }
        }
        for (i, secret) in self.keys.iter().enumerate() {
            let text = secret.field.read(cx).value();
            if secret.changed || !text.is_empty() {
                changes["keys"][PROVIDERS[i]] = text.trim().into();
            }
        }
        for prompt in PROMPTS {
            let k = prompt.field();
            let edit = self.prompts[prompt as usize].read(cx).value();
            let text = if edit.is_empty() {
                prompt.standard(self.lang)
            } else {
                edit
            };
            if self.base[k] != text {
                changes[k] = if prompt == Prompt::Analysis && text == prompt.standard(self.lang) {
                    "".into()
                } else {
                    text.into()
                };
            }
        }
        changes
    }

    pub fn dirty(&self, cx: &App) -> bool {
        self.patch(cx).as_object().is_some_and(|p| !p.is_empty())
    }

    fn validate(&self, prefs: &Value, cleanup: Option<&str>, cx: &App) -> Result<(), &'static str> {
        let l = self.lang;
        for target in [Analysis, Chat] {
            let required = self.choices[if target == Analysis {
                "autoIndex"
            } else {
                "assistantEnabled"
            }] == true;
            for (i, field) in self.models[target as usize].iter().enumerate() {
                let value = field.read(cx).value();
                if value.encode_utf16().count() > 200
                    || required && i == self.selected(target) && value.trim().is_empty()
                {
                    return Err(l.t(
                        "Укажите модель длиной до 200 символов.",
                        "Enter a model name up to 200 characters long.",
                    ));
                }
            }
        }
        for prompt in PROMPTS {
            let value = self.prompts[prompt as usize].read(cx).value();
            if value.encode_utf16().count() > 6000
                || prompt == Prompt::Summary && !value.is_empty() && value.trim().is_empty()
            {
                return Err(l.t(
                    "Заполните промпт до 6000 символов или верните исходный текст.",
                    "Use up to 6000 characters for the prompt or restore the default.",
                ));
            }
        }
        for (i, key) in self.keys.iter().enumerate() {
            let id = PROVIDERS[i];
            if !key.value(id, prefs, cx).is_empty() {
                continue;
            }
            if cleanup == Some(id) {
                return Err(l.t(
                    "Укажите модель и API-ключ для обработки диктовки.",
                    "Enter a model and API key for dictation cleanup.",
                ));
            }
            if has_key(prefs, i)
                && ["daily", "weekly"].iter().any(|&p| {
                    prefs["schedules"][p]["enabled"] == true
                        && prefs["schedules"][p]["provider"] == id
                })
            {
                return Err(l.t("Для выжимок укажите модель и сохраните ключ провайдера на вкладке «Анализ».","For scheduled summaries, enter a model and save its provider key under Analysis."));
            }
        }
        Ok(())
    }

    fn probe(&self, target: Target, prefs: &Value, cx: &App) -> Result<Model, &'static str> {
        let i = self.selected(target);
        let id = PROVIDERS[i];
        let key = self.keys[i].value(id, prefs, cx);
        let model = self.models[target as usize][i].read(cx).value().trim();
        let effort = self.choices[target.effort()][id].as_str().unwrap_or("auto");
        if model.encode_utf16().count() > 200 || key.is_empty() || model.is_empty() {
            return Err(self.lang.t(
                "Выберите модель и укажите ключ в разделе «Анализ»",
                "Choose a model and enter its key under Analysis",
            ));
        }
        Model::selected(
            &json!({"uiLanguage":self.lang.code(),"keys":{(id):key}}),
            id,
            model,
            effort,
        )
        .map_err(|_| {
            self.lang.t(
                "Проверьте выбранные настройки",
                "Check the selected settings",
            )
        })
    }
}

impl Resona {
    pub(crate) fn provider_key(&self, provider: &str, cx: &App) -> String {
        let prefs = self.profile.library.settings();
        if let Some(form) = self.provider.as_ref()
            && let Some(i) = PROVIDERS.iter().position(|&id| id == provider)
        {
            return form.keys[i].value(provider, prefs, cx).into();
        }
        prefs["keys"][provider]
            .as_str()
            .unwrap_or_default()
            .trim()
            .into()
    }
    pub(crate) fn provider_key_shown(&self, provider: &str) -> bool {
        self.provider.as_ref().is_some_and(|form| {
            PROVIDERS[form.selected(Analysis)] == provider
                || form.choices["assistantEnabled"] == true
                    && PROVIDERS[form.selected(Chat)] == provider
        })
    }

    pub fn refresh_provider(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Settings {
            self.provider = None;
            self.appearance
                .leave_settings(self.objects.graph_options_open());
            return;
        }
        self.refresh_archive_labels(cx);
        let lib = &self.profile.library;
        let prefs = lib.settings();
        let form = self
            .provider
            .get_or_insert_with(|| ProviderForm::from_settings(prefs, None, self.lang, cx));
        if form.revision != Some(lib.revision()) || form.lang != self.lang {
            form.refresh(prefs, self.lang, cx);
            form.revision = Some(lib.revision());
        }
        if self.settings_tab != crate::settings::Tab::Analysis {
            form.picker = None;
        }
    }

    pub(crate) fn settings_changed(&self, cx: &App) -> bool {
        self.voice_dirty()
            || self.appearance.dirty()
            || self.cleanup_dirty(cx)
            || self.provider.as_ref().is_some_and(|form| form.dirty(cx))
    }

    #[cfg(any(test, feature = "test-channel"))]
    pub(crate) fn provider_dirty(&self, cx: &App) -> bool {
        self.settings_changed(cx)
            || self
                .provider
                .as_ref()
                .is_some_and(|form| form.check.is_some())
    }

    pub(crate) fn save_provider(&mut self, cx: &mut Context<Self>) {
        self.end_key_capture(cx);
        self.refresh_provider(cx);
        let Some(form) = self.provider.as_ref() else {
            return;
        };
        let prefs = self.profile.library.settings();
        let changes = form
            .validate(prefs, self.cleanup_provider(), cx)
            .and_then(|_| Ok([self.cleanup_patch(cx)?, self.voice_patch(cx)?]));
        let mut patch = form.patch(cx);
        self.appearance.extend_patch(patch.as_object_mut().unwrap());
        match changes {
            Ok(changes) => {
                for change in changes {
                    if let Value::Object(fields) = change {
                        patch.as_object_mut().unwrap().extend(fields);
                    }
                }
            }
            Err(message) => {
                self.error = Some(message.into());
                cx.notify();
                return;
            }
        }
        let id = PROVIDERS[form.selected(Chat)];
        let reset = patch.get("assistantProvider").is_some()
            || patch["assistantEnabled"] == false
            || patch["assistantModels"].get(id).is_some()
            || patch["keys"].get(id).is_some();
        if let Err(e) = self.commit_provider_patch(patch) {
            self.error = Some(e.to_string());
            cx.notify();
            return;
        }
        if reset {
            self.chat.invalidate_model(cx);
        }
        self.provider = Some(ProviderForm::from_settings(
            self.profile.library.settings(),
            None,
            self.lang,
            cx,
        ));
        self.sections_saved();
        self.cleanup_saved(cx);
        self.voice_saved(cx);
        self.notify_user(self.lang.t("Настройки сохранены", "Settings saved"), cx);
        cx.notify();
    }

    fn test_provider(
        &mut self,
        target: Target,
        provider: impl Provider + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.provider.as_mut().filter(|form| form.check.is_none()) else {
            return;
        };
        form.invalidate();
        let model = match form.probe(target, self.profile.library.settings(), cx) {
            Ok(m) => m,
            Err(e) => {
                form.status = Some((target, false, e.to_owned()));
                cx.notify();
                return;
            }
        };
        let token = Arc::new(());
        form.check = Some((target, token.clone()));
        let lang = self.lang;
        let task = cx.background_spawn(async move { model.check(&provider) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |app, cx| {
                if let Some(view) = &mut app.provider
                    && view
                        .check
                        .as_ref()
                        .is_some_and(|(_, active)| Arc::ptr_eq(active, &token))
                {
                    view.check = None;
                    let message = match outcome {
                        Ok(text) => (target, true, text),
                        Err(resona_assistant::Error::Connection) => (
                            target,
                            false,
                            lang.t(
                                "Сервис не ответил. Проверьте соединение и повторите попытку.",
                                "The service did not respond. Check your connection and try again.",
                            )
                            .to_owned(),
                        ),
                        Err(e) => (target, false, e.to_string()),
                    };
                    view.status = Some(message);
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    fn change_provider(&mut self, picker: Picker, value: &'static str, cx: &mut Context<Self>) {
        let Some(form) = &mut self.provider else {
            return;
        };
        form.picker = None;
        form.invalidate();
        match picker {
            Picker::Provider(target) => form.choices[target.provider()] = value.into(),
            Picker::Effort(target) => {
                let i = form.selected(target);
                form.choices[target.effort()][PROVIDERS[i]] = value.into();
            }
            Picker::Mode => form.choices["objectMode"] = value.into(),
        }
        cx.notify();
    }

    fn reset_prompt(&mut self, prompt: Prompt, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.provider {
            form.invalidate();
            form.prompts[prompt as usize].update(cx, |field, cx| {
                field.set_value(prompt.standard(self.lang).into(), cx)
            });
            cx.notify();
        }
    }

    fn remove_provider_key(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.provider {
            form.invalidate();
            let mut slot = Secret::new(i, false, self.lang, cx);
            slot.changed = true;
            slot.saved = true;
            form.keys[i] = slot;
            cx.notify();
        }
    }
}
