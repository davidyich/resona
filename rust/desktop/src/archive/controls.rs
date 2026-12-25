use super::{Action, Draft, INTERVALS, connected, field, service::explain, strval};
use crate::{Resona, editor::Editor, settings::ACTION_HEIGHT, style::icon};
use gpui::{prelude::*, *};
use resona_library::Library;

const COLUMN_GAP: f32 = 22.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picker {
    Provider,
    Interval,
}

#[derive(Clone, Copy)]
pub(super) enum Setting {
    Cloud,
    Existing,
    Encryption,
    Audio,
    Reuse,
    Interval(u64),
}

impl Draft {
    pub(super) fn valid(&self, lib: &Library, cx: &App) -> bool {
        let p = lib.settings();
        if connected(p) {
            return !self.encrypted || !strval(&p["keys"]["passphrase"]).trim().is_empty();
        }
        let repo = self.repo.read(cx).value().trim();
        if repo.is_empty() || self.token.read(cx).value().trim().is_empty() {
            return false;
        }
        let destination = if self.cloud {
            let endpoint = self.endpoint.read(cx).value().trim();
            resona_library::sync::Cloudflare::valid_endpoint(endpoint, repo)
        } else {
            resona_library::sync::repository(repo).is_ok()
        };
        destination
            && (!self.encrypted
                || (lib.encrypted() && (!self.existing || self.reuse_local))
                || if self.existing {
                    let password = self.password.read(cx).value();
                    !password.trim().is_empty() && password.encode_utf16().count() <= 4096
                } else {
                    self.generated.is_some()
                })
    }
}

impl Resona {
    pub(crate) fn refresh_archive_labels(&mut self, cx: &mut Context<Self>) {
        if self.settings_tab != crate::settings::Tab::Data {
            self.archive.picker = None;
            return;
        }
        let l = self.lang;
        let d = &self.archive.draft;
        let cloud = d.cloud;
        let connected = connected(self.profile.library.settings());
        let labels = Some((l, cloud, connected));
        if self.archive.labels == labels {
            return;
        }
        self.archive.labels = labels;
        let token = if connected {
            l.t("Сохранён · введите для замены", "Saved · type to replace")
        } else if cloud {
            l.t("Вставьте токен библиотеки", "Paste your library token")
        } else {
            l.t("Вставьте токен GitHub", "Paste your GitHub token")
        };
        d.token.update(cx, |field, cx| {
            field.relabel(
                if cloud {
                    "Cloudflare Worker token"
                } else {
                    "GitHub token"
                },
                token,
                cx,
            )
        });
        d.repo.update(cx, |field, cx| {
            if cloud {
                field.relabel(l.t("ID библиотеки", "Library ID"), "my-library", cx)
            } else {
                field.relabel(
                    l.t("Репозиторий GitHub", "GitHub repository"),
                    "owner/repo",
                    cx,
                )
            }
        });
        d.endpoint.update(cx, |field, cx| {
            field.relabel(
                l.t("Адрес Worker", "Worker endpoint"),
                "https://resona-sync.example.workers.dev",
                cx,
            )
        });
        d.password.update(cx, |field, cx| {
            field.relabel(
                l.t(
                    "Пароль Resona для этого архива",
                    "Resona password for this archive",
                ),
                l.t(
                    "Вставьте пароль с первого устройства",
                    "Paste the password from your first device",
                ),
                cx,
            )
        });
    }

    pub(super) fn confirm_disconnect(
        &mut self,
        confirm: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.archive.busy() {
            return;
        }
        self.archive.disconnecting = confirm;
        if confirm {
            self.archive.cancel_disconnect.focus(win, cx);
        } else {
            self.archive.disconnect_button.focus(win, cx);
        }
        cx.notify();
    }

