use super::*;
use crate::settings::{ACTION_HEIGHT, GROUP_GAP, settings_stack};
fn caption(text: impl Into<SharedString>, p: crate::style::Palette) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(p.muted)
        .child(text.into())
}
fn group() -> Div {
    div().flex().flex_none().flex_col().min_w_0().gap(px(8.))
}

impl Resona {
    fn provider_group(&self, form: &ProviderForm, target: Target, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let i = form.selected(target);
        let id = PROVIDERS[i];
        let field = &form.models[target as usize][i];
        let narrow = self.main_width() < px(560.);
        let labeled = |label: &'static str, content: Div, weight: f32| {
            group()
                .gap(px(5.))
                .when(!narrow, |d| d.flex_1().flex_basis(relative(weight / 3.2)))
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .child(label),
                )
                .child(content)
        };
        let provider = Picker::Provider(target);
        let effort = Picker::Effort(target);
        let model_id = if target == Analysis {
            "analysis-model"
        } else {
            "chat-model"
        };
        let model = self.appearance.observe(
            model_id,
            div().min_w_0().flex_none().child(
                div()
                    .h(px(ACTION_HEIGHT))
                    .min_w_0()
                    .px(px(10.))
                    .py(px(6.))
                    .map(|field| self.setting_field(field))
                    .rounded(px(9.))
                    .child(field.clone()),
            ),
        );
        let columns = div()
            .flex()
            .min_w_0()
            .flex_none()
            .gap(px(if narrow { 8. } else { GROUP_GAP }))
            .when(narrow, |row| row.flex_col())
            .when(!narrow, |row| row.items_end())
            .child(labeled(
                provider.title(l),
                self.provider_picker(provider, form, cx),
                0.9,
            ))
            .child(labeled(target.title(l), model, 1.3))
            .child(labeled(
                effort.title(l),
                self.provider_picker(effort, form, cx),
                1.,
            ));
        let example = default_model(id).unwrap_or("");
        let name = NAMES[i];
        let hint = l
            .t(
                "Скопируйте API ID чат-модели из каталога {name}, например {example}.",
                "In the {name} model catalog, copy a chat model’s API ID, e.g. {example}.",
            )
            .replace("{name}", name)
            .replace("{example}", example);
        let mut content = group()
            .gap(px(GROUP_GAP))
            .child(group().child(columns).child(caption(hint, p)));
        if target == Chat && form.selected(Analysis) == i {
            content=content.child(div().flex().min_w_0().items_center().gap(px(8.))
                .child(caption(l.t("Один ключ провайдера используется для анализа и чата. Модели выбираются отдельно.","Analysis and chat share the provider key. Their models are selected separately."),p).flex_1())
                .child(self.probe_button(form,target,cx)));
        } else {
            content = content.child(self.provider_secret(form, i, Some(target), cx));
        }
        if let Some((t, ok, message)) = &form.status
            && *t == target
        {
            content = content.child(
                div()
                    .id(("provider-status", target as usize))
                    .role(Role::Status)
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        icon(
                            if *ok {
                                include_bytes!("../../art/Check.svg").as_slice()
                            } else {
                                include_bytes!("../../art/CircleHelp.svg").as_slice()
                            },
                            16.,
                        )
                        .text_color(if *ok { p.accent } else { p.muted }),
                    )
                    .child(caption(message.clone(), p).flex_1()),
            );
        }
        content
    }

    fn prompt_field(&self, form: &ProviderForm, prompt: Prompt, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let field = &form.prompts[prompt as usize];
        let restore = l.t("Вернуть исходный", "Restore default");
        let text=match prompt {
            Prompt::Analysis=>l.t("Пожелания из заметок и устные просьбы дополняют анализ встречи. Формат ответа и выбранные разделы сохраняются.","Notes and spoken requests add to the meeting analysis. The response format and enabled sections still apply."),
            Prompt::Summary=>l.t("Задаёт текст выжимки записи и выжимок с ИИ в календаре. Не меняет извлечение задач и объектов.","Controls recording summaries and AI summaries in Calendar. Does not change task and object extraction."),
        };
        let changed = field.read(cx).value() != prompt.standard(l);
        let narrow = self.main_width() < px(560.);
        group()
            .child(div().text_size(px(13.)).child(prompt.label(l)))
            .child(
                div()
                    .h(px(122.))
                    .flex_none()
                    .min_w_0()
                    .px(px(10.))
                    .py(px(6.))
                    .map(|field| self.setting_field(field))
                    .rounded(px(9.))
                    .child(field.clone()),
            )
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .flex_none()
                    .gap(px(10.))
                    .when(narrow, |row| row.flex_col().items_start())
                    .when(!narrow, |row| row.items_center())
                    .child(caption(text, p).when(!narrow, |s| s.flex_1()))
                    .child(
                        p.setting_button(("restore-prompt", prompt as usize), restore)
                            .h(px(ACTION_HEIGHT))
                            .px(px(10.))
                            .map(|field| self.setting_field(field))
                            .flex_none()
                            .child(
                                icon(include_bytes!("../../art/RotateCcw.svg"), 15.)
                                    .text_color(p.muted),
                            )
                            .child(restore)
                            .when(!changed, |s| {
                                s.opacity(0.5).cursor_default().tab_stop(false)
                            })
                            .when(changed, |s| {
                                s.on_click(
                                    cx.listener(move |app, _, _, cx| app.reset_prompt(prompt, cx)),
                                )
                            }),
                    ),
            )
    }

    pub fn provider_settings(&self, form: &ProviderForm, cx: &Context<Self>) -> Div {
        let prefs = self.profile.library.settings();
        let (p, l) = (self.palette, self.lang);
        let chat = form.choices["assistantEnabled"] == true;
        let auto = form.choices["autoIndex"] == true;
        let show_hint = !self.profile.library.encrypted() && !self.profile.library.is_preview();
        let narrow = self.main_width() < px(560.);
        let toggle =
            |key: &'static str, title: &'static str, description: &'static str, on: bool| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(GROUP_GAP))
                    .min_w_0()
                    .child(
                        group()
                            .flex_1()
                            .gap(px(1.))
                            .child(title)
                            .child(caption(description, p)),
                    )
                    .child(self.switch_control(key, title, on).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if let Some(form) = &mut app.provider {
                                form.invalidate();
                                form.choices[key] = (!on).into();
                                cx.notify();
                            }
                        },
                    )))
            };
        let analysis = self.settings_section(
            l.t("Модель анализа", "Analysis model"),
            show_hint.then_some(l.t(
                "API-ключи сохраняются без шифрования. Включить шифрование библиотеки можно в разделе «Данные».",
                "API keys are saved unencrypted. You can enable library encryption under Data.",
            )))
            .child(self.display_group()
                .child(self.provider_group(form, Analysis, cx)));
        let mut body=settings_stack()
            .child(analysis)
            .child(self.settings_section(l.t("Анализ записей","Recording analysis"), None)
                .child(self.display_group()
                .child(toggle("autoIndex",l.t("Автоматический анализ","Automatic analysis"),l.t("Отправлять провайдеру расшифровки новых встреч и заметок.","Send new meeting and note transcripts to your provider."),auto))
                .child(div().flex().flex_none().min_w_0().gap(px(8.))
                    .when(narrow,|row|row.flex_col()).when(!narrow,|row|row.items_center())
                    .child(group().gap(px(3.)).when(!narrow,|d|d.flex_1()).child(Picker::Mode.title(l))
                        .child(caption(l.t("Только из включённых разделов. В чате всегда нужно подтверждение.","Only enabled sections. Chat always asks before creating items."),p)))
                    .child(div().flex_none().when(!narrow,|d|d.w(px(201.))).child(self.provider_picker(Picker::Mode,form,cx))))
                .when(form.choices["objectMode"]!="off",|d|d.child(self.object_analysis_settings(cx)))
                .child(self.prompt_field(form,Prompt::Analysis,cx))))
            .child(self.settings_section(l.t("Выжимка с ИИ","AI summary"), None).child(self.display_group().child(self.prompt_field(form,Prompt::Summary,cx))))
            .child(self.summary_settings(cx))
            .child(self.settings_section(l.t("Ассистент в библиотеке","Library assistant"), None)
                .child(self.display_group()
                .child(toggle("assistantEnabled",l.t("Чат рядом с поиском","Chat alongside search"),l.t("Провайдер получит вопрос, недавнюю переписку и текст выбранных и связанных записей и объектов. Диктовки исключены.","Your provider receives the question, recent messages and text from selected and linked recordings and objects. Dictations are excluded."),chat))
                .when(chat,|d|d.child(self.provider_group(form,Chat,cx)))))
            .child(self.cleanup_settings(cx))
            .child(self.recipe_settings(cx));
        for (i, id) in PROVIDERS.into_iter().enumerate() {
            if i != form.selected(Analysis)
                && !(chat && i == form.selected(Chat))
                && !has_key(prefs, i)
                && self.cleanup_provider() != Some(id)
                && ["daily", "weekly"].iter().any(|&k| {
                    prefs["schedules"][k]["enabled"] == true
                        && prefs["schedules"][k]["provider"] == id
                })
            {
                body = body.child(self.provider_secret(form, i, None, cx));
            }
        }
        body.when(!self.profile.library.is_preview(), |body| {
            let access = toggle(
                "cliEnabled",
                l.t("Доступ через CLI", "CLI access"),
                l.t(
                    "Программы вашей учётной записи смогут читать текст видимых разделов, без аудио и ключей.",
                    "Programs under your account can read text from visible sections. Audio and keys stay private.",
                ),
                form.choices["cliEnabled"] == true,
            );
            body.child(
                self.settings_section(l.t("Локальные агенты", "Local agents"), None)
                    .child(self.display_group().child(self.appearance.observe("cliEnabled", access))),
            )
        })
    }
}
