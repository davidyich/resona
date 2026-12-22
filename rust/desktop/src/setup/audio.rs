use super::*;
use crate::media::helper;
use resona_audio::capture::query::{self, Source};
use resona_dictation::PLATFORM;
use std::time::Duration;

pub(super) fn audio_settings(mac: bool, mic: bool) -> &'static str {
    match (mac, mic) {
        (true, true) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        (true, false) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        (false, true) => "ms-settings:privacy-microphone",
        (false, false) => "ms-settings:sound",
    }
}

impl Resona {
    #[cfg(not(target_os = "macos"))]
    pub(super) fn audio_panel(&mut self, mic: bool, cx: &mut Context<Self>) {
        let target = audio_settings(false, mic);
        #[cfg(not(test))]
        cx.open_url(target);
        #[cfg(test)]
        {
            self.guide.observed_pane = Some(target);
            cx.notify();
        }
    }

    pub(super) fn mic_id(&self) -> &str {
        self.profile.library.settings()["micId"]
            .as_str()
            .unwrap_or_default()
    }

    pub(super) fn choose_microphone(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.access_disabled() || self.guide.pending() {
            return;
        }
        if self.voice_settings_open() {
            self.stage_voice_mic(id, cx);
            return;
        }
        if let Err(e) = self.profile.library.update_settings(json!({"micId":id})) {
            self.error = Some(e.to_string());
        } else {
            self.guide.mic = Signal::Idle;
            if matches!(self.phase, Phase::Guide(_)) {
                self.remember_guide();
            }
        }
        cx.notify();
    }

