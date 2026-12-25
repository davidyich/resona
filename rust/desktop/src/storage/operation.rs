use super::*;
use crate::editor::EditorEvent;
use resona_library::library_destination;

impl Operation {
    pub(super) fn target(selected: PathBuf, profile: &Path, lib: &Library) -> Result<Self> {
        let app_dir = std::env::current_exe()?
            .parent()
            .ok_or(Error::Inconsistent)?
            .to_path_buf();
        let destination = library_destination(&selected, lib.root(), profile, &app_dir)?;
        Ok(Self::Move {
            selected,
            destination,
            app_dir,
        })
    }
    fn apply(&self, lib: &mut Library, profile: &Path, draft: Option<&str>) -> Result<bool> {
        match self {
            Self::Import(_) => return Err(Error::Changed), // handled with the setup draft below
            Self::Previous(path) => lib.activate_previous_library(profile, path)?,
            Self::Move {
                selected,
                destination,
                app_dir,
            } => {
                if library_destination(selected, lib.root(), profile, app_dir)? != *destination {
                    return Err(Error::Changed);
                }
                return lib.relocate(profile, selected, app_dir);
            }
            Self::Encrypt => {
                if lib.encrypted() {
                    return Err(Error::Changed);
                }
                #[cfg(windows)]
                lib.enable_encryption(
                    &resona_library::WindowsKeychain::for_profile(profile)?,
                    draft,
                )?;
                #[cfg(target_os = "macos")]
                lib.enable_encryption(
                    &resona_library::MacKeychain::for_profile(profile, crate::profile::PRODUCT)?,
                    draft,
                )?;
                #[cfg(not(any(windows, target_os = "macos")))]
                return Err(Error::Locked);
            }
            Self::Remember => {
                if !lib.recovered() {
                    return Err(Error::Changed);
                }
                #[cfg(windows)]
                resona_library::WindowsKeychain::remember_unlocked(profile, lib)?;
                #[cfg(target_os = "macos")]
                resona_library::MacKeychain::remember_unlocked(
                    profile,
                    crate::profile::PRODUCT,
                    lib,
                )?;
                #[cfg(not(any(windows, target_os = "macos")))]
                return Err(Error::Locked);
            }
            Self::Decrypt => {
                if !lib.encrypted() || lib.recovered() {
                    return Err(Error::Changed);
                }
                lib.disable_encryption()?;
            }
            Self::Done | Self::FindImport | Self::ChooseImport => return Err(Error::Changed),
        }
        Ok(true)
    }
}

fn explain_import(error: Error, l: Language) -> String {
    match error {
        Error::ImportDestination => l.t(
            "Не удалось создать папку в «Документах». Проверьте доступ и свободное место, затем повторите импорт.",
            "Couldn’t create a folder in Documents. Check permissions and free space, then retry the import.",
        ),
        Error::ModelImport => l.t(
            "Не удалось перенести модели. Проверьте свободное место и доступ к папкам моделей. Исходная библиотека не изменилась.",
            "Couldn’t transfer speech models. Check free space and access to both model folders. The original library is unchanged.",
        ),
        Error::UnrelatedImport => l.t(
            "Не удалось подтвердить, что текущая копия сделана из этой библиотеки. Выберите исходную папку или импортируйте библиотеку целиком.",
            "Couldn’t match this copy to the original library. Select the original folder or import a new copy.",
        ),
        Error::Authentication | Error::Locked => l.t(
            "Пароль не подходит. Введите его ещё раз.",
            "That password didn’t work. Try again.",
        ),
        Error::Changed => l.t(
            "Исходная библиотека изменилась. Закройте прежнюю Resona и выберите папку заново.",
            "The source library changed. Quit the previous Resona app and select its folder again.",
        ),
        Error::LegacyImport => l.t(
            "Откройте библиотеку в Resona 0.2.5, чтобы обновить её формат. Затем закройте приложение и повторите импорт.",
            "Open the library in Resona 0.2.5 to update its format. Then quit the app and import again.",
        ),
        Error::Inconsistent | Error::InvalidEntry | Error::Json(_) => l.t(
            "Не удалось проверить файлы библиотеки. Убедитесь, что она открывается в прежней Resona.",
            "Some library files could not be verified. Check that the library opens in the previous Resona app.",
        ),
        _ => l.t(
            "Не удалось скопировать библиотеку. Проверьте права на папки и свободное место.",
            "Could not copy the library. Check folder permissions and available space.",
        ),
    }
    .into()
}

