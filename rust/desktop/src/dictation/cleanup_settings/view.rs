use super::*;
use crate::settings::ACTION_HEIGHT;

fn group() -> Div {
    div().flex().flex_none().flex_col().min_w_0().gap(px(8.))
}

impl Resona {
    fn cleanup_select(&mut self, provider: &'static str, cx: &mut Context<Self>) {
        if let Some(form) = self.dictation.cleanup.as_mut() {
            form.open = false;
            if form.selected != provider {
                form.selected = provider;
                form.check = None;
                form.status = None;
                form.model.update(cx, |editor, cx| {
                    editor.relabel(
                        self.lang.t("Модель · API ID", "Model · API ID"),
                        model_placeholder(provider, self.lang),
                        cx,
                    );
                    editor.set_value(default_model(provider).into(), cx);
                });
            }
            cx.notify();
        }
    }

    fn cleanup_picker(&self, form: &Form, cx: &Context<Self>) -> Div {
        let index = PROVIDERS
            .iter()
            .position(|&id| id == form.selected)
            .unwrap_or_default();
        self.select_field(
            crate::picker::Select {
                id: "cleanup-picker",
                title: self.lang.t("Провайдер диктовки", "Dictation provider"),
                labels: crate::provider::NAMES.into_iter().map(Into::into).collect(),
                selected: index,
                open: form.open.then_some(&form.cursor),
                disabled: false,
                menu_width: 201.,
            },
            |app| app.dictation.cleanup.as_mut().map(|f| &mut f.cursor),
            |app, shown| {
                if let Some(form) = app.dictation.cleanup.as_mut() {
                    form.open = shown;
                }
            },
            |app, i, cx| app.cleanup_select(PROVIDERS[i], cx),
            cx,
        )
    }

