use super::*;
use crate::settings::{ACTION_HEIGHT, GROUP_GAP, settings_stack};
fn backup(l: Language) -> &'static str {
    l.t(
        "Сохраните пароль Resona для восстановления библиотеки и подключения других устройств.",
        "Save your Resona password to recover your library and connect other devices.",
    )
}

impl Resona {
    fn storage_copy(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let label = if self.storage.copied {
            l.t("Скопировано", "Copied")
        } else {
            l.t("Скопировать пароль", "Copy password")
        };
        let image = if self.storage.copied {
            include_bytes!("../../art/Check.svg").as_slice()
        } else {
            include_bytes!("../../art/Copy.svg").as_slice()
        };
        p.setting_button("storage-copy", label)
            .flex_none()
            .h(px(ACTION_HEIGHT))
            .px(px(10.))
            .map(|button| self.setting_field(button))
            .child(icon(image, 15.).text_color(p.muted))
            .child(label)
            .on_click(cx.listener(|app, _, _, cx| {
                if app.storage.busy() || app.profile.using_original() {
                    return;
                }
                match app.profile.library.library_password() {
                    Ok(password) => {
                        copy_password(password.to_string(), cx);
                        app.storage.copied = true;
                        cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(2400))
                                .await;
                            let _ = this.update(cx, |app, cx| {
                                app.storage.copied = false;
                                cx.notify()
                            });
                        })
                        .detach();
                    }
                    Err(error) => app.error = Some(error.to_string()),
                }
                cx.notify()
            }))
    }

    pub fn storage_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let lib = &self.profile.library;
        let original = self.profile.using_original();
        let available = self.storage_available();
        let encrypted = lib.encrypted();
        let recovered = lib.recovered();
        let folder = lib.display_root().to_owned();
        let location = folder.to_string_lossy().to_string();
        let hint = |label| {
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(p.muted)
                .child(label)
        };
        let description = if lib.is_preview() {
            l.t(
                "Исходные файлы доступны только для чтения.",
                "Original files are read-only.",
            )
        } else if encrypted {
            l.t(
                "Аудио и тексты зашифрованы. Открывайте их в Resona.",
                "Audio and text are encrypted. Open them in Resona.",
            )
        } else {
            l.t(
                "Аудио в FLAC и расшифровки в TXT можно открыть вне Resona.",
                "Open FLAC audio and TXT transcripts in other apps.",
            )
        };
        let narrow = self.main_width() < px(486.);
        let open = l.t("Открыть", "Open");
        let manage = !cfg!(feature = "test-channel");
        let change = if manage {
            l.t("Управлять…", "Manage…")
        } else {
            l.t("Изменить…", "Change…")
        };
        let title = if original {
            l.t("Папка основной Resona", "Original Resona folder")
        } else {
            l.t("Папка библиотеки", "Library folder")
        };
        let mut settings = div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .child(
                self.display_group()
                    .flex_row()
                    .gap(px(10.))
                    .when(narrow, |v| v.flex_col())
                    .when(!narrow, |v| v.items_center())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .id("library-path")
                                    .aria_label(location.clone())
                                    .line_height(px(22.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(folder_label(&folder)),
                            )
                            .when_some(
                                self.profile.copy_date(&folder).filter(|_| !manage),
                                |row, date| {
                                    row.child(div().text_size(px(13.)).text_color(p.muted).child(
                                        format!(
                                            "{} · {date}",
                                            l.t("Текущая копия", "Current copy")
                                        ),
                                    ))
                                },
                            )
                            .child(hint(description)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(5.))
                            .child(
                                p.setting_button("open-library-folder", open)
                                    .h(px(ACTION_HEIGHT))
                                    .px(px(10.))
                                    .map(|button| self.setting_field(button))
                                    .child(
                                        icon(include_bytes!("../../art/FolderOpen.svg"), 15.)
                                            .text_color(p.muted),
                                    )
                                    .child(open)
                                    .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                            )
                            .when(!original, |row| {
                                row.child(
                                    p.setting_button("change-library-folder", change)
                                        .h(px(ACTION_HEIGHT))
                                        .px(px(10.))
                                        .map(|button| self.setting_field(button))
                                        .child(change)
                                        .when(!manage && !available, |s| {
                                            s.opacity(0.5).cursor_default().tab_stop(false)
                                        })
                                        .when(manage || available, |s| {
                                            s.on_click(cx.listener(move |app, _, _, cx| {
                                                if manage {
                                                    app.open_library_manager(cx)
                                                } else {
                                                    app.choose_storage_folder(cx)
                                                }
                                            }))
                                        }),
                                )
                            }),
                    ),
            )
            .when_some(self.storage.notice.clone(), |d, message| {
                d.child(
                    div()
                        .id("storage-notice")
                        .role(Role::Status)
                        .text_size(px(13.))
                        .child(message),
                )
            });
        if original {
            return self.settings_section(title, None).child(settings);
        }
        if !manage {
            settings = self.inline_library_history(settings, narrow, available, cx);
        }
        if lib.transcript_error() {
            settings=settings.child(hint(l.t("Часть TXT-файлов не удалось обновить. Проверьте права на папку и файлы с именем transcript.txt. Оригиналы доступны в Resona.","Some TXT copies could not be updated. Check folder permissions and existing transcript.txt files. The originals are available in Resona.")));
        }
        if lib.markdown_error() && !encrypted {
            settings=settings.child(hint(l.t("Изменения сохранены в библиотеке. Не удалось обновить файлы в папке Objects.","Changes were saved in the library. Files in the Objects folder could not be updated.")));
        }
        let status = if recovered && cfg!(target_os = "macos") {
            l.t("Библиотека открыта. Сохраните доступ в Связке ключей, чтобы эта копия открывалась независимо от прежней Resona.", "Library unlocked. Save access in Keychain to open this copy independently of the previous Resona app.")
        } else if recovered {
            l.t("Библиотека открыта с помощью сохранённого пароля. Сохраните его на устройстве для автоматического входа.","You used a saved password. Save it on this device to unlock the library automatically.")
        } else if !encrypted {
            l.t("Записи, настройки и ключи API доступны всем, кто может читать папку библиотеки.","Anyone with access to the library folder can read recordings, settings and API keys.")
        } else if cfg!(target_os = "macos") {
            l.t(
                "Файлы библиотеки зашифрованы. Пароль хранится в Связке ключей macOS.",
                "Library files are encrypted. The password is stored in macOS Keychain.",
            )
        } else {
            l.t(
                "Файлы библиотеки зашифрованы. Пароль защищает ваша учётная запись Windows.",
                "Library files are encrypted. Your Windows account protects the password.",
            )
        };
        let label = l.t("На этом устройстве", "On this device");
        let remember = l.t("Сохранить на устройстве", "Save on device");
        let toggle = if recovered {
            self.setting_field(
                p.setting_button("library-encryption", remember)
                    .h(px(ACTION_HEIGHT))
                    .flex_none()
                    .px(px(10.))
                    .child(remember),
            )
        } else {
            p.switch_face("library-encryption", label, encrypted, available)
        }
        .when(recovered && !available, |s| {
            s.opacity(0.55).cursor_default().tab_stop(false)
        })
        .when(available, |s| {
            s.on_click(cx.listener(move |app, _, _, cx| {
                app.storage.dialog = Some(if recovered {
                    Operation::Remember
                } else if encrypted {
                    Operation::Decrypt
                } else {
                    Operation::Encrypt
                });
                app.storage.error = None;
                cx.notify();
            }))
        });
        let protection = div()
            .flex()
            .flex_col()
            .gap(px(GROUP_GAP))
            .child(
                self.display_group()
                    .flex_row()
                    .gap(px(12.))
                    .when(narrow && recovered, |d| d.flex_col())
                    .when(!narrow || !recovered, |d| d.items_center())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(label))
                            .child(hint(status)),
                    )
                    .child(toggle),
            )
            .when(encrypted, |d| {
                d.child(
                    self.display_group()
                        .flex_row()
                        .gap(px(10.))
                        .when(narrow, |d| d.flex_col())
                        .when(!narrow, |d| d.items_center())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(l.t("Пароль Resona", "Resona password"))
                                .child(hint(backup(l))),
                        )
                        .child(self.storage_copy(cx)),
                )
            });
        settings_stack()
            .child(self.settings_section(title, None).child(settings))
            .child(
                self.settings_section(l.t("Защита библиотеки", "Library protection"), None)
                    .child(protection),
            )
    }

    fn storage_can_apply(&self, cx: &App) -> bool {
        matches!(self.storage.dialog, Some(Operation::Done))
            || (self.storage_available()
                && (self.storage.import_task.is_none()
                    || matches!(self.storage.dialog, Some(Operation::FindImport)))
                && self.storage.password.as_ref().is_none_or(|field| {
                    let value = field.read(cx).value();
                    !value.trim().is_empty() && value.encode_utf16().count() <= 4096
                }))
    }

    pub(super) fn can_complete_import(&self) -> bool {
        self.storage_can_choose_other()
            && self.phase != crate::Phase::Welcome
            && self
                .storage
                .upgrade
                .as_ref()
                .is_some_and(|u| u.can_complete)
    }

    fn storage_can_choose_other(&self) -> bool {
        matches!(self.storage.dialog, Some(Operation::Import(_)))
            && self.storage_available()
            && self.storage.import_task.is_none()
    }

    fn inline_library_history(
        &self,
        mut settings: Div,
        narrow: bool,
        available: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let import = l.t("Импортировать…", "Import…");
        settings = settings.child(
            self.display_group()
                .flex_row()
                .gap(px(10.))
                .when(narrow, |v| v.flex_col())
                .when(!narrow, |v| v.items_center())
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::MEDIUM)
                        .child(l.t("Библиотека Resona 0.2.5", "Resona 0.2.5 library")),
                )
                .child(
                    self.setting_field(
                        p.setting_button("import-library", import)
                            .h(px(ACTION_HEIGHT))
                            .px(px(10.))
                            .child(import),
                    )
                    .flex_none()
                    .when(!available, |b| {
                        b.opacity(0.5).cursor_default().tab_stop(false)
                    })
                    .when(available, |b| {
                        b.on_click(cx.listener(|app, _, _, cx| app.begin_library_import(cx)))
                    }),
                ),
        );
        for (index, previous) in self.profile.library_history().iter().enumerate() {
            let previous = previous.to_owned();
            let change = l.t("Переключить…", "Switch…");
            settings = settings.child(
                self.display_group()
                    .flex_row()
                    .gap(px(10.))
                    .when(narrow, |v| v.flex_col())
                    .when(!narrow, |v| v.items_center())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(
                                if let Some(date) = self.profile.copy_date(&previous) {
                                    format!("{} · {date}", l.t("Копия", "Copy"))
                                } else if index == 0 {
                                    l.t("Предыдущая библиотека", "Previous library").to_owned()
                                } else {
                                    l.t("Ранее открытая библиотека", "Earlier library")
                                        .to_owned()
                                },
                            ))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .text_color(p.muted)
                                    .child(folder_label(&previous)),
                            ),
                    )
                    .child(
                        self.setting_field(
                            p.setting_button(("switch-previous-library", index), change)
                                .h(px(ACTION_HEIGHT))
                                .px(px(10.))
                                .child(change),
                        )
                        .flex_none()
                        .when(!available, |b| {
                            b.opacity(0.5).cursor_default().tab_stop(false)
                        })
                        .when(available, |b| {
                            b.on_click(cx.listener(move |app, _, _, cx| {
                                app.storage.dialog = Some(Operation::Previous(previous.clone()));
                                app.storage.error = None;
                                cx.notify();
                            }))
                        }),
                    ),
            );
        }
        settings
    }

    fn storage_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.storage.busy() {
            cx.stop_propagation();
            return;
        }
        if self.storage.dialog.is_none() && self.library_manager_key(event, win, cx) {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let done = matches!(self.storage.dialog, Some(Operation::Done));
        match key.key.as_str() {
            "escape" => {
                self.storage.dismiss();
            }
            "tab" => {
                let mut stops = Vec::with_capacity(4);
                if let Some(field) = &self.storage.password {
                    stops.push(field.focus_handle(cx));
                }
                if done || matches!(self.storage.dialog, Some(Operation::Decrypt)) {
                    stops.push(self.storage.copy.clone());
                }
                if self.storage_can_choose_other() {
                    stops.push(self.storage.other_folder.clone());
                }
                if self.can_complete_import() {
                    stops.push(self.storage.complete.clone());
                }
                if !done {
                    stops.push(self.storage.cancel.clone());
                }
                if self.storage_can_apply(cx) {
                    stops.push(self.storage.apply.clone());
                }
                let index = stops.iter().position(|f| f.is_focused(win)).unwrap_or(0);
                let step = if key.modifiers.shift {
                    stops.len() - 1
                } else {
                    1
                };
                stops[(index + step) % stops.len()].focus(win, cx);
            }
            "enter" | "space" if self.storage.cancel.is_focused(win) => {
                self.storage.dismiss();
            }
            "enter" | "space"
                if self.storage.other_folder.is_focused(win) && self.storage_can_choose_other() =>
            {
                self.choose_import_folder(cx);
            }
            "enter" | "space"
                if self.storage.complete.is_focused(win) && self.can_complete_import() =>
            {
                self.apply_storage(true, cx);
            }
            "enter" | "space"
                if self.storage.apply.is_focused(win) && self.storage_can_apply(cx) =>
            {
                if done {
                    self.storage.dismiss();
                } else {
                    self.change_storage(cx);
                }
            }
            "pageup" | "pagedown" => {
                let scroll = match (&self.storage.manager, &self.storage.dialog) {
                    (Some(manager), None) => &manager.scroll,
                    _ => &self.storage.scroll,
                };
                let step =
                    scroll.bounds().size.height * if key.key == "pageup" { 0.9 } else { -0.9 };
                scroll.set_offset(point(
                    px(0.),
                    (scroll.offset().y + step).clamp(-scroll.max_offset().y, px(0.)),
                ));
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub fn storage_overlay(&self, size: Size<Pixels>, cx: &Context<Self>) -> Option<Div> {
        let Some(operation) = self.storage.dialog.as_ref() else {
            let manager = self.storage.manager.as_ref()?;
            return Some(self.storage_backdrop(self.library_manager(manager, size, cx), cx));
        };
        let p = self.palette;
        let l = self.lang;
        let done = matches!(operation, Operation::Done);
        let moving = matches!(operation, Operation::Move { .. });
        let busy = self.storage.busy();
        let (heading_text, action) = match operation {
            Operation::Encrypt => (
                l.t("Зашифровать библиотеку?", "Encrypt library?"),
                l.t("Зашифровать", "Encrypt"),
            ),
            Operation::Decrypt => (
                l.t("Отключить шифрование?", "Disable encryption?"),
                l.t("Отключить", "Disable"),
            ),
            Operation::Remember => (
                l.t(
                    "Сохранить пароль на устройстве?",
                    "Save password on this device?",
                ),
                l.t("Сохранить на устройстве", "Save on device"),
            ),
            Operation::Done => (
                l.t("Библиотека зашифрована", "Library encrypted"),
                l.t("Готово", "Done"),
            ),
            Operation::Move { .. } => (
                l.t("Перенести библиотеку?", "Move library?"),
                l.t("Перенести", "Move"),
            ),
            Operation::FindImport | Operation::ChooseImport => (
                l.t("Импорт библиотеки", "Import library"),
                l.t("Выбрать папку…", "Choose folder…"),
            ),
            Operation::Import(_) if self.storage.upgrade.is_some() => (
                l.t(
                    "Перенос из прежней Resona",
                    "Move from the previous Resona app",
                ),
                l.t("Создать копию", "Create copy"),
            ),
            Operation::Import(_) => (
                l.t("Импортировать библиотеку?", "Import library?"),
                l.t("Импортировать", "Import"),
            ),
            Operation::Previous(_) => (
                l.t("Переключить библиотеку?", "Switch libraries?"),
                l.t("Переключить", "Switch"),
            ),
        };
        let mut dialog = self.storage_dialog(heading_text, size, 510., cx);
        let mut body = div().flex().flex_col().flex_none().w_full().gap(px(10.));
        let folder = |label: &'static str, path: &Path| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.)).text_color(p.muted).child(label))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(folder_label(path)),
                )
        };
        match operation {
            Operation::Encrypt => {
                body = body.child(l.t(
                    "Записи, расшифровки и объекты больше нельзя будет открывать как обычные файлы вне Resona. Приложение также зашифрует настройки. После включения сохраните пароль Resona.",
                    "You will no longer be able to open recordings, transcripts or objects as ordinary files outside Resona. Settings will also be encrypted. Save the Resona password after enabling encryption.",
                ));
            }
            Operation::Decrypt => {
                body = body.child(l.t(
                    "Сначала сохраните пароль. Resona расшифрует файлы и удалит локальный ключ. Пароль подключённого зашифрованного архива сохранится. Записи, токены и ключи API будут доступны всем, кто может читать папку.",
                    "Save the password first. Resona will decrypt the files and remove the local key. A connected encrypted archive keeps its password. Anyone who can read the folder can access recordings, tokens and API keys.",
                ));
            }
            Operation::Remember | Operation::FindImport | Operation::ChooseImport => {}
            Operation::Done => {
                body = body.child(backup(l)).child(l.t(
                    "Resona очистит буфер обмена через минуту, если его содержимое не изменится.",
                    "Resona will clear the clipboard after one minute if it hasn’t changed.",
                ));
            }
            Operation::Move { destination, .. } => {
                body = body
                    .child(folder(l.t("Новая папка", "New folder"), destination))
                    .child(l.t(
                        "Resona перенесёт записи, тексты и настройки вместе с ключами. Шифрование не изменится. Остальные файлы останутся на месте.",
                        "Resona will move recordings, text, settings and keys. Encryption stays the same. Other files stay where they are.",
                    ));
                if !self.profile.library.encrypted() {
                    body = body.child(l.t(
                        "Если папка синхронизируется с облаком, туда попадут и незашифрованные данные.",
                        "If this folder syncs to the cloud, your unencrypted data will sync too.",
                    ));
                }
            }
            Operation::Import(source) => {
                if self.storage.upgrade.is_some() {
                    if cfg!(target_os = "macos")
                        && self
                            .storage
                            .upgrade
                            .as_ref()
                            .is_some_and(|u| u.can_complete)
                    {
                        body = body.child(l.t(
                            "Вы уже работаете с импортированной копией. Чтобы сохранить новые записи и текущее подключение к архиву, выберите «Только настройки и модели».",
                            "You’re already using an imported copy. Choose “Settings and models only” to keep your new recordings and current archive connection.",
                        )).child(l.t(
                            "«Создать копию» заново перенесёт библиотеку из прежней Resona и переключит вас на неё. Добавленные позже записи останутся в текущей папке.",
                            "“Create copy” imports the previous Resona library again and switches to it. Recordings added later stay in your current folder.",
                        ));
                    } else {
                        body = body.child(l.t(
                        "Закройте прежнюю Resona. Вместе с записями перенесём настройки, скачанные модели, ключи ИИ и токен синхронизации. После перезапуска откроется копия. Если автосинхронизация была включена, она возобновится.",
                        "Quit the previous Resona app. Your copy will include recordings, settings, downloaded models, AI keys and the sync token. It opens after restart. Automatic sync resumes if previously enabled.",
                    ));
                        if self.can_complete_import() {
                            body = body.child(l.t(
                            "Уже перенесли записи? Выберите «Только настройки и модели», чтобы сохранить новые записи и текущее подключение.",
                            "Already imported? Choose “Settings and models only” to keep your new recordings and current connection.",
                        ));
                        }
                    }
                } else {
                    body = body.child(l.t(
                        "Закройте прежнюю Resona. После перезапуска откроется копия с вашими настройками. При импорте из отдельной папки ключи и токены нужно ввести заново, синхронизацию и расписания — включить.",
                        "Quit the previous app. After restarting, Resona opens a copy with your preferences. For a standalone folder, re-enter your keys and tokens, then enable sync and schedules.",
                    ));
                }
                if self.storage.upgrade.as_ref().is_some_and(|u| u.use_device) {
                    body = body.child(if cfg!(target_os = "macos") {
                        l.t(
                            "Библиотека зашифрована. При импорте разрешите Resona доступ к Связке ключей. Копия останется зашифрованной и будет открываться на этом Mac без ввода пароля.",
                            "This library is encrypted. Allow Keychain access when importing. The copy stays encrypted and opens on this Mac without asking for your password.",
                        )
                    } else {
                        l.t(
                            "Библиотека зашифрована. Resona откроет её с помощью вашей учётной записи Windows и сохранит защиту копии. Вводить пароль на этом компьютере не придётся.",
                            "Resona will use your Windows account to unlock the library. The copy stays encrypted and opens on this computer without asking for your password.",
                        )
                    });
                }
                body = body.child(folder(l.t("Откуда копируем", "Copy from"), source.root()));
                if source.protected() {
                    body = body.child(l.t(
                        "Для переноса на другое устройство сохраните пароль в менеджере паролей. Его можно скопировать в разделе «Настройки → Данные».",
                        "Save the library password in a password manager for use on another device. You can copy it in Settings → Data.",
                    ));
                }
            }
            Operation::Previous(path) => {
                body = body
                    .child(if self.storage.manager.is_some() {
                        l.t(
                            "После перезапуска Resona откроет выбранную библиотеку с её настройками. Если для неё включена автосинхронизация, обмен с архивом возобновится.",
                            "After restarting, Resona will open the selected library with its own settings. If automatic sync is on for that library, it will resume.",
                        )
                    } else {
                        l.t(
                            "После перезапуска Resona откроет выбранную библиотеку.",
                            "Resona will open the selected library after restarting.",
                        )
                    })
                    .child(folder(
                        l.t("Библиотека для открытия", "Library to open"),
                        path,
                    ));
            }
        }
        if matches!(operation, Operation::Import(_) | Operation::Previous(_)) {
            body = body
                .child(folder(
                    l.t("Текущая библиотека", "Current library"),
                    self.profile.library.root(),
                ))
                .child(div().text_color(p.muted).child(l.t(
                    "Текущая библиотека останется на месте. Вернуться к ней можно из настроек.",
                    "Your current library stays where it is. You can return to it from Settings.",
                )));
        }
        if matches!(operation, Operation::Encrypt | Operation::Remember) {
            body = body.child(if cfg!(target_os = "macos") {
                l.t(
                    "macOS может запросить доступ к Связке ключей. Пароль учётной записи видит только macOS.",
                    "macOS may request Keychain access. Only macOS sees your account password.",
                )
            } else {
                l.t(
                    "Windows защитит пароль с помощью вашей учётной записи.",
                    "Windows will protect the password with your user account.",
                )
            });
        }
        if matches!(operation, Operation::Encrypt | Operation::Decrypt) {
            body = body.child(l.t(
                "На время преобразования понадобится место ещё для одной копии библиотеки.",
                "Conversion temporarily needs space for a second copy of the library.",
            ));
        }
        if !matches!(operation, Operation::FindImport | Operation::ChooseImport) {
            dialog = dialog.child(
                div()
                    .relative()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .mr(px(-14.))
                    .child(
                        div()
                            .id("storage-scroll")
                            .track_scroll(&self.storage.scroll)
                            .min_h_0()
                            .pr(px(14.))
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(
                        self.storage
                            .scrollbar
                            .for_content(&self.storage.scroll, p.ink),
                    ),
            );
        }
        if matches!(operation, Operation::FindImport) {
            dialog = dialog.child(
                div()
                    .id("finding-library")
                    .flex_none()
                    .role(Role::Status)
                    .child(l.t(
                        "Ищем прежнюю библиотеку Resona…",
                        "Looking for your previous Resona library…",
                    )),
            );
        }
        if matches!(operation, Operation::ChooseImport) && self.storage.error.is_none() {
            dialog = dialog.child(div().flex_none().text_color(p.muted).child(l.t(
                "Выберите папку библиотеки или профиля Resona.",
                "Choose your Resona library or profile folder.",
            )));
        }
        if let Some(field) = self.storage.password.as_ref() {
            dialog = dialog.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(l.t("Пароль исходной библиотеки", "Original library password")),
                    )
                    .child(
                        div()
                            .h(px(ACTION_HEIGHT))
                            .w_full()
                            .px(px(10.))
                            .py(px(6.))
                            .bg(p.panel)
                            .rounded(px(9.))
                            .relative()
                            .when(busy, |el| el.opacity(0.55))
                            .child(field.clone())
                            .when(busy, |el| el.child(div().absolute().inset_0().occlude())),
                    )
                    .when(!busy && self.storage.error.is_none(), |el| {
                        el.child(div().text_size(px(13.)).text_color(p.muted).child(l.t(
                            "При первом открытии копии понадобится тот же пароль.",
                            "Use the same password when you first open the copy.",
                        )))
                    }),
            );
        }
        if let Some(error) = self.storage.error.as_ref() {
            dialog = dialog.child(
                div()
                    .id("storage-error")
                    .flex_none()
                    .role(Role::Alert)
                    .text_color(rgb(if p.ink.l > 0.5 { 0xff767e } else { 0xce3844 }))
                    .child(error.clone()),
            );
        }
        if busy {
            dialog = dialog.child(
                div()
                    .id("storage-progress")
                    .flex_none()
                    .role(Role::Status)
                    .child(if self.storage.upgrade.is_some() {
                        l.t(
                            "Проверяем модели и переносим данные…",
                            "Checking models and transferring data…",
                        )
                    } else if matches!(operation, Operation::Import(_)) {
                        l.t("Копируем библиотеку…", "Copying library…")
                    } else if moving {
                        l.t("Переносим…", "Moving…")
                    } else {
                        l.t("Обновляем библиотеку…", "Updating library…")
                    }),
            );
        }
        let available = self.storage_can_apply(cx);
        let can_choose_other = self.storage_can_choose_other();
        let other_folder = l.t("Другая папка…", "Another folder…");
        let cancel = l.t("Отмена", "Cancel");
        let controls = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .flex_none()
            .gap(px(8.))
            .when(
                !busy && (done || matches!(operation, Operation::Decrypt)),
                |s| s.child(self.storage_copy(cx).track_focus(&self.storage.copy)),
            )
            .when(can_choose_other, |s| {
                s.child(
                    p.button("storage-other-folder", other_folder)
                        .track_focus(&self.storage.other_folder)
                        .mr_auto()
                        .h(px(ACTION_HEIGHT))
                        .px(px(12.))
                        .child(other_folder)
                        .tooltip(crate::appearance::hint(
                            l.t(
                                "Выбрать другой источник для импорта.",
                                "Choose a different source folder to import.",
                            ),
                            p,
                        ))
                        .on_click(cx.listener(|app, _, _, cx| app.choose_import_folder(cx))),
                )
            })
            .when(self.can_complete_import(), |s| {
                let label = l.t("Только настройки и модели", "Settings and models only");
                s.child(
                    p.secondary_button("complete-import", label)
                        .track_focus(&self.storage.complete)
                        .h(px(ACTION_HEIGHT))
                        .px(px(12.))
                        .child(label)
                        .on_click(cx.listener(|app, _, _, cx| app.apply_storage(true, cx))),
                )
            })
            .when(!done && !busy, |s| {
                s.child(
                    p.button("storage-cancel", cancel)
                        .track_focus(&self.storage.cancel)
                        .h(px(ACTION_HEIGHT))
                        .px(px(12.))
                        .child(cancel)
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.storage.dismiss();
                            cx.notify()
                        })),
                )
            })
            .when(!busy, |row| {
                row.child(
                    p.action_fill(
                        p.control("storage-apply", action)
                            .track_focus(&self.storage.apply),
                        available,
                        matches!(operation, Operation::Decrypt),
                    )
                    .h(px(ACTION_HEIGHT))
                    .px(px(12.))
                    .child(action)
                    .when(available, |s| {
                        s.on_click(cx.listener(move |app, _, _, cx| {
                            if done {
                                app.storage.dismiss();
                                cx.notify();
                            } else {
                                app.change_storage(cx)
                            }
                        }))
                    }),
                )
            });
        Some(self.storage_backdrop(dialog.child(controls), cx))
    }

    pub(super) fn storage_dialog(
        &self,
        heading_text: &'static str,
        size: Size<Pixels>,
        width: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        div()
            .id("storage-dialog")
            .role(Role::Dialog)
            .aria_label(heading_text)
            .w(px(width).min(size.width - px(36.)))
            .max_h(size.height - px(36.))
            .track_focus(&self.storage.root)
            .tab_group()
            .tab_stop(false)
            .capture_key_down(cx.listener(Self::storage_key))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .rounded(px(18.))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                div()
                    .flex_none()
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading_text),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn storage_backdrop(&self, dialog: Stateful<Div>, cx: &Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(self.palette.scrim())
            .map(crate::motion::shade)
            .flex()
            .items_center()
            .justify_center()
            .p(px(18.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    app.storage.dismiss();
                    cx.stop_propagation();
                    cx.notify()
                }),
            )
            .child(self.palette.enter("storage-dialog", dialog, 200))
    }
}

pub(super) fn folder_label(path: &Path) -> String {
    let path = path.to_string_lossy();
    let path = if let Some(path) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{path}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
    };
    // Break long unspaced folder names without splitting combined characters.
    // Only the rendered label contains break opportunities.
    use unicode_segmentation::UnicodeSegmentation;
    let mut label = String::with_capacity(path.len());
    let mut run = 0;
    for cluster in path.graphemes(true) {
        label.push_str(cluster);
        run += 1;
        if matches!(cluster, "\\" | "/") || run == 18 {
            label.push('\u{200b}');
            run = 0;
        } else if cluster == " " {
            run = 0;
        }
    }
    label
}
