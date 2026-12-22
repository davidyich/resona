use super::*;
use crate::{models::name, speech::selected};
use resona_audio::speech::ModelId::*;
use serde_json::Value;

#[derive(Default)]
pub(super) struct Plan {
    dictation: Option<ModelId>,
    meeting: Option<ModelId>,
    silence: bool,
    separate: bool,
    picked: bool,
    pub(super) pending: Option<ModelId>,
    failed: Option<ModelId>,
    stopping: bool,
    total: u64,
    completed: u64,
}

impl Plan {
    pub(super) fn pick(&mut self, menu: Menu, id: Option<ModelId>) {
        match menu {
            Menu::Microphone => return,
            Menu::Meeting => self.meeting = id,
            Menu::Dictation => {
                self.dictation = id;
                self.picked = true;
            }
        }
        self.failed = None;
    }

    fn selected(&self) -> Vec<ModelId> {
        let mut ids = Vec::new();
        if self.silence {
            ids.push(Silero);
        }
        if let Some(id) = self.dictation {
            ids.push(id);
        }
        if let Some(id) = self.meeting
            && self.dictation != Some(id)
        {
            ids.push(id);
        }
        if self.separate {
            ids.push(Sortformer);
        }
        ids
    }
}

fn choices(meeting: bool, prefs: &Value) -> Vec<ModelId> {
    let kind = if meeting {
        Kind::Meeting
    } else {
        Kind::Dictation
    };
    let preferred = ModelId::recommended(
        kind,
        prefs["language"].as_str().unwrap_or("auto"),
        prefs["uiLanguage"].as_str().unwrap_or("en"),
    );
    let mut ids = if meeting {
        vec![Gigaam4, WhisperTurbo, WhisperSmall, Whisper]
    } else {
        vec![Parakeet, Gigaam4]
    };
    ids.sort_by_key(|id| *id != preferred);
    ids
}

pub(super) fn suggested(
    meeting: bool,
    prefs: &Value,
    installed: impl Fn(ModelId) -> bool,
) -> ModelId {
    let saved = selected(
        prefs,
        if meeting {
            Kind::Meeting
        } else {
            Kind::Dictation
        },
    );
    let choices = choices(meeting, prefs);
    if meeting {
        if saved != Gigaam && prefs["meetingChosen"] == true {
            return saved;
        }
    } else {
        if saved != Gigaam && (installed(saved) || prefs["dictationChosen"] == true) {
            return saved;
        }
        if let Some(id) = choices.iter().copied().find(|id| installed(*id)) {
            return id;
        }
    }
    choices[0]
}