    fn cleanup_options(&self, form: &Form, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let narrow = self.main_width() < px(560.);
        let caption = |s: SharedString| {
            div()
                .min_w_0()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(p.muted)
                .child(s)
        };
        let field = |label: &'static str, content: Div| {
            group()
                .gap(px(5.))
                .child(div().text_size(px(13.)).child(label))
                .child(content)
        };
        let editor = |field: &Entity<Editor>, height: f32| {
            self.setting_field(
                div()
                    .min_w_0()
                    .flex_none()
                    .rounded(px(9.))
                    .px(px(10.))
                    .py(px(6.))
                    .h(px(height))
                    .child(field.clone()),
            )
        };
        let checking = form.check.is_some();
        let check = if checking {
            l.t("Отменить", "Cancel")
        } else {
            l.t("Проверить", "Check")
        };
        let can_check = !self.profile.library.is_preview();
        let probe = self
            .setting_field(
                p.setting_button("check-cleanup", check)
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .px(px(12.))
                    .child(check),
            )
            .when(!can_check, |d| {
                d.tab_stop(false).opacity(0.5).cursor_default()
            })
            .when(can_check, |d| {
                d.on_click(cx.listener(|app, _, _, cx| {
                    if let Some(form) = &mut app.dictation.cleanup
                        && form.check.take().is_some()
                    {
                        form.status =
                            Some(app.lang.t("Проверка отменена.", "Check canceled.").into());
                        cx.notify();
                    } else {
                        app.probe_cleanup(resona_assistant::HttpProvider::default(), cx);
                    }
                }))
            });
        let status = if checking {
            Some(l.t("Проверяем модель…", "Checking model…").to_owned())
        } else {
            form.status.clone()
        };
        let reset = l.t("Вернуть исходный", "Restore default");
        let standard = cleanup::standard(l);
        let changed = form.prompt.read(cx).value() != standard;
        let restore = self
            .setting_field(
                p.setting_button("restore-cleanup", reset)
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .px(px(10.))
                    .child(
                        icon(include_bytes!("../../../art/RotateCcw.svg"), 15.).text_color(p.muted),
                    )
                    .child(reset),
            )
            .when(!changed, |d| {
                d.opacity(0.5).tab_stop(false).cursor_default()
            })
            .when(changed, |d| {
                d.on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(form) = app.dictation.cleanup.as_mut() {
                        form.prompt
                            .update(cx, |field, cx| field.set_value(standard.into(), cx));
                        form.check = None;
                        form.status = None;
                        cx.notify();
                    }
                }))
            });
        let details=l.t(
            "Resona проверяет, что правка сохраняет слова, их порядок и числа. Если проверка не прошла, вставляется исходный текст.",
            "Resona checks the words, their order and numbers. If the check fails, the original text is inserted."
        );
        let missing = l.t(
            "Укажите API ID модели у выбранного провайдера.",
            "Enter the model's API ID from the selected provider.",
        );
        let check_seconds = cleanup::CHECK_DEADLINE.as_secs();
        let dictation_seconds = cleanup::DICTATION_DEADLINE.as_secs();
        let notice = match l {
            Language::Ru => format!(
                "Проверка ждёт ответ до {check_seconds} с, обработка диктовки — до {dictation_seconds} с. Если модель не ответит вовремя или возникнет ошибка, Resona вставит исходный текст. Длинные диктовки пропускаются. Действует тариф провайдера."
            ),
            Language::En => format!(
                "The check waits up to {check_seconds} seconds. Dictation cleanup waits up to {dictation_seconds} seconds. If the model times out or returns an error, Resona inserts the original text. Long dictations are skipped. Provider charges apply."
            ),
            Language::Es => format!(
                "La prueba espera hasta {check_seconds} segundos y la corrección del dictado hasta {dictation_seconds} segundos. Si el modelo tarda más o devuelve un error, Resona inserta el texto original. Los dictados largos no se corrigen. Se aplican las tarifas del proveedor."
            ),
            Language::Pt => format!(
                "O teste aguarda até {check_seconds} segundos e a correção do ditado até {dictation_seconds} segundos. Se o modelo demorar mais ou retornar um erro, o Resona insere o texto original. Ditados longos não são corrigidos. Aplicam-se as tarifas do provedor."
            ),
            Language::Zh => format!(
                "测试最多等待 {check_seconds} 秒，听写校正最多等待 {dictation_seconds} 秒。如果模型超时或返回错误，Resona 会插入原文。过长的听写将跳过校正。服务商按其费率收费。"
            ),
        };
        group()
            .gap(px(12.))
            .child(
                self.appearance.observe(
                    "cleanup-fields",
                    div()
                        .flex()
                        .min_w_0()
                        .gap(px(8.))
                        .when(narrow, |d| d.flex_col())
                        .child(
                            field(l.t("Провайдер", "Provider"), self.cleanup_picker(form, cx))
                                .when(!narrow, |d| d.flex_1().flex_basis(relative(0.4))),
                        )
                        .child(
                            self.appearance
                                .observe(
                                    "cleanup-model",
                                    field(
                                        l.t("Модель · API ID", "Model · API ID"),
                                        editor(&form.model, ACTION_HEIGHT),
                                    ),
                                )
                                .when(!narrow, |d| d.flex_1().flex_basis(relative(0.6))),
                        ),
                ),
            )
            .child(self.provider_key_row(form.selected, probe, cx))
            .when_some(status, |d, status| {
                d.child(
                    div()
                        .id("cleanup-result")
                        .role(Role::Status)
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.muted)
                        .child(status),
                )
            })
            .child(field(
                l.t("Промпт диктовки", "Dictation prompt"),
                editor(&form.prompt, 122.),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .min_w_0()
                    .when(narrow, |d| d.flex_col().items_start())
                    .when(!narrow, |d| d.items_center())
                    .child(caption(details.into()).when(!narrow, |d| d.flex_1()))
                    .child(restore),
            )
            .when(form.model.read(cx).value().trim().is_empty(), |d| {
                d.child(caption(missing.into()))
            })
            .child(caption(notice.into()))
    }

    pub(crate) fn cleanup_settings(&self, cx: &Context<Self>) -> Div {
        let Some(form) = &self.dictation.cleanup else {
            return div();
        };
        let (p, l) = (self.palette, self.lang);
        let title = l.t("Обработка диктовки", "Dictation cleanup");
        let label = l.t("Подправлять диктовку с ИИ", "Polish dictation with AI");
        let description=l.t(
            "ИИ исправляет пунктуацию и отдельные ошибки. Провайдер получает только текст диктовки. Оригинал остаётся в библиотеке.",
            "AI fixes punctuation and individual recognition errors. Only the dictated text goes to the provider. The original stays in your library."
        );
        let toggle = self
            .switch_control("dictation-cleanup", label, form.enabled)
            .on_click(cx.listener(|app, _, _, cx| {
                if let Some(form) = app.dictation.cleanup.as_mut() {
                    form.enabled = !form.enabled;
                    form.check = None;
                    form.status = None;
                    form.open = false;
                    cx.notify();
                }
            }));
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w_0()
            .child(
                group().flex_1().gap(px(3.)).child(label).child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.muted)
                        .child(description),
                ),
            )
            .child(toggle);
        self.settings_section(title, None).child(
            self.display_group()
                .child(self.appearance.observe("cleanup-switch", row))
                .when(form.enabled, |d| d.child(self.cleanup_options(form, cx))),
        )
    }
}