    pub(super) fn change_archive(&mut self, setting: Setting, on: bool, cx: &mut Context<Self>) {
        if self.archive.busy() {
            return;
        }
        let d = &mut self.archive.draft;
        let l = self.lang;
        match setting {
            Setting::Cloud if d.cloud != on => {
                d.cloud = on;
                d.repo = field(
                    "",
                    if on {
                        l.t("ID библиотеки", "Library ID")
                    } else {
                        "owner/repo"
                    },
                    false,
                    cx,
                );
                d.token
                    .update(cx, |field, cx| field.set_value(String::new(), cx));
            }
            Setting::Cloud => {
                self.archive.picker = None;
                cx.notify();
                return;
            }
            Setting::Existing => d.existing = on,
            Setting::Encryption => d.encrypted = on,
            Setting::Audio => d.audio = on,
            Setting::Reuse => d.reuse_local = on,
            Setting::Interval(minutes) => d.interval = minutes,
        }
        self.archive.picker = None;
        self.archive.message = None;
        self.archive.failed = false;
        cx.notify()
    }

    fn archive_field(
        &self,
        label: &'static str,
        editor: &Entity<Editor>,
        readonly: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let draft = &self.archive.draft;
        let help = if draft.cloud {
            None
        } else if editor == &draft.repo {
            if draft.existing {
                Some(("https://github.com",l.t("Вставьте ссылку или owner/repo приватного архива с первого устройства.", "Paste the URL or owner/repo of the private archive from your first device.")))
            } else {
                Some(("https://github.com/new",l.t("Создайте пустой приватный репозиторий GitHub и выберите Private. Вставьте ссылку или owner/repo.", "Create an empty GitHub repository and select Private. Paste its URL or owner/repo.")))
            }
        } else if editor == &draft.token {
            Some(("https://github.com/settings/personal-access-tokens/new",l.t("Создайте Fine-grained personal access token. В Repository access выберите Only select repositories и только приватный архив. В Permissions → Contents выберите Read and write. Metadata добавится автоматически. Остальные права не нужны. Нажмите Generate token и вставьте токен сюда.", "Create a fine-grained personal access token. Under Repository access choose Only select repositories and your private archive. Under Permissions set Contents to Read and write. Metadata is automatic. Leave other permissions off. Click Generate token and paste it here.")))
        } else {
            None
        };
        let field = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            );
        let content = self.setting_field(
            div()
                .flex()
                .items_center()
                .h(px(ACTION_HEIGHT))
                .rounded(px(9.))
                .pl(px(10.))
                .pr(px(if help.is_some() { 2. } else { 10. }))
                .min_w_0(),
        );
        let value = div().min_w_0().flex_1().h(px(22.));
        let value = if readonly || self.archive.busy() {
            let text = if !readonly && editor != &draft.repo && editor != &draft.endpoint {
                "••••••".into()
            } else {
                editor.read(cx).value().to_owned()
            };
            value.truncate().child(text)
        } else {
            value.child(editor.clone())
        };
        field.child(content.child(value).when_some(help, |d, (url, hint)| {
            d.child(
                p.button(url, hint)
                    .role(Role::Link)
                    .size(px(30.))
                    .flex_none()
                    .tooltip(crate::appearance::hint(hint, p))
                    .child(
                        icon(include_bytes!("../../art/CircleHelp.svg"), 15.).text_color(p.muted),
                    )
                    .on_click(move |_, _, cx| cx.open_url(url)),
            )
        }))
    }

    fn archive_switch(
        &self,
        id: &'static str,
        label: &'static str,
        setting: Setting,
        on: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let hint = if self.archive.draft.existing {
            l.t(
                "Выберите тот же режим, что и на первом устройстве.",
                "Choose the same encryption setting as on your first device.",
            )
        } else {
            l.t("Защищать записи и настройки паролем перед отправкой на сервер.","Protect recordings and settings with a password before sending them to the server.")
        };
        let row = div()
            .flex()
            .items_center()
            .min_h(px(ACTION_HEIGHT))
            .min_w_0()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(label))
                    .when(matches!(setting, Setting::Encryption), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(p.muted)
                                .child(hint),
                        )
                    }),
            )
            .child(
                self.palette
                    .switch_face(
                        id,
                        if matches!(setting, Setting::Audio) {
                            l.t("Включать аудио", "Include audio")
                        } else {
                            label
                        },
                        on,
                        !self.archive.busy(),
                    )
                    .when(!self.archive.busy(), |d| {
                        d.on_click(
                            cx.listener(move |app, _, _, cx| app.change_archive(setting, !on, cx)),
                        )
                    }),
            );
        self.appearance.observe(id, row)
    }

    fn archive_interval(&self, compact: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let labels = [
            l.t("Выключено", "Off"),
            l.t("Каждые 2 минуты", "Every 2 minutes"),
            l.t("Каждые 5 минут", "Every 5 minutes"),
            l.t("Каждые 10 минут", "Every 10 minutes"),
            l.t("Ежедневно", "Daily"),
        ];
        let index = INTERVALS
            .iter()
            .position(|v| *v == self.archive.draft.interval)
            .unwrap_or_default();
        let label = l.t("Автосинхронизация", "Auto-sync");
        let select = self
            .archive_select(Picker::Interval, label, labels, index, cx)
            .w(px(if compact { 144. } else { 196. }));
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .justify_between()
            .child(div().font_weight(FontWeight::MEDIUM).child(label))
            .child(self.appearance.observe("archive-interval-select", select))
    }

    fn archive_select<const N: usize>(
        &self,
        picker: Picker,
        label: &'static str,
        labels: [&'static str; N],
        index: usize,
        cx: &Context<Self>,
    ) -> Div {
        let (id, width) = match picker {
            Picker::Provider => ("archive-service", 136.),
            Picker::Interval => ("archive-interval", 196.),
        };
        self.select_field(
            crate::picker::Select {
                id,
                title: label,
                labels: labels.into_iter().map(Into::into).collect(),
                selected: index,
                open: (self.archive.picker == Some(picker)).then_some(&self.archive.cursor),
                disabled: self.archive.busy(),
                menu_width: width,
            },
            |app| Some(&mut app.archive.cursor),
            move |app, shown| app.archive.picker = shown.then_some(picker),
            move |app, i, cx| match picker {
                Picker::Provider => app.change_archive(Setting::Cloud, i == 1, cx),
                Picker::Interval => app.change_archive(Setting::Interval(INTERVALS[i]), true, cx),
            },
            cx,
        )
        .w(px(width))
        .max_w_full()
    }

    fn archive_header(&self, linked: bool, cx: &Context<Self>) -> Div {
        let d = &self.archive.draft;
        let l = self.lang;
        let providers = ["GitHub", "Cloudflare"];
        let service = usize::from(d.cloud);
        if linked {
            return div()
                .font_weight(FontWeight::MEDIUM)
                .child(providers[service]);
        }

        let provider = self.archive_select(
            Picker::Provider,
            l.t("Сервис синхронизации", "Sync provider"),
            providers,
            service,
            cx,
        );
        let selected = usize::from(!d.existing);
        let mut group = self.segments("archive-mode", 2, selected, cx);
        group.locked = self.archive.busy();
        let width = self.main_width();
        let compact = width < px(560.);
        let modes = group
            .row(8.)
            .id("archive-mode-group")
            .role(Role::Group)
            .aria_label(l.t("Архив", "Archive"))
            .w_full()
            .children(
                [
                    (
                        l.t("Существующий архив", "Existing archive"),
                        l.t("Существующий", "Existing"),
                    ),
                    (l.t("Новый архив", "New archive"), l.t("Новый", "New")),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (name, short))| {
                    group
                        .button(i, if compact { short } else { name }, |app, next, cx| {
                            app.change_archive(Setting::Existing, next == 0, cx)
                        })
                        .flex_1()
                        .aria_label(name)
                        .aria_toggled(if selected == i {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                }),
            );
        // Give the columns the same flex basis before adding the thumb's inset.
        let modes = div()
            .flex_1()
            .min_w(px(if compact { 248. } else { 328. }))
            .max_w_full()
            .child(modes);
        self.appearance.observe(
            "archive-header",
            div()
                .flex()
                .flex_wrap()
                .gap(px(if width < px(580.) { 8. } else { COLUMN_GAP }))
                .items_center()
                .child(provider.flex_1().min_w(px(136.)))
                .child(modes),
        )
    }

    fn archive_password(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let d = &self.archive.draft;
        let lib = &self.profile.library;
        let linked = connected(lib.settings());
        let local = lib.encrypted();
        let mut area = div().flex().flex_col().gap(px(7.));
        if linked && strval(&lib.settings()["keys"]["passphrase"]).is_empty() {
            return area.child(l.t(
                "Пароль архива не сохранён. Подключите архив заново, чтобы ввести пароль.",
                "Your archive password is missing. Reconnect the archive to enter it.",
            ));
        }
        if !linked && d.existing {
            if local {
                area = area.child(self.archive_switch(
                    "archive-reuse",
                    l.t(
                        "Использовать пароль этой библиотеки",
                        "Use this library’s password",
                    ),
                    Setting::Reuse,
                    d.reuse_local,
                    cx,
                ));
            }
            if !local || !d.reuse_local {
                area = area.child(self.archive_field(
                    l.t(
                        "Пароль Resona для этого архива",
                        "Resona password for this archive",
                    ),
                    &d.password,
                    false,
                    cx,
                ));
                if local {
                    area = area.child(div().text_size(px(13.)).text_color(p.muted).child(l.t(
                        "После подключения этот пароль также защитит местную библиотеку.",
                        "After connecting, this password will also protect your local library.",
                    )));
                }
            }
            if local {
                return div().child(
                    area.id("archive-password-group")
                        .role(Role::Group)
                        .aria_label(l.t("Пароль Resona", "Resona password"))
                        .rounded(px(17.))
                        .p(px(8.))
                        .bg(p.ink.opacity(if p.ink.l < 0.5 { 0.035 } else { 0.06 })),
                );
            }
            return area;
        }
        let create = !linked && !local && d.generated.is_none();
        let label = if create {
            l.t("Создать пароль", "Create password")
        } else {
            l.t("Скопировать пароль", "Copy password")
        };
        let hint = if linked {
            l.t(
                "Сохраните пароль архива для подключения других устройств.",
                "Save the archive password to connect other devices.",
            )
        } else if local {
            l.t(
                "Для архива используется пароль библиотеки Resona.",
                "Your archive uses the Resona library password.",
            )
        } else {
            l.t(
                "Сохраните пароль в менеджере паролей для подключения других устройств.",
                "Save the password in a password manager to connect other devices.",
            )
        };
        area.flex_row()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child(hint),
            )
            .child(
                p.setting_button("archive-password", label)
                    .flex_none()
                    .h(px(ACTION_HEIGHT))
                    .px(px(10.))
                    .map(|control| self.setting_field(control))
                    .child(
                        icon(
                            if create {
                                include_bytes!("../../art/Lock.svg").as_slice()
                            } else {
                                include_bytes!("../../art/Copy.svg").as_slice()
                            },
                            15.,
                        )
                        .text_color(p.muted),
                    )
                    .child(label)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.archive.busy() {
                            return;
                        }
                        let result = if let Some(password) = &app.archive.draft.generated {
                            Ok(password.clone())
                        } else if linked {
                            app.profile
                                .library
                                .connected_archive_password()
                                .map(|v| v.to_string())
                        } else {
                            app.profile
                                .library
                                .library_password()
                                .map(|v| v.to_string())
                        };
                        match result {
                            Ok(password) if create => {
                                app.archive.draft.generated = Some(password);
                                app.archive.failed = false;
                                app.archive.message = None;
                            }
                            Ok(password) => {
                                crate::storage::copy_password(password, cx);
                                app.archive.failed = false;
                                app.archive.message =
                                    Some(app.lang.t("Пароль скопирован", "Password copied").into());
                            }
                            Err(e) => {
                                app.archive
                                    .error(explain(e, app.lang, app.archive.draft.cloud))
                            }
                        }
                        cx.notify()
                    })),
            )
    }

    pub fn archive_settings(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let lib = &self.profile.library;
        let prefs = lib.settings();
        let linked = connected(prefs);
        let d = &self.archive.draft;
        let width = self.main_width();
        let narrow = width < px(480.);
        let hint = |label| {
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(p.muted)
                .child(label)
        };
        let title = l.t("Синхронизация", "Sync");
        #[cfg(target_os = "macos")]
        if self.storage.busy() {
            return self.settings_section(
                title,
                Some(l.t(
                    "Синхронизация приостановлена, пока Resona работает с библиотекой.",
                    "Sync is paused while Resona updates the library.",
                )),
            );
        }
        if self.profile.using_original() || lib.is_preview() || !lib.is_writable() {
            return self.settings_section(
                title,
                Some(l.t(
                    "Синхронизация отключена для этой библиотеки.",
                    "Sync is unavailable for this library.",
                )),
            );
        }
        let section = self.settings_section(title, Some(l.t(
            "Записи, выбранные модели и промпты синхронизируются. Ключи и пароли остаются на устройстве.",
            "Recordings, selected models and prompts sync. Keys and passwords stay on this device.",
        )));
        let mut form = self.display_group().child(self.archive_header(linked, cx));
        if d.cloud {
            form = form.child(self.archive_field(
                l.t("Адрес Worker", "Worker endpoint"),
                &d.endpoint,
                linked,
                cx,
            ))
        }
        let destination = if d.cloud {
            l.t("ID библиотеки", "Library ID")
        } else {
            l.t("Репозиторий", "Repository")
        };
        form = form.child(
            self.appearance.observe(
                "archive-fields",
                div()
                    .flex()
                    .gap(px(COLUMN_GAP))
                    .when(narrow, |v| v.flex_col())
                    .child(self.archive_field(destination, &d.repo, linked, cx))
                    .child(self.archive_field(l.t("Токен", "Token"), &d.token, false, cx)),
            ),
        );
        if !linked {
            let encryption = if d.existing {
                l.t("Архив зашифрован", "Encrypted archive")
            } else {
                l.t("Шифровать архив", "Encrypt archive")
            };
            form = form.child(self.archive_switch(
                "archive-encrypted",
                encryption,
                Setting::Encryption,
                d.encrypted,
                cx,
            ));
        }
        form = if d.encrypted {
            form.child(self.archive_password(cx))
        } else {
            form.child(hint(l.t(
                "Архив хранится без шифрования.",
                "The archive is stored without encryption.",
            )))
        };
        let options = self.appearance.observe(
            "archive-options",
            div()
                .flex()
                .flex_wrap()
                .gap(px(12.))
                .items_center()
                .justify_between()
                .child(
                    self.archive_interval(width < px(620.), cx)
                        .flex_none()
                        .max_w_full(),
                )
                .child(
                    self.archive_switch(
                        "archive-audio",
                        if width < px(620.) {
                            l.t("Аудио", "Audio")
                        } else {
                            l.t("Включать аудио", "Include audio")
                        },
                        Setting::Audio,
                        d.audio,
                        cx,
                    )
                    .flex_none()
                    .max_w_full(),
                ),
        );
        form = form.child(options);
        if let Some(message) = &self.archive.message {
            form = form.child(
                div()
                    .id("archive-message")
                    .role(if self.archive.failed {
                        Role::Alert
                    } else {
                        Role::Status
                    })
                    .text_size(px(13.))
                    .text_color(if self.archive.failed {
                        self.archive_error_color()
                    } else {
                        p.muted
                    })
                    .child(message.clone()),
            );
        }
        if self.archive.disconnecting {
            let cancel = l.t("Отмена", "Cancel");
            let confirm = l.t("Отключить синхронизацию", "Disconnect sync");
            let notice = l.t(
                "Записи останутся на компьютере и на сервере. Токен будет удалён с устройства. Сохраните пароль Resona перед отключением.",
                "Recordings stay on your computer and the server. The token will be removed from this device. Save your Resona password before disconnecting.",
            );
            let actions = div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .child(
                    p.button("archive-cancel", cancel)
                        .track_focus(&self.archive.cancel_disconnect)
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .child(cancel)
                        .on_click(
                            cx.listener(|app, _, win, cx| app.confirm_disconnect(false, win, cx)),
                        ),
                )
                .child(
                    p.control("archive-confirm", confirm)
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .bg(rgb(0xbc303e))
                        .text_color(white())
                        .child(confirm)
                        .on_click(cx.listener(|app, _, win, cx| app.disconnect_archive(win, cx))),
                );
            return section
                .on_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                    if event.keystroke.key == "escape" {
                        app.confirm_disconnect(false, win, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(form.child(hint(notice)).child(actions));
        }
        let valid = !self.archive.busy() && d.valid(lib, cx);
        let label = if self.archive.busy() {
            l.t("Подождите…", "Working…")
        } else if linked && self.archive.changed(prefs, cx) {
            l.t("Сохранить и синхронизировать", "Save and sync")
        } else if linked {
            l.t("Синхронизировать", "Sync now")
        } else if d.existing {
            l.t("Подключить архив", "Connect archive")
        } else {
            l.t("Создать архив", "Create archive")
        };
        let leading = if linked {
            let disconnect = l.t("Отключить", "Disconnect");
            p.danger_secondary(p.control("archive-disconnect", disconnect), true)
                .track_focus(&self.archive.disconnect_button)
                .child(disconnect)
                .on_click(cx.listener(|app, _, win, cx| app.confirm_disconnect(true, win, cx)))
        } else {
            let guide = l.t("Как подключить", "How to connect");
            p.button("archive-guide", guide)
                .track_focus(&self.archive.guide.trigger)
                .child(guide)
                .when(self.archive.busy(), |s| {
                    s.opacity(0.5).cursor_default().tab_stop(false)
                })
                .when(!self.archive.busy(), |s| {
                    s.on_click(cx.listener(|app, _, win, cx| app.show_archive_guide(win, cx)))
                })
        }
        .h(px(ACTION_HEIGHT))
        .px(px(8.));
        let actions = self.appearance.observe(
            "archive-actions",
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .ml_auto()
                .gap(px(6.))
                .child(
                    p.setting_button("archive-probe", l.t("Проверить", "Test connection"))
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .map(|control| self.setting_field(control))
                        .child(l.t("Проверить", "Test connection"))
                        .when(!valid, |s| s.opacity(0.5).cursor_default().tab_stop(false))
                        .when(valid, |s| {
                            s.on_click(
                                cx.listener(|app, _, _, cx| app.submit_sync(Action::Test, cx)),
                            )
                        }),
                )
                .child(
                    p.primary(p.control("archive-apply", label), valid)
                        .h(px(ACTION_HEIGHT))
                        .px(px(12.))
                        .child(label)
                        .when(valid, |s| {
                            s.on_click(
                                cx.listener(|app, _, _, cx| app.submit_sync(Action::Apply, cx)),
                            )
                        }),
                ),
        );
        form = form.child(
            self.appearance.observe(
                "archive-footer",
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(leading)
                    .child(actions),
            ),
        );
        section.child(form)
    }

    fn archive_error_color(&self) -> Hsla {
        rgb(if self.palette.ink.l > 0.5 {
            0xff767e
        } else {
            0xce3844
        })
        .into()
    }

    pub fn archive_status(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let prefs = self.profile.library.settings();
        let cloud = connected(prefs) && !self.profile.using_original();
        let encrypted = if cloud {
            prefs["encrypted"] != false
        } else {
            self.profile.library.encrypted()
        };
        let (lock, protection) = if encrypted {
            (
                include_bytes!("../../art/LockKeyhole.svg").as_slice(),
                l.t("Зашифровано", "Encrypted"),
            )
        } else {
            (
                include_bytes!("../../art/LockKeyholeOpen.svg").as_slice(),
                l.t("Без шифрования", "Unencrypted"),
            )
        };
        let busy = self.archive.busy();
        let failed = cloud && self.archive.failed && !busy;
        let last = self
            .archive
            .last_sync
            .as_ref()
            .filter(|_| cloud && !busy && !failed);
        let progress = l.t("Синхронизация", "Syncing");
        let label = if cloud {
            if prefs["syncProvider"] == "cloudflare" {
                "Cloudflare"
            } else {
                "GitHub"
            }
        } else if busy {
            progress
        } else if self.profile.using_original() {
            l.t("Основная Resona", "Original Resona")
        } else {
            l.t("На устройстве", "On device")
        };
        let color = if failed {
            self.archive_error_color()
        } else {
            p.muted
        };
        let (glyph, detail): (AnyElement, String) = if busy {
            (crate::style::spinner(color), progress.into())
        } else if failed {
            (
                icon(include_bytes!("../../art/CloudAlert.svg"), 16.)
                    .text_color(color)
                    .into_any_element(),
                l.t("Ошибка связи", "Sync failed").into(),
            )
        } else if let Some((_, report)) = last {
            (
                icon(include_bytes!("../../art/CloudCheck.svg"), 16.)
                    .text_color(color)
                    .into_any_element(),
                format!("↓ {}   ↑ {}", report.pulled, report.pushed),
            )
        } else if cloud {
            let schedule = match super::interval(prefs) {
                0 => l.t("Вручную", "Manual").into(),
                1440 => l.t("Ежедневно", "Daily").into(),
                n if l == crate::Language::Ru => format!("Каждые {n} мин"),
                n => format!("Every {n} min"),
            };
            (
                icon(include_bytes!("../../art/Cloud.svg"), 16.)
                    .text_color(color)
                    .into_any_element(),
                schedule,
            )
        } else {
            let state = if self.profile.library.is_preview() {
                l.t("Правки в Test", "Edits in Test")
            } else {
                protection
            };
            (
                icon(include_bytes!("../../art/HardDrive.svg"), 16.)
                    .text_color(color)
                    .into_any_element(),
                state.into(),
            )
        };
        let mut lines = vec![if cloud {
            format!("{label} · {} · {protection}", strval(&prefs["repo"]))
        } else {
            format!("{label} · {protection}")
        }];
        if let Some((time, _)) = last {
            lines.push(format!("{} · {time}", l.t("Последний обмен", "Last sync")));
        }
        if cloud || busy {
            lines.push(detail.clone());
            if failed && let Some(message) = &self.archive.message {
                lines.push(message.clone());
            }
        } else {
            lines.push(
                l.t("Синхронизация не подключена.", "Sync is not connected.")
                    .into(),
            );
        }
        if prefs["meeting"] == "openai" {
            lines.push(
                l.t("Расшифровка через OpenAI.", "Transcription via OpenAI.")
                    .into(),
            );
        }
        if prefs["dictationCleanup"] == true {
            lines.push(
                l.t(
                    "Текст диктовки отправляется провайдеру для правки.",
                    "Dictated text is sent to your provider for cleanup.",
                )
                .into(),
            );
        }
        if prefs["autoIndex"] == true {
            lines.push(l.t("Включён анализ с ИИ.", "AI analysis is on.").into());
        }
        let hint = SharedString::from(lines.join("\n"));
        let open = p
            .control("sync-open", hint.clone())
            .tooltip(crate::appearance::hint(hint, p))
            .h(px(24.))
            .max_w(self.main_width() * 0.64)
            .rounded(px(7.))
            .px(px(6.))
            .gap(px(6.))
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(color)
            .hover(move |el| el.bg(p.active).text_color(p.ink))
            .child(glyph)
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(5.))
                    .child(label)
                    .child(icon(lock, 13.).text_color(color))
                    .when_some(last, |el, (time, _)| el.child(format!("· {time}")))
                    .when(failed || self.main_width() >= px(600.), |el| {
                        el.child(div().min_w_0().truncate().child(detail))
                    }),
            )
            .on_click(
                cx.listener(|app, _, _, cx| app.open_settings(crate::settings::Tab::Data, cx)),
            );
        let mut tools = div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(24.))
            .gap(px(4.))
            .child(open);
        if cloud
            && self.can_sync()
            && (!encrypted || !strval(&prefs["keys"]["passphrase"]).trim().is_empty())
        {
            let sync = l.t("Синхронизировать", "Sync");
            tools = tools.child(
                p.button("sync-now", sync)
                    .size(px(24.))
                    .flex_none()
                    .rounded(px(7.))
                    .tooltip(crate::appearance::hint(sync, p))
                    .child(icon(include_bytes!("../../art/RefreshCw.svg"), 14.).text_color(p.muted))
                    .when(busy, |el| el.opacity(0.5).tab_stop(false).cursor_default())
                    .when(!busy, |el| {
                        el.on_click(cx.listener(|app, _, _, cx| app.sync_now(cx)))
                    }),
            );
        }
        self.appearance.observe("sync-tools", tools)
    }
}
