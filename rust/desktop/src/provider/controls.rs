use super::*;
use crate::{appearance::hint, settings::ACTION_HEIGHT};

impl Picker {
    pub(super) fn title(self, l: Language) -> &'static str {
        match self {
            Self::Provider(Analysis) => l.t("Провайдер анализа", "Analysis provider"),
            Self::Provider(Chat) => l.t("Провайдер чата", "Chat provider"),
            Self::Effort(_) => l.t("Рассуждения", "Reasoning"),
            Self::Mode => l.t("Задачи и объекты", "Tasks and objects"),
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Provider(Analysis) => "analysis-provider",
            Self::Provider(Chat) => "chat-provider",
            Self::Effort(Analysis) => "analysis-effort",
            Self::Effort(Chat) => "chat-effort",
            Self::Mode => "objects-mode",
        }
    }
    fn choices(self, form: &ProviderForm, cx: &App) -> Vec<(&'static str, &'static str)> {
        let l = form.lang;
        match self {
            Self::Provider(_) => PROVIDERS.into_iter().zip(NAMES).collect(),
            Self::Effort(target) => {
                let i = form.selected(target);
                let name = form.models[target as usize][i].read(cx).value().trim();
                effort_choices(PROVIDERS[i], name)
                    .iter()
                    .copied()
                    .map(|id| (id, effort_name(id, l)))
                    .collect()
            }
            Self::Mode => vec![
                ("off", l.t("Не извлекать", "Off")),
                ("review", l.t("С подтверждением", "Review first")),
                ("automatic", l.t("Автоматически", "Automatic")),
            ],
        }
    }
}

impl Resona {
    pub(super) fn provider_picker(
        &self,
        picker: Picker,
        form: &ProviderForm,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.lang;
        let options = picker.choices(form, cx);
        let value = match picker {
            Picker::Provider(target) => PROVIDERS[form.selected(target)],
            Picker::Effort(target) => form.choices[target.effort()]
                [PROVIDERS[form.selected(target)]]
            .as_str()
            .unwrap_or("auto"),
            Picker::Mode => form.choices["objectMode"].as_str().unwrap_or("review"),
        };
        let idx = options
            .iter()
            .position(|&(v, _)| v == value)
            .unwrap_or_default();
        let title = match picker {
            Picker::Effort(Analysis) => l.t("Анализ · Рассуждения", "Analysis · Reasoning"),
            Picker::Effort(Chat) => l.t("Ассистент · Рассуждения", "Assistant · Reasoning"),
            _ => picker.title(l),
        };
        let labels = options.iter().map(|o| o.1.into()).collect();
        self.select_field(
            crate::picker::Select {
                id: picker.id(),
                title,
                labels,
                selected: idx,
                open: (form.picker == Some(picker)).then_some(&form.cursor),
                disabled: options.len() == 1,
                menu_width: 201.,
            },
            |app| app.provider.as_mut().map(|f| &mut f.cursor),
            move |app, shown| {
                if let Some(form) = app.provider.as_mut() {
                    form.picker = shown.then_some(picker);
                }
            },
            move |app, index, cx| {
                app.change_provider(picker, options[index].0, cx);
            },
            cx,
        )
    }

    pub(super) fn provider_secret(
        &self,
        form: &ProviderForm,
        i: usize,
        test: Option<Target>,
        cx: &Context<Self>,
    ) -> Div {
        self.provider_secret_row(
            form,
            i,
            test,
            test.map(|target| self.probe_button(form, target, cx)),
            cx,
        )
    }

    pub(crate) fn provider_voice_key_row(&self, action: Stateful<Div>, cx: &Context<Self>) -> Div {
        let Some(form) = self.provider.as_ref() else {
            return div();
        };
        self.provider_secret_row(form, 0, None, Some(action), cx)
    }

    pub(crate) fn provider_key_row(
        &self,
        provider: &str,
        action: Stateful<Div>,
        cx: &Context<Self>,
    ) -> Div {
        if let Some(form) = self.provider.as_ref()
            && let Some(i) = PROVIDERS.iter().position(|&id| id == provider)
            && !self.provider_key_shown(provider)
        {
            return self.provider_secret_row(form, i, None, Some(action), cx);
        }
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(self.palette.muted)
                    .child(self.lang.t(
                        "Используется ключ провайдера из настроек выше.",
                        "The key from your provider settings above is used.",
                    )),
            )
            .child(action)
    }

    fn provider_secret_row(
        &self,
        form: &ProviderForm,
        i: usize,
        test: Option<Target>,
        action: Option<Stateful<Div>>,
        cx: &Context<Self>,
    ) -> Div {
        let (p, l) = (self.palette, self.lang);
        let cleanup = test.is_none() && action.is_some();
        let secret = &form.keys[i];
        let remove = l.t("Удалить при сохранении", "Remove on save");
        let row = div()
            .flex()
            .flex_none()
            .min_w_0()
            .items_center()
            .gap(px(5.))
            .child(
                div()
                    .min_w_0()
                    .h(px(ACTION_HEIGHT))
                    .flex_1()
                    .px(px(10.))
                    .py(px(6.))
                    .map(|field| self.setting_field(field))
                    .rounded(px(9.))
                    .child(secret.field.clone()),
            )
            .children(action)
            .when(secret.saved, |row| {
                row.child(
                    p.button(("provider-key-remove", i), remove)
                        .size(px(ACTION_HEIGHT))
                        .flex_none()
                        .child(
                            icon(include_bytes!("../../art/Trash2.svg"), 15.).text_color(p.muted),
                        )
                        .tooltip(hint(remove, p))
                        .on_click(cx.listener(move |app, _, _, cx| app.remove_provider_key(i, cx))),
                )
            });
        let prefix = match test {
            None if !cleanup => l.t("Ключ для выжимок · ", "Summary API key · "),
            _ => l.t("Ключ ", "API key for "),
        };
        let id = match test {
            Some(Analysis) => "analysis-key",
            Some(Chat) => "chat-key",
            None if cleanup && self.settings_tab == crate::settings::Tab::Voice => "voice-key",
            None if cleanup => "cleanup-key",
            None => "summary-key",
        };
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .min_w_0()
            .flex_none()
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .child(format!("{prefix}{}", NAMES[i])),
            )
            .child(self.appearance.observe(id, row))
    }

    pub(super) fn probe_button(
        &self,
        form: &ProviderForm,
        target: Target,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (p, l) = (self.palette, self.lang);
        let title = match target {
            Analysis => l.t("Проверить модель анализа", "Test analysis model"),
            Chat => l.t("Проверить модель чата", "Test chat model"),
        };
        let running = form
            .check
            .as_ref()
            .is_some_and(|(active, _)| *active == target);
        let text = if running {
            l.t("Проверяем…", "Testing…")
        } else {
            l.t("Проверить", "Test")
        };
        p.setting_button(("test-provider", target as usize), title)
            .h(px(ACTION_HEIGHT))
            .px(px(10.))
            .flex_none()
            .map(|control| self.setting_field(control))
            .child(icon(crate::objects::symbol("Link2"), 15.).text_color(p.ink))
            .child(text)
            .tooltip(hint(
                l.t(
                    "Короткий запрос без ваших записей",
                    "Sends a short request without your recordings",
                ),
                p,
            ))
            .when(form.check.is_none(), |b| {
                b.on_click(cx.listener(move |app, _, _, cx| {
                    app.test_provider(target, HttpProvider::default(), cx)
                }))
            })
            .when(form.check.is_some(), |b| {
                b.opacity(0.65).cursor_default().tab_stop(false)
            })
    }
}