    pub(super) fn list_microphones(&mut self, cx: &mut Context<Self>) {
        if cfg!(test) {
            return;
        }
        let serial = self.guide.serial;
        let worker = cx.background_spawn(async move {
            helper("capture").and_then(|path| query::microphones(&path))
        });
        cx.spawn(async move |this, cx| {
            let devices = worker.await.unwrap_or_default();
            this.update(cx, |app, cx| {
                if app.guide.serial == serial {
                    app.guide.microphones = devices;
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn check_audio(&mut self, mic: bool, cx: &mut Context<Self>) {
        if self.guide.pending() || cfg!(test) {
            return;
        }
        if mic {
            self.guide.mic = Signal::Checking;
        } else {
            self.guide.system = Signal::Checking;
        }
        let serial = self.guide.serial;
        let device = if mic {
            self.mic_id().to_owned()
        } else {
            String::new()
        };
        let task = cx.background_spawn(async move {
            let path = helper("capture")?;
            query::probe(
                &path,
                if mic { Source::Mic } else { Source::System },
                &device,
            )
        });
        cx.spawn(async move |this, cx| {
            let signal = Signal::from_probe(mic, task.await.ok().as_ref());
            this.update(cx, |app, cx| {
                if app.guide.serial != serial {
                    return;
                }
                if mic {
                    app.guide.mic = signal;
                    app.list_microphones(cx);
                } else {
                    app.guide.system = signal;
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    pub(super) fn audio_step(
        &self,
        mut body: Div,
        step: Step,
        goal: Goal,
        last: bool,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.lang;
        let mic = step == Step::Mic;
        #[cfg(target_os = "macos")]
        if self.mac_needs_audio_permission(mic) {
            return self.mac_permission_step(
                body,
                if mic {
                    access::Field::Mic
                } else {
                    access::Field::System
                },
                !last && (!mic || matches!(goal, Goal::Access | Goal::Meeting)),
                cx,
            );
        }
        let signal = if mic {
            self.guide.mic
        } else {
            self.guide.system
        };
        let title = if mic {
            l.t("Проверьте микрофон", "Check your microphone")
        } else {
            l.t("Проверьте звук собеседников", "Check meeting audio")
        };
        let help = if mic {
            l.t("Нажмите «Проверить микрофон» и скажите пару слов. Проверка длится до трёх секунд, звук не сохранится.","Click Test microphone and say a few words. The check takes up to three seconds and saves no audio.")
        } else {
            l.t("Включите музыку или видео на компьютере и нажмите «Проверить звук». Запись не сохранится.","Play music or a video on your computer, then click Check audio. Nothing is saved.")
        };
        body = body
            .child(self.heading(title))
            .child(self.paragraph(help).mt(px(-6.)));
        if mic {
            body = body.child(
                self.appearance.observe(
                    "guide-microphone-row",
                    self.setup_surface()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::MEDIUM)
                                .child(l.t("Микрофон", "Microphone")),
                        )
                        .child(
                            div()
                                .flex()
                                .min_w_0()
                                .w(relative(0.60))
                                .max_w(px(240.))
                                .child(self.settings_mic_picker(cx)),
                        ),
                ),
            );
        }
        let message=match (signal,mic) {
            (Signal::Idle,_)=>"",
            (Signal::Checking,_)=>l.t("Слушаем…","Listening…"),
            (Signal::Missing,true)=>l.t("Микрофон недоступен. Проверьте подключение и разрешения.","Microphone unavailable. Check the connection and permissions."),
            (Signal::Missing,false)=>l.t("Не удалось получить звук приложений. Проверьте устройство вывода.","No app audio received. Check your output device."),
            (Signal::Silent,true)=>l.t("Микрофон подключён, но голоса не слышно. Проверьте, не выключен ли звук, или выберите другой микрофон.","The microphone is connected, but we heard no voice. Check mute or choose another microphone."),
            (Signal::Silent,false)=>l.t("Звука пока нет. Включите воспроизведение и попробуйте ещё раз.","No audio yet. Start playback and try again."),
            (Signal::Detected,true)=>l.t("Ваш голос слышно","Your voice was detected"),
            (Signal::Detected,false)=>l.t("Звук приложений слышно","App audio detected"),
        };
        if !message.is_empty() {
            body = body.child(
                div()
                    .id("sound-status")
                    .role(Role::Status)
                    .aria_label(message)
                    .text_color(self.palette.muted)
                    .when(signal == Signal::Detected, |d| {
                        d.flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(if self.palette.ink.l > 0.5 {
                                rgb(0x80dcaa)
                            } else {
                                rgb(0x147047)
                            })
                            .child(icon(include_bytes!("../../art/Check.svg"), 15.))
                    })
                    .child(message),
            );
        }
        if signal == Signal::Missing {
            let title = if mic {
                l.t("Доступ к микрофону", "Microphone access")
            } else {
                l.t("Настройки звука", "Sound settings")
            };
            body=body.child(self.setup_surface().flex_col().items_start()
                .when(mic&&cfg!(windows),|d|d.child(self.paragraph(l.t("Нажмите «Доступ к микрофону». Включите доступ для устройства, приложений и классических приложений. Отдельной строки Resona может не быть. Вернитесь и повторите проверку.","Click Microphone access. Allow microphone access for the device, apps and desktop apps. Resona may not be listed separately. Return here and test again."))))
                .child(self.action(title,false,!self.guide.pending(),cx,move|app,cx|app.allow_device(if mic{access::Field::Mic}else{access::Field::System},cx)).text_color(self.palette.accent)));
        }
        let skip =
            !last && !signal.ready() && (!mic || matches!(goal, Goal::Access | Goal::Meeting));
        let check = match (signal, mic) {
            (Signal::Idle | Signal::Checking, true) => l.t("Проверить микрофон", "Test microphone"),
            (Signal::Idle | Signal::Checking, false) => l.t("Проверить звук", "Check audio"),
            _ => l.t("Проверить ещё раз", "Test again"),
        };
        body.child(
            self.actions()
                .when(skip, |d| {
                    d.child(self.action(
                        l.t("Пропустить", "Skip"),
                        false,
                        !self.guide.pending(),
                        cx,
                        Self::advance_guide,
                    ))
                    .child(div().flex_1())
                })
                .child(
                    self.action(
                        check,
                        !signal.ready(),
                        !self.guide.pending(),
                        cx,
                        move |app, cx| app.check_audio(mic, cx),
                    )
                    .when(!skip && !signal.ready(), |d| d.w_full()),
                )
                .when(signal.ready(), |d| {
                    d.child(div().flex_1()).child(self.advance_button(last, cx))
                }),
        )
    }

    fn shortcut_names(&self) -> [String; 2] {
        let prefs = self.profile.library.settings();
        let meetings =
            ["start", "pause", "stop"].map(|key| prefs["meetingKeys"][key].as_str().unwrap_or(""));
        let hold = PLATFORM.initial_hold(
            &prefs["hotkey"],
            prefs["handsFreeHotkey"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
        );
        let free = PLATFORM.initial_hands_free(&prefs["handsFreeHotkey"], &hold, &meetings);
        [hold, free].map(|key| PLATFORM.label(&key, self.lang.t("Пробел", "Space")))
    }

    pub(super) fn keys_step(&self, body: Div, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let listen = self.profile.library.settings()["listen"] != false;
        let ready = listen && self.shortcut_ready();
        #[cfg(target_os = "macos")]
        if listen && !ready && self.mac_needs_key_permission() {
            return self.mac_permission_step(body, access::Field::Keys, true, cx);
        }
        let body =
            body.child(self.heading(l.t("Вставка текста в приложения", "Type in other apps")));
        let body = if !listen {
            body.child(self.paragraph(l.t(
                "Включите сочетание клавиш, чтобы диктовать в почте, чате или документе.",
                "Enable shortcuts to dictate in an email, chat or document.",
            )))
        } else {
            let messages = [
                l.t(
                    "Удерживайте, пока говорите. Отпустите для вставки.",
                    "Hold while speaking. Release to insert the text.",
                ),
                l.t(
                    "Нажмите один раз для старта и ещё раз для вставки.",
                    "Press once to start and again to insert the text.",
                ),
            ];
            let body = body.child(if ready {
                l.t("Горячие клавиши работают", "Shortcuts are active")
            } else {
                l.t(
                    "Проверим, реагирует ли Resona на сочетание клавиш.",
                    "Check whether Resona can listen for your shortcut.",
                )
            });
            let resumed = self.guide.goal == Some(Goal::Access);
            #[cfg(target_os = "macos")]
            let show_bindings = resumed || ready || self.guide.access.keys_granted;
            #[cfg(not(target_os = "macos"))]
            let show_bindings = resumed;
            if show_bindings {
                #[cfg(target_os = "macos")]
                let body = body.when(ready || self.guide.access.keys_granted, |body| {
                    body.child(self.mac_fn_tip(cx))
                });
                body.when(
                    self.profile.library.is_writable() && !self.shortcuts_reserved(),
                    |d| d.child(self.dictation_bindings(cx)),
                )
            } else if cfg!(target_os = "macos") {
                body
            } else {
                body.child(
                    self.setup_surface()
                        .flex_col()
                        .items_start()
                        .gap(px(12.))
                        .children(self.shortcut_names().into_iter().zip(messages).map(
                            |(key, description)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .w_full()
                                    .gap(px(14.))
                                    .text_size(px(13.))
                                    .line_height(px(20.))
                                    .child(
                                        div().w(px(114.)).flex_none().child(
                                            div()
                                                .rounded(px(7.))
                                                .bg(self.palette.card)
                                                .p(px(5.))
                                                .child(key),
                                        ),
                                    )
                                    .child(div().flex_1().min_w_0().child(description))
                            },
                        )),
                )
            }
        };
        #[cfg(target_os = "macos")]
        let body = body.when(listen && !ready && self.mac_permissions_enabled(), |body| {
            body.child(self.action(
                l.t("Перезапустить", "Restart"),
                false,
                !self.guide.pending(),
                cx,
                Self::mac_restart,
            ))
        });
        body.child(
            self.actions()
                .when(!ready, |d| {
                    d.child(self.action(
                        l.t("Настроить позже", "Set up later"),
                        false,
                        !self.guide.pending(),
                        cx,
                        Self::advance_guide,
                    ))
                    .child(div().flex_1())
                })
                .child(if ready {
                    self.advance_button(false, cx).w_full()
                } else if listen {
                    self.action(
                        l.t("Проверить клавиши", "Check shortcuts"),
                        true,
                        !self.guide.pending(),
                        cx,
                        |app, cx| app.allow_device(access::Field::Keys, cx),
                    )
                } else {
                    self.action(
                        l.t("Включить диктовку", "Enable dictation"),
                        true,
                        !self.guide.pending(),
                        cx,
                        |app, cx| app.save_setting(json!({"listen":true}), cx),
                    )
                }),
        )
    }

    fn start_trial(&mut self, cx: &mut Context<Self>) {
        if self.busy() || cfg!(test) {
            return;
        }
        self.start_trial_dictation(cx);
        if !self.is_dictating() {
            return;
        }
        let Some(id) = self.live_dictation_id().map(str::to_owned) else {
            return;
        };
        self.guide.trial = Some(id.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(15))
                .await;
            this.update(cx, |app, _| {
                if app.guide.trial.as_ref() == Some(&id)
                    && app.is_dictating()
                    && app.live_dictation_id() == Some(&id)
                {
                    app.stop_dictation();
                }
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }

    pub(super) fn trial_step(&self, mut body: Div, cx: &Context<Self>) -> (Div, Div) {
        let l = self.lang;
        let id = self.guide.trial.as_deref();
        let recording = self.is_dictating() && id.is_some() && id == self.live_dictation_id();
        let entry = id.and_then(|id| self.profile.library.get(id));
        let processing = entry.is_some_and(|e| e.status == "processing");
        let text = entry
            .map(|e| {
                e.segments
                    .iter()
                    .flat_map(|s| s.text.split_whitespace())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let success = !text.is_empty();
        let title = if recording {
            l.t("Говорите…", "Listening…")
        } else if success {
            l.t("Вот что получилось", "Here’s what we heard")
        } else {
            l.t("Попробуйте продиктовать", "Try dictating")
        };
        body = body.child(self.heading(title));
        if recording {
            return (
                body.child(self.paragraph(l.t(
                    "Скажите короткую фразу и нажмите «Завершить». Через 15 секунд запись остановится сама.",
                    "Say a short phrase and click Finish. Recording stops automatically after 15 seconds.",
                ))),
                self.actions().child(self.action(
                    l.t("Завершить", "Finish"),
                    true,
                    true,
                    cx,
                    |app, _| app.stop_dictation(),
                )),
            );
        }
        if processing {
            let status = l.t("Распознаём речь…", "Transcribing…");
            body = body.child(
                self.paragraph(status)
                    .id("guide-transcribing")
                    .role(Role::Status),
            );
        } else {
            body = if success {
                body.child(
                    self.appearance
                        .observe(
                            "guide-trial-output",
                            div()
                                .w_full()
                                .flex_none()
                                .p(px(12.))
                                .bg(self.palette.active)
                                .rounded(px(14.))
                                .child(div().w_full().whitespace_normal().child(text)),
                        )
                        .id("guide-output")
                        .role(Role::Status),
                )
            } else if id.is_some() {
                let message = entry
                    .and_then(|e| e.extra.get("message"))
                    .and_then(|m| m.as_str())
                    .unwrap_or_else(|| {
                        l.t(
                            "Мы не расслышали фразу. Проверьте микрофон и попробуйте ещё раз.",
                            "We didn’t catch that. Check your microphone and try again.",
                        )
                    });
                body.child(
                    div()
                        .id("guide-error")
                        .role(Role::Alert)
                        .child(crate::media::localized(l, message.to_owned())),
                )
            } else {
                body.child(self.paragraph(l.t("Нажмите «Диктовать» и скажите, например, «Завтра встречаемся в десять». Текст появится здесь, запись сохранится в библиотеке.","Click Dictate and say something like “Let’s meet tomorrow at ten.” The text will appear here and the recording will be saved in your library.")))
            };
            let keys = !self.shortcuts_reserved() && self.shortcut_ready();
            #[cfg(all(test, windows))]
            let keys = keys || self.guide.trial_keys_ready;
            let tip = if self.shortcuts_reserved() {
                l.t("Сейчас горячие клавиши работают в основной Resona. Выйдите из неё, чтобы использовать их в Resona Test.","The regular Resona app is using the shortcuts. Quit it to use them in Resona Test.").to_owned()
            } else if keys {
                format!(
                    "{}{}{}",
                    l.t(
                        "Поставьте курсор в поле ввода. Удерживайте ",
                        "Click in a text field. Hold "
                    ),
                    self.shortcut_names()[0],
                    l.t(
                        " и говорите. Отпустите клавиши и дождитесь текста.",
                        " and speak. Release and wait for the text to appear."
                    )
                )
            } else {
                l.t("Для диктовки в других приложениях вернитесь к шагу «Клавиши». Пока можно диктовать здесь.","To type in other apps, go back to Shortcuts. You can still dictate here.").to_owned()
            };
            body = body.child(
                self.appearance.observe(
                    "guide-trial-tip",
                    self.setup_surface()
                        .flex_col()
                        .items_start()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .when(keys, |tip| {
                            tip.child(div().w_full().font_weight(FontWeight::SEMIBOLD).child(l.t(
                                "Как диктовать в другом приложении",
                                "How to dictate in another app",
                            )))
                        })
                        .child(div().w_full().min_w_0().whitespace_normal().child(tip)),
                ),
            );
            if self.profile.library.settings()["dictationCleanup"] == true {
                body = body.child(self.paragraph(l.t(
                    "Включена обработка текста у выбранного ИИ-провайдера.",
                    "Your AI provider will also process the text.",
                )));
            }
        }
        let dictate = if id.is_some() {
            l.t("Повторить", "Try again")
        } else {
            l.t("Диктовать", "Dictate")
        };
        if !processing && (self.is_dictating() || self.recording_state().is_some()) {
            body = body.child(self.paragraph(l.t(
                "Сначала завершите текущую запись.",
                "Finish the current recording first.",
            )));
        }
        (
            body,
            self.actions()
                .when(!processing, |d| {
                    d.child(self.action(dictate, !success, !self.busy(), cx, Self::start_trial))
                })
                .child(self.action(
                    l.t("Готово", "Done"),
                    success,
                    true,
                    cx,
                    Self::advance_guide,
                )),
        )
    }
}