fn explain(error: Error, l: Language) -> String {
    match error {
        Error::InUse => l.t(
            "Библиотека уже открыта для записи в другом профиле.",
            "The library is already open for writing in another profile.",
        ),
        Error::Changed => l.t(
            "Библиотека или папка назначения изменилась. Выберите папку ещё раз.",
            "The library or destination changed. Select the folder again.",
        ),
        Error::Locked | Error::Authentication => l.t(
            "Не удалось сохранить пароль в системе. Проверьте доступ и повторите попытку.",
            "Could not save your password on this device. Check access and try again.",
        ),
        Error::Inconsistent => l.t(
            "Выберите пустую папку вне библиотеки, профиля и приложения.",
            "Choose an empty folder outside the library, user profile and application.",
        ),
        _ => l.t(
            "Не удалось обновить библиотеку. Проверьте права на папку и свободное место.",
            "Could not update the library. Check folder permissions and available space.",
        ),
    }
    .into()
}

impl Resona {
    pub(super) fn storage_available(&self) -> bool {
        self.profile.library.is_writable()
            && !self.profile.using_original()
            && !self.storage.busy()
            && !self.archive.busy()
            && !self.busy()
            && !self.schedule.busy()
            && !self.analysis_busy()
            && !self.calendar.summary_busy()
            && !self.chat.busy()
            && self.models.progress().is_none()
            && self.asr.is_none()
    }
    pub(crate) fn begin_library_import(&mut self, cx: &mut Context<Self>) {
        if !self.storage_available() || self.storage.dialog.is_some() {
            return;
        }
        let Some(electron) = crate::profile::electron_import_profile(self.profile.explicit_profile)
        else {
            self.present_storage(Operation::ChooseImport, cx);
            cx.notify();
            return;
        };
        let profile = self.profile.path().to_owned();
        let current = self.profile.library.root().to_owned();
        self.present_storage(Operation::FindImport, cx);
        let task = cx.background_spawn(async move {
            source::find_for_import(&electron, &profile, &current, dirs::document_dir).map(
                |found| {
                    found.map(|source| {
                        let device = source::upgrade(&source, Some(electron), &profile);
                        (source, device)
                    })
                },
            )
        });
        self.storage.import_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                app.storage.import_task = None;
                if !matches!(app.storage.dialog, Some(Operation::FindImport)) {
                    return;
                }
                match result {
                    Ok(Some((source, device))) if app.storage_available() => {
                        app.present_storage_with_device(Operation::Import(source), device, cx);
                    }
                    result => {
                        app.present_storage(Operation::ChooseImport, cx);
                        app.storage.error = result.err().map(|error| match error {
                            Error::Changed => app.lang.t(
                                "Папка из настроек прежней Resona недоступна. Подключите диск или выберите другую папку.",
                                "The folder saved by the previous Resona app is unavailable. Reconnect the drive or choose another folder.",
                            ).into(),
                            _ => explain_import(error, app.lang),
                        });
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn choose_import_folder(&mut self, cx: &mut Context<Self>) {
        if !self.storage_available()
            || (self.storage.import_task.is_some()
                && !matches!(self.storage.dialog, Some(Operation::FindImport)))
        {
            return;
        }
        if matches!(self.storage.dialog, Some(Operation::FindImport)) {
            self.present_storage(Operation::ChooseImport, cx);
        }
        let profile = self.profile.path().to_owned();
        let current = self.profile.library.root().to_owned();
        let electron = crate::profile::electron_import_profile(self.profile.explicit_profile);
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.lang
                    .t(
                        "Выбрать библиотеку Resona",
                        "Choose a Resona library",
                    )
                    .into(),
            ),
        });
        self.storage.import_task = Some(cx.spawn(async move |this, cx| {
            let result = match response.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(folder) => {
                        let source = cx
                            .background_executor()
                            .spawn(async move {
                                let source = source::selected(&folder, &profile, &current)?;
                                let device = source::upgrade(&source, electron, &profile);
                                Ok((source, device))
                            })
                            .await;
                        Some(source)
                    }
                    None => None,
                },
                Ok(Err(error)) => Some(Err(Error::Io(std::io::Error::other(error)))),
                _ => None,
            };
            let _ = this.update(cx, |app, cx| {
                app.storage.import_task = None;
                if app.storage_available()
                    && let Some(result) = result
                {
                    match result {
                        Ok((source, device)) => app.present_storage_with_device(Operation::Import(source), device, cx),
                        Err(error) => {
                            app.present_storage(Operation::ChooseImport, cx);
                            app.storage.error = Some(match error {
                                Error::Inconsistent => app.lang.t(
                                    "Выберите папку библиотеки или профиля Resona.",
                                    "Select your Resona library or profile folder.",
                                ).into(),
                                _ => explain_import(error, app.lang),
                            });
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn choose_storage_folder(&mut self, cx: &mut Context<Self>) {
        if !self.storage_available() {
            return;
        }
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.lang.t("Выбрать папку", "Choose folder").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = response.await else {
                return Ok::<_, anyhow::Error>(());
            };
            this.update(cx, |app, cx| {
                if !app.storage_available() {
                    return;
                }
                let selected = match result {
                    Ok(Some(paths)) => paths.into_iter().next(),
                    Ok(None) => return,
                    Err(error) => {
                        app.error = Some(error.to_string());
                        cx.notify();
                        return;
                    }
                };
                if let Some(selected) = selected {
                    let operation =
                        Operation::target(selected, app.profile.path(), &app.profile.library);
                    match operation {
                        Ok(op) => app.present_storage(op, cx),
                        Err(error) => app.error = Some(explain(error, app.lang)),
                    }
                    cx.notify()
                }
            })
        })
        .detach_and_log_err(cx)
    }
    pub(super) fn present_storage(&mut self, op: Operation, cx: &mut Context<Self>) {
        self.present_storage_with_device(op, None, cx)
    }

    pub(super) fn present_storage_with_device(
        &mut self,
        op: Operation,
        device: Option<source::Upgrade>,
        cx: &mut Context<Self>,
    ) {
        self.storage.upgrade = device;
        self.storage.import_task = None;
        self.storage.error = None;
        self.storage.refocus = true;
        self.storage.password = match &op {
            Operation::Import(source)
                if source.protected()
                    && !self.storage.upgrade.as_ref().is_some_and(|u| u.use_device) =>
            {
                let name = self.lang.t(
                    "Пароль библиотеки",
                    "Library password",
                );
                let field = cx.new(|cx| {
                    Editor::new(String::new(), name.into(), false, cx)
                        .label(name)
                        .sensitive()
                });
                cx.subscribe(&field, |app, _, event, cx| {
                    if app.storage.busy() {
                        return;
                    }
                    match event {
                        EditorEvent::Change => {
                            app.storage.error = app
                                .storage
                                .password
                                .as_ref()
                                .filter(|field| {
                                    field.read(cx).value().encode_utf16().count() > 4096
                                })
                                .map(|_| {
                                    app.lang
                                        .t(
                                            "Пароль длиннее 4096 символов.",
                                            "Password exceeds 4096 characters.",
                                        )
                                        .into()
                                });
                        }
                        EditorEvent::Submit => app.change_storage(cx),
                        EditorEvent::Escape => {
                            app.storage.dismiss();
                        }
                    }
                    cx.notify();
                })
                .detach();
                Some(field)
            }
            _ => None,
        };
        self.storage.dialog = Some(op);
    }

    pub(super) fn change_storage(&mut self, cx: &mut Context<Self>) {
        self.apply_storage(false, cx)
    }

    pub(super) fn apply_storage(&mut self, complete: bool, cx: &mut Context<Self>) {
        let Some(op) = self.storage.dialog.clone() else {
            return;
        };
        if matches!(op, Operation::FindImport | Operation::ChooseImport) {
            self.choose_import_folder(cx);
            return;
        }
        if self.storage.import_task.is_some() {
            return;
        }
        if !self.storage_available() || !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        if complete && !self.can_complete_import() {
            return;
        }
        let draft = match &self.storage.password {
            _ if complete => None,
            Some(field) => {
                let value = field.read(cx).value();
                if value.trim().is_empty() || value.encode_utf16().count() > 4096 {
                    return;
                }
                Some(value.to_owned())
            }
            None if matches!(op, Operation::Import(_)) => None,
            None => self.archive.draft_password().map(str::to_owned),
        };
        // A failed password or copy must leave first launch available. Stage
        // defaults for the destination without writing the current settings.
        let setup = if matches!(op, Operation::Import(_))
            && self.storage.welcome_import
            && self.phase == crate::Phase::Welcome
        {
            match self.profile.prepare_import(self.lang) {
                Ok(setup) => Some(setup),
                Err(error) => {
                    self.storage.error = Some(error.to_string());
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        #[cfg(all(windows, feature = "installed", not(feature = "test-channel")))]
        let op = match op {
            Operation::Import(source) if !complete && !self.profile.explicit_profile => {
                let Some(documents) = dirs::document_dir() else {
                    self.storage.error = Some(self.lang.t(
                        "Папка «Документы» недоступна. Проверьте подключение к диску и повторите импорт.",
                        "Documents is unavailable. Reconnect the drive and retry the import.",
                    ).into());
                    cx.notify();
                    return;
                };
                Operation::Import(source.into_documents(documents))
            }
            other => other,
        };
        let mut writer = match self.profile.library.take_writer() {
            Ok(writer) => writer,
            Err(error) => {
                self.storage.error = Some(explain(error, self.lang));
                cx.notify();
                return;
            }
        };
        let profile = self.profile.path().to_owned();
        self.storage.active = true;
        self.storage.error = None;
        self.storage.notice = None;
        self.transport = None;
        let device = self.storage.upgrade.clone();
        let task = cx.background_spawn(async move {
            let result = match (&op, device) {
                (Operation::Import(source), device) => {
                    let imported = if let Some(upgrade) = device {
                        source::import_local(
                            &mut writer,
                            &profile,
                            source,
                            &upgrade,
                            setup.as_ref().map(|(defaults, _)| defaults),
                            draft.as_deref(),
                            complete,
                        )
                    } else if let Some((defaults, _)) = &setup {
                        writer.import_at_setup(&profile, source, draft.as_deref(), defaults)
                    } else {
                        writer.import_library_copy(&profile, source, draft.as_deref())
                    };
                    imported.map(|()| {
                        if let Some((_, marker)) = setup {
                            // The pointer is committed. If the optional installation
                            // marker cannot be installed, setup will resume on the copy.
                            let _ = marker.persist(profile.join("installation.json"));
                        }
                        true
                    })
                }
                _ => op.apply(&mut writer, &profile, draft.as_deref()),
            };
            (writer, op, result)
        });
        cx.spawn(async move |this, cx| {
            let (writer, op, result) = task.await;
            this.update(cx, |app, cx| {
                app.profile.library = writer;
                app.storage.active = false;
                let l = app.lang;
                match result {
                    Err(Error::Authentication | Error::Locked) if !complete && app.storage.upgrade.as_ref().is_some_and(|u| u.use_device) => {
                        let mut upgrade = app.storage.upgrade.take();
                        if let Some(u) = &mut upgrade { u.use_device = false; }
                        app.present_storage_with_device(op, upgrade, cx);
                        app.storage.error = Some(l.t(
                            "Нет доступа к сохранённому ключу. Введите пароль библиотеки или скопируйте его в настройках прежней Resona.",
                            "Couldn’t access the saved key. Enter your library password or copy it from Settings in the previous Resona app.",
                        ).into());
                    }
                    Err(error) => {
                        if matches!(op, Operation::Import(_)) &&
                            matches!(error, Error::Authentication | Error::Locked) &&
                            let Some(field) = app.storage.password.as_ref() {
                            field.update(cx, |editor, cx| editor.set_value(String::new(), cx));
                        }
                        if matches!(op, Operation::Import(_)) &&
                            matches!(error, Error::Changed | Error::LegacyImport) {
                            app.present_storage(Operation::ChooseImport, cx);
                        }
                        app.storage.error = Some(match op {
                            Operation::Import(_) => explain_import(error, l),
                            Operation::Previous(_) => l.t(
                                "Не удалось открыть предыдущую папку. Проверьте, что она доступна.",
                                "Could not open the previous folder. Check that it is available.",
                            ).into(),
                            _ => explain(error, l),
                        });
                    }
                    Ok(cleaned) => {
                        if matches!(op, Operation::Import(_) | Operation::Previous(_)) {
                            app.profile.suspend_cli();
                            app.storage.dismiss();
                            crate::erase::request_relaunch();
                            cx.quit();
                            return;
                        }
                        if matches!(op, Operation::Move { .. }) {
                            app.storage.manager = None;
                            app.chat.drafts.moved(app.profile.library.root());
                            let message = if cleaned {
                                l.t("Библиотека перенесена", "Library moved")
                            } else {
                                l.t(
                                    "Библиотека перенесена. В прежней папке остались копии некоторых файлов.",
                                    "Library moved. Copies of some files remain in the original folder.",
                                )
                            };
                            app.storage.notice = Some(message.into());
                        } else {
                            app.archive.clear_password();
                        }
                        app.storage.dialog = matches!(op, Operation::Encrypt).then_some(Operation::Done);
                    }
                }
                app.refresh_transport(cx);
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
        cx.notify();
    }
}