fn model_size(bytes: u64, l: Language) -> String {
    let gb = bytes >= 1_000_000_000;
    let (unit, factor) = if gb {
        (l.t("ГБ", "GB"), 1e9)
    } else {
        (l.t("МБ", "MB"), 1e6)
    };
    let value = bytes as f64 / factor;
    let mut amount = if gb || value < 10. {
        format!("{value:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    } else {
        format!("{value:.0}")
    };
    if l == Language::Ru {
        amount = amount.replace('.', ",");
    }
    format!("{amount}\u{a0}{unit}")
}

impl Resona {
    pub(super) fn installed(&self, id: ModelId) -> bool {
        self.models
            .available()
            .iter()
            .any(|m| m.id == id && m.installed)
    }
    fn bytes(&self, id: ModelId) -> u64 {
        self.models
            .available()
            .iter()
            .find(|m| m.id == id)
            .map_or(0, |m| m.bytes)
    }

    pub(super) fn prepare_model(&mut self, meeting: bool) {
        let id = suggested(meeting, self.profile.library.settings(), |id| {
            self.installed(id)
        });
        if meeting {
            self.guide.plan.meeting = Some(id);
        } else {
            self.guide.plan.dictation = Some(id);
        }
    }

    pub(super) fn open_model_setup(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Models;
        self.refresh_models();
        let prefs = self.profile.library.settings();
        let meeting = selected(prefs, Kind::Meeting);
        let dictation = selected(prefs, Kind::Dictation);
        self.guide.plan = Plan {
            meeting: (prefs["autoTranscribe"] == true
                && !matches!(meeting, Gigaam | Openai)
                && self.installed(meeting))
            .then_some(meeting),
            dictation: (dictation != Gigaam).then_some(dictation),
            silence: prefs["silence"] != false,
            separate: prefs["separate"] == true && self.installed(Sortformer),
            ..Default::default()
        };
        cx.notify();
    }

    fn missing_models(&self) -> Vec<ModelId> {
        self.guide
            .plan
            .selected()
            .into_iter()
            .filter(|id| !self.installed(*id))
            .collect()
    }

    pub(super) fn confirm_models(&mut self, skip: bool, cx: &mut Context<Self>) {
        if self.guide.pending() || self.models.progress().is_some() {
            return;
        }
        self.guide.plan.failed = None;
        self.guide.plan.stopping = false;
        self.guide.plan.completed = 0;
        self.guide.plan.total = if skip {
            0
        } else {
            self.missing_models().iter().map(|id| self.bytes(*id)).sum()
        };
        self.next_model(skip, cx);
    }

    fn next_model(&mut self, skip: bool, cx: &mut Context<Self>) {
        if !skip && let Some(id) = self.missing_models().first().copied() {
            self.guide.plan.pending = Some(id);
            self.download(id, cx);
            return;
        }
        let plan = &self.guide.plan;
        let prefs = self.profile.library.settings();
        let patch = match self.phase {
            Phase::Models if skip => json!({"modelsReviewed":true}),
            Phase::Models => {
                let mut patch =
                    json!({"modelsReviewed":true,"silence":plan.silence,"separate":plan.separate});
                if let Some(id) = plan.meeting {
                    patch["meeting"] = json!(id);
                    patch["meetingChosen"] = true.into();
                    patch["autoTranscribe"] = true.into();
                } else if prefs["meeting"] != "openai" {
                    patch["autoTranscribe"] = false.into();
                }
                if let Some(id) = plan.dictation {
                    patch["dictation"] = json!(id);
                    if plan.picked {
                        patch["dictationChosen"] = true.into();
                    }
                }
                patch
            }
            Phase::Guide(_) if self.guide.step == Step::MeetingModel => {
                if skip {
                    json!({"autoTranscribe":false})
                } else {
                    json!({"meeting":plan.meeting,"meetingChosen":true,"autoTranscribe":true})
                }
            }
            Phase::Guide(_) if self.guide.step == Step::Model => {
                let Some(id) = plan.dictation else { return };
                if prefs["dictation"] == id.as_str() {
                    self.advance_guide(cx);
                    return;
                }
                json!({"dictation":id,"dictationChosen":true})
            }
            _ => return,
        };
        match self.profile.library.update_settings(patch) {
            Err(error) => self.error = Some(error.to_string()),
            Ok(_) if self.phase == Phase::Models => {
                self.phase = Phase::Library;
                self.guide.plan = Plan::default();
                #[cfg(target_os = "macos")]
                self.prime_audio_access(cx);
            }
            Ok(_) => self.advance_guide(cx),
        }
        cx.notify();
    }

    pub(crate) fn guide_download_finished(
        &mut self,
        id: ModelId,
        cancelled: bool,
        cx: &mut Context<Self>,
    ) {
        if self.guide.plan.pending != Some(id) {
            return;
        }
        self.guide.plan.pending = None;
        if cancelled || !self.installed(id) {
            self.guide.plan.failed = (!cancelled).then_some(id);
            self.guide.plan.stopping = false;
            return;
        }
        self.guide.plan.completed += self.bytes(id);
        self.next_model(false, cx);
    }

    fn model_progress(&self, id: ModelId, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let plan = &self.guide.plan;
        let percent = self
            .models
            .progress()
            .filter(|(loading, _)| *loading == id)
            .map_or(0, |(_, n)| n as u64);
        let amount =
            ((100 * plan.completed + self.bytes(id) * percent) / plan.total.max(1)).min(100);
        let label = format!("{} · {amount}%", name(id));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label.clone())
                    .child(self.action(
                        if plan.stopping {
                            l.t("Отмена…", "Canceling…")
                        } else {
                            l.t("Отменить", "Cancel")
                        },
                        false,
                        !plan.stopping,
                        cx,
                        move |app, cx| {
                            app.guide.plan.stopping = true;
                            app.download(id, cx);
                        },
                    )),
            )
            .child(
                div()
                    .id("guide-progress")
                    .role(Role::ProgressIndicator)
                    .aria_label(label)
                    .h(px(5.))
                    .rounded_full()
                    .bg(self.palette.active)
                    .child(
                        div()
                            .rounded_full()
                            .h_full()
                            .bg(self.palette.accent)
                            .w(relative(amount as f32 / 100.)),
                    ),
            )
    }

    fn setup_model_options(
        &self,
        meeting: bool,
        optional: bool,
        id: Option<ModelId>,
    ) -> Vec<(String, String)> {
        let l = self.lang;
        let mut options = Vec::new();
        if optional {
            options.push((
                String::new(),
                l.t("Выбрать позже", "Choose later").to_owned(),
            ));
        }
        if id == Some(Openai) {
            options.push(("openai".to_owned(), "OpenAI".to_owned()));
        }
        options.extend(
            choices(meeting, self.profile.library.settings())
                .into_iter()
                .map(|m| (m.as_str().to_owned(), name(m).to_owned())),
        );
        options
    }

    fn model_picker(&self, meeting: bool, optional: bool, cx: &Context<Self>) -> Div {
        let id = if meeting {
            self.guide.plan.meeting
        } else {
            self.guide.plan.dictation
        };
        self.setup_picker(
            if meeting {
                Menu::Meeting
            } else {
                Menu::Dictation
            },
            self.setup_model_options(meeting, optional, id),
            id.map_or("", ModelId::as_str),
            cx,
        )
    }

    pub(super) fn model_step(&self, body: Div, meeting: bool, cx: &Context<Self>) -> Div {
        let plan = &self.guide.plan;
        let l = self.lang;
        let selection = if meeting {
            plan.meeting
        } else {
            plan.dictation
        };
        let id = selection.unwrap_or(Gigaam4);
        let installed = self.installed(id);
        let title = if meeting {
            l.t("Расшифровывать встречи?", "Transcribe meetings?")
        } else {
            l.t("Модель диктовки", "Dictation model")
        };
        let intro = if id == Openai {
            l.t("Сейчас выбран OpenAI. Решите, нужно ли отправлять аудио встреч в OpenAI для расшифровки.","You use OpenAI. Choose whether to send meeting audio to OpenAI for transcription.")
        } else if meeting {
            l.t(
                "После записи вы получите текст разговора. Можно оставить только аудио.",
                "Get a transcript after each recording, or just keep the audio.",
            )
        } else {
            l.t(
                "Речь распознаётся на этом устройстве. Подписка не нужна.",
                "Speech is recognized on this device. No subscription needed.",
            )
        };
        let detail = if id == Openai {
            l.t("Через интернет", "Cloud service")
        } else if installed {
            l.t("Уже на устройстве", "Already on this device")
        } else if id == Gigaam4 {
            l.t("Русский и английский", "Russian and English")
        } else {
            l.t("Несколько языков", "Multilingual")
        };
        let body = body
            .child(self.heading(title))
            .child(self.paragraph(intro).mt(px(-6.)))
            .child(if plan.picked {
                self.model_picker(meeting, false, cx)
            } else {
                self.setup_surface()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(name(id))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .text_color(self.palette.muted)
                                    .child(detail),
                            ),
                    )
                    .when(plan.pending.is_none(), |d| {
                        d.child(self.action_in_window(
                            l.t("Изменить", "Change"),
                            false,
                            true,
                            cx,
                            move |app, win, cx| {
                                app.guide.plan.picked = true;
                                let menu = if meeting {
                                    Menu::Meeting
                                } else {
                                    Menu::Dictation
                                };
                                let selected = selection.map_or("", ModelId::as_str);
                                let active = app
                                    .setup_model_options(meeting, false, selection)
                                    .iter()
                                    .position(|(id, _)| id == selected)
                                    .unwrap_or_default();
                                app.show_setup_picker(menu, active, win, cx);
                            },
                        ))
                    })
            })
            .when(plan.failed.is_some(), |d| {
                d.child(self.paragraph(l.t(
                    "Загрузку можно повторить или выбрать другую модель.",
                    "Retry the download or choose another model.",
                )))
            });
        if let Some(current) = plan.pending {
            return body.child(self.model_progress(current, cx));
        }
        let confirm = if !installed {
            format!(
                "{} · {}",
                l.t("Скачать", "Download"),
                model_size(self.bytes(id), l)
            )
        } else if meeting {
            l.t("Включить расшифровку", "Enable transcription")
                .to_owned()
        } else {
            l.t("Дальше", "Next").to_owned()
        };
        let ready = self.models.progress().is_none();
        body.child(
            self.actions()
                .when(meeting, |d| {
                    d.child(self.action(
                        l.t("Только запись", "Record only"),
                        false,
                        ready,
                        cx,
                        |app, cx| app.confirm_models(true, cx),
                    ))
                    .child(div().flex_1())
                })
                .child(
                    self.action(confirm, true, ready, cx, |app, cx| {
                        app.confirm_models(false, cx)
                    })
                    .when(!meeting, |d| d.w_full()),
                ),
        )
    }

    pub(super) fn model_setup(&self, size: Size<Pixels>, cx: &Context<Self>) -> Div {
        let plan = &self.guide.plan;
        let l = self.lang;
        let title = l.t("Модели речи", "Speech models");
        let compact = size.height <= px(530.);
        let mut body = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(if compact { 10. } else { 12. }))
            .p(px(if compact { 18. } else { 24. }))
            .child(self.heading(title))
            .child(self.paragraph(l.t(
                "Выберите функции. Модели скачаются после подтверждения.",
                "Choose features. Models download after you confirm.",
            )));
        for meeting in [true, false] {
            let id = if meeting {
                plan.meeting
            } else {
                plan.dictation
            };
            let title = if meeting {
                l.t(
                    "Авторасшифровка встреч и заметок",
                    "Auto-transcribe meetings and notes",
                )
            } else {
                l.t("Диктовка", "Dictation")
            };
            let detail = match id {
                Some(id) => format!(
                    "{}{}",
                    if self.installed(id) {
                        l.t("Уже на диске · ", "Already on disk · ")
                    } else {
                        ""
                    },
                    model_size(self.bytes(id), l)
                ),
                None => format!(
                    "{} · {}",
                    l.t("Рекомендуем", "Recommended"),
                    name(choices(meeting, self.profile.library.settings())[0])
                ),
            };
            body = body.child(
                self.setup_surface()
                    .child(
                        div().flex_1().min_w_0().child(title).child(
                            div()
                                .text_color(self.palette.muted)
                                .text_size(px(12.))
                                .child(detail),
                        ),
                    )
                    .child(self.model_picker(meeting, true, cx)),
            );
        }
        for (id, enabled, title) in [
            (
                Silero,
                plan.silence,
                l.t("Пропускать тишину", "Skip silence"),
            ),
            (
                Sortformer,
                plan.separate,
                l.t("Разделять реплики", "Detect speaker changes"),
            ),
        ] {
            let info = format!(
                "{} · {}{}",
                name(id),
                if self.installed(id) {
                    l.t("Уже на диске · ", "Already on disk · ")
                } else {
                    ""
                },
                model_size(self.bytes(id), l)
            );
            body = body.child(
                self.setup_surface()
                    .child(
                        div().flex_1().min_w_0().child(title).child(
                            div()
                                .text_size(px(12.))
                                .text_color(self.palette.muted)
                                .child(info),
                        ),
                    )
                    .child(
                        self.palette
                            .button(id.as_str(), title)
                            .role(Role::Switch)
                            .flex_none()
                            .aria_toggled(if enabled {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .size(px(36.))
                            .child(icon(
                                if enabled {
                                    include_bytes!("../../art/SquareCheck.svg")
                                } else {
                                    include_bytes!("../../art/Square.svg")
                                },
                                18.,
                            ))
                            .when(!self.guide.pending(), |d| {
                                d.on_click(cx.listener(move |app, _, _, cx| {
                                    app.guide.plan.failed = None;
                                    if id == Silero {
                                        app.guide.plan.silence = !enabled;
                                    } else {
                                        app.guide.plan.separate = !enabled;
                                    }
                                    cx.notify();
                                }))
                            }),
                    ),
            );
        }
        if let Some(id) = plan.failed {
            body = body.child(format!(
                "{} {}",
                l.t("Не удалось скачать", "Could not download"),
                name(id)
            ));
        }
        if let Some(id) = plan.pending {
            body = body.child(self.model_progress(id, cx));
        } else {
            let total = self
                .missing_models()
                .into_iter()
                .map(|id| self.bytes(id))
                .sum::<u64>();
            let confirm = if total == 0 {
                l.t("Продолжить", "Continue").to_owned()
            } else {
                format!(
                    "{} · {}",
                    if plan.failed.is_some() {
                        l.t("Повторить", "Retry")
                    } else {
                        l.t("Скачать", "Download")
                    },
                    model_size(total, l)
                )
            };
            body = body.child(
                self.actions()
                    .justify_between()
                    .child(self.action(
                        l.t("Пропустить", "Skip"),
                        false,
                        true,
                        cx,
                        |app, cx| app.confirm_models(true, cx),
                    ))
                    .child(self.action(confirm, true, true, cx, |app, cx| {
                        app.confirm_models(false, cx)
                    })),
            );
        }
        div()
            .w((size.width - px(32.)).min(px(568.)))
            .rounded(px(22.))
            .bg(self.palette.card)
            .shadow(self.palette.floating_shadow())
            .overflow_hidden()
            .child(crate::scrollbar::vertical(
                "setup-models-scroll",
                div().max_h(size.height - px(80.)),
                div()
                    .id("setup-models")
                    .role(Role::Region)
                    .aria_label(title)
                    .child(body),
                self.palette.ink,
            ))
    }
}
