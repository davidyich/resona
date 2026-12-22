use super::{Field, Issue, Repair};
use crate::{Resona, setup::Step};
use gpui::{prelude::*, *};

impl Resona {
    pub(in crate::setup) fn mac_accessibility_label(&self) -> &'static str {
        use std::{process::Command, sync::OnceLock};
        static VERSION: OnceLock<(u32, u32)> = OnceLock::new();
        let version = VERSION.get_or_init(|| {
            let Ok(output) = Command::new("/usr/bin/sw_vers")
                .arg("-productVersion")
                .output()
            else {
                return (0, 0);
            };
            let version = String::from_utf8_lossy(&output.stdout);
            let mut numbers = version
                .trim()
                .split('.')
                .map(|part| part.parse().unwrap_or(0));
            (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
        });
        match *version {
            (27, 0..=2) => self.lang.t(
                "Управление устройством и доступ к данным",
                "Device Control and Data Access",
            ),
            (27.., _) => self
                .lang
                .t("Конфиденциальность и безопасность", "Privacy & Security"),
            _ => self.lang.t("Универсальный доступ", "Accessibility"),
        }
    }

    pub(in crate::setup) fn mac_clear_repair(&mut self) -> bool {
        self.guide.access.repair.take().is_some()
    }

    pub(in crate::setup) fn mac_fn_tip(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        self.setup_surface().flex_col().items_start()
            .child(self.paragraph(l.t(
                "В настройках клавиатуры для Fn или клавиши глобуса выберите «Действие не требуется».",
                "In Keyboard settings, set the Fn or Globe key action to “Do Nothing”.",
            )))
            .child(self.action(l.t("Клавиатура", "Keyboard"), false, !self.guide.pending(), cx, |_, cx| {
                cx.open_url("x-apple.systempreferences:com.apple.Keyboard-Settings.extension");
            }))
    }

    pub(in crate::setup) fn mac_permission_step(
        &self,
        body: Div,
        field: Field,
        skip: bool,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.lang;
        let access = &self.guide.access;
        let issue = access.keys;
        let mic_status = access.mac_audio.as_ref().map(|state| state.mic.as_str());
        let target = Repair::missing(field, access.mac_audio.as_ref(), issue);
        let permission_only = self.guide.step == Step::MicAccess;
        let open_directly = if field == Field::Mic {
            matches!(mic_status, Some("restricted" | "denied"))
        } else {
            access.prompted.requested(field, issue)
        };
        let (heading, description, section, allow) = match field {
            Field::Mic => (
                l.t("Разрешите доступ к микрофону", "Allow microphone access"),
                l.t("Микрофон нужен для записи вашего голоса.", "The microphone captures your voice."),
                l.t("Микрофон", "Microphone"),
                l.t("Разрешить микрофон", "Allow microphone"),
            ),
            Field::System => (
                l.t("Разрешите запись звука приложений", "Allow app audio capture"),
                l.t("Resona записывает звук приложений и собеседников. Изображение экрана не сохраняется.", "Resona captures app audio and other voices. Screen images are never saved."),
                l.t("Запись экрана и системного звука", "Screen & System Audio Recording"),
                l.t("Разрешить звук", "Allow audio"),
            ),
            Field::Keys if issue == Some(Issue::Input) => (
                l.t("Разрешите мониторинг ввода", "Allow Input Monitoring"),
                l.t("Этот доступ позволяет Resona реагировать на сочетание клавиш диктовки.", "This lets Resona detect your dictation shortcut."),
                l.t("Мониторинг ввода", "Input Monitoring"),
                l.t("Разрешить мониторинг", "Allow monitoring"),
            ),
            Field::Keys => (
                l.t("Разрешите вставку текста", "Allow text insertion"),
                l.t("Этот доступ позволяет Resona вставлять надиктованный текст туда, где стоит курсор.", "This lets Resona insert dictated text at the cursor."),
                if self.mac_outside_applications() { "" } else { self.mac_accessibility_label() },
                l.t("Разрешить вставку", "Allow insertion"),
            ),
        };
        let enabled = !self.guide.pending() && !self.access_disabled();
        let skip = skip.then(|| {
            self.action(
                if field == Field::Keys {
                    l.t("Настроить позже", "Set up later")
                } else {
                    l.t("Пропустить", "Skip")
                },
                false,
                enabled,
                cx,
                move |app, cx| {
                    if permission_only {
                        app.open_step(Step::Mic, cx);
                    }
                    app.advance_guide(cx);
                },
            )
        });
        let body = body.child(self.heading(heading));
        if self.mac_outside_applications() {
            return body.child(self.paragraph(l.t(
                "Откройте Resona из «Программ», чтобы macOS запомнила разрешения для этой копии.",
                "Open Resona from Applications so macOS remembers permissions for this copy.",
            ))).child(self.actions().children(skip)
                .child(self.action(l.t("Показать в Finder", "Show in Finder"), false, enabled, cx, Self::mac_reveal))
                .child(self.action(l.t("Скопировать в «Программы»", "Copy to Applications"), true, enabled, cx, Self::mac_copy_to_applications)));
        }
        if let Some(target) = target.filter(|target| access.repair == Some(*target)) {
            let app = crate::profile::PRODUCT;
            let question = match l {
                crate::style::Language::Ru => {
                    format!("Сбросить разрешение «{section}» для {app} и запросить его снова?")
                }
                crate::style::Language::En => {
                    format!("Reset “{section}” for {app} and request it again?")
                }
            };
            return body
                .child(div().text_color(self.palette.muted).child(question))
                .child(
                    self.actions()
                        .child(self.action(
                            l.t("Отмена", "Cancel"),
                            false,
                            enabled,
                            cx,
                            |app, cx| {
                                app.mac_clear_repair();
                                cx.notify();
                            },
                        ))
                        .child(self.action(
                            l.t("Сбросить и запросить", "Reset and request"),
                            true,
                            enabled,
                            cx,
                            move |app, cx| app.mac_repair(target, cx),
                        )),
                );
        }
        let instruction = if open_directly {
            match l {
                crate::style::Language::Ru => format!(
                    "В разделе «{section}» включите {} и вернитесь в это окно.",
                    crate::profile::PRODUCT
                ),
                crate::style::Language::En => format!(
                    "Enable {} under “{section}” and return to this window.",
                    crate::profile::PRODUCT
                ),
            }
        } else {
            l.t(
                "Подтвердите запрос macOS и вернитесь в это окно.",
                "Confirm the macOS prompt and return to this window.",
            )
            .to_owned()
        };
        body.child(self.paragraph(description))
            .child(self.setup_surface().child(instruction))
            .child(
                self.actions()
                    .children(skip)
                    .child(self.action(
                        l.t("Проверить", "Check again"),
                        false,
                        enabled,
                        cx,
                        Self::refresh_access_on_focus,
                    ))
                    .child(self.action(
                        if open_directly {
                            l.t("Открыть настройки", "Open settings")
                        } else {
                            allow
                        },
                        true,
                        enabled && (field != Field::Mic || mic_status.is_some()),
                        cx,
                        move |app, cx| app.allow_device(field, cx),
                    )),
            )
            .when_some(target, |body, target| {
                body.child(
                    self.actions()
                        .child(self.action(
                            l.t("Перезапустить", "Restart"),
                            false,
                            enabled,
                            cx,
                            Self::mac_restart,
                        ))
                        .child(self.action(
                            l.t("Сбросить разрешение…", "Reset permission…"),
                            false,
                            enabled,
                            cx,
                            move |app, cx| {
                                app.guide.access.repair = Some(target);
                                cx.notify();
                            },
                        )),
                )
            })
    }
}
