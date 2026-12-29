use super::{
    Action, Issue, Offer, Platform,
    release::{self, REPO, TEST},
};
use crate::{
    Resona, markdown,
    profile::{PRODUCT, VERSION},
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use std::sync::atomic::Ordering;

const INSTALLED: &str = include_str!(concat!(env!("OUT_DIR"), "/release.md"));

fn problem(issue: Issue, l: Language) -> &'static str {
    match issue {
        Issue::Access => l.t(
            "Выпуски GitHub сейчас недоступны. Повторите позже или откройте страницу выпусков.",
            "GitHub releases are unavailable. Try again later or open the releases page.",
        ),
        Issue::Network => l.t(
            "Не удалось связаться с GitHub. Проверьте подключение.",
            "Could not reach GitHub. Check your connection.",
        ),
        Issue::Package => l.t(
            "В выпуске нет подходящего пакета с контрольной суммой.",
            "No compatible package with a checksum in this release.",
        ),
        Issue::Checksum => l.t(
            "Файл не прошёл проверку. Скачайте его заново.",
            "File verification failed. Download the package again.",
        ),
        Issue::Disk => l.t(
            "Не удалось сохранить файл. Проверьте свободное место на диске.",
            "Could not save the file. Check the available disk space.",
        ),
        #[cfg(windows)]
        Issue::InstallerCancelled => l.t(
            "Запуск отменён. Установщик сохранён, его можно запустить снова.",
            "Launch cancelled. The installer is saved and ready to run again.",
        ),
        #[cfg(windows)]
        Issue::InstallerFailed => l.t(
            "Windows не запустила установщик. Откройте папку с файлом или повторите попытку.",
            "Windows couldn’t start the installer. Show the file in Explorer or try again.",
        ),
        Issue::Cancelled => "",
    }
}
fn instruction(platform: Platform, l: Language) -> &'static str {
    #[cfg(feature = "test-channel")]
    match platform {
        Platform::Dmg => l.t(
            "Откройте образ и перетащите Resona Test GPUI в «Программы». Замените только предыдущую копию Resona Test GPUI.",
            "Open the disk image and drag Resona Test GPUI into Applications. Replace only the previous copy of Resona Test GPUI.",
        ),
        Platform::Exe => l.t(
            "Windows может запросить подтверждение. После запуска установщика Resona Test GPUI закроется и откроется снова, когда обновление завершится.",
            "Windows may ask for confirmation. Resona Test GPUI will quit once the installer starts and reopen after the update.",
        ),
        Platform::Zip => l.t(
            "Распакуйте архив в новую папку. Закройте Resona Test GPUI и запустите новую копию resona.exe.",
            "Extract the ZIP to a new folder. Quit Resona Test GPUI and run the new copy of resona.exe.",
        ),
    }
    #[cfg(not(feature="test-channel"))]
    match platform{
        Platform::Dmg=>l.t("При открытии образа Resona закроется. Перетащите приложение по стрелке в «Программы», подтвердите замену и откройте Resona оттуда.","Resona will quit when the disk image opens. Drag the app along the arrow to Applications, confirm replacement and reopen Resona from there."),
        Platform::Exe=>l.t("Windows может запросить подтверждение. Resona закроется и снова откроется после обновления.","Windows may ask for confirmation. Resona will quit and reopen after the update."),
        Platform::Zip=>l.t("Распакуйте архив в новую папку. Закройте Resona и запустите новую копию resona.exe.","Extract the archive to a new folder. Quit Resona and run the new copy of resona.exe."),
    }
}

impl Resona {
    fn releases_button(&self, version: Option<String>, cx: &Context<Self>) -> Stateful<Div> {
        let target = match version {
            Some(v) => format!(
                "https://github.com/{REPO}/releases/tag/{}{v}",
                release::TAG_PREFIX
            ),
            None => format!("https://github.com/{REPO}/releases"),
        };
        self.palette
            .button("release-page", "GitHub")
            .h(px(34.))
            .px(px(6.))
            .child(icon(include_bytes!("../help/GitHub.svg"), 16.))
            .child("GitHub")
            .on_click(cx.listener(move |app, _, _, cx| app.open_support_link(target.clone(), cx)))
    }

    fn release_text(&self, text: &str) -> Div {
        let p = self.palette;
        div().child(markdown::release(text, p, release::safe_link).min_h(px(52.)))
    }

    fn notes_height(&self) -> Pixels {
        (self.profile.size.height * 0.30).clamp(px(116.), px(164.))
    }

    pub(crate) fn whats_new(&self, cx: &Context<Self>) -> Div {
        let text = release::notes(INSTALLED, self.lang);
        let close = self.lang.t("Закрыть", "Close");
        let p = self.palette;
        let viewport = self
            .release_text(&text)
            .id("release-notes")
            .role(Role::Region)
            .aria_label(self.lang.t("Что нового", "What’s new"))
            .track_focus(&self.support.notes)
            .tab_index(0)
            .rounded(px(12.))
            .bg(p.ink.opacity(0.04))
            .focus_visible(|s| s.bg(p.accent.opacity(0.10)))
            .py(px(10.))
            .px(px(12.));
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(14.))
            .child(self.support_body(div().max_h(self.notes_height()), viewport))
            .child(
                self.appearance.observe(
                    "whats-new-actions",
                    div()
                        .flex()
                        .flex_none()
                        .justify_between()
                        .child(self.releases_button(Some(VERSION.to_owned()), cx))
                        .child(
                            self.palette
                                .secondary_button("close-notes", close)
                                .h(px(34.))
                                .px(px(11.))
                                .child(close)
                                .on_click(cx.listener(|app, _, win, cx| {
                                    app.close_help(win, cx);
                                })),
                        ),
                ),
            )
    }
    pub(crate) fn updates_panel(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let state = &self.updates;
        let action = state.running.as_ref().map(|(action, _)| *action);
        let percent = state
            .running
            .as_ref()
            .map_or(0, |(_, job)| job.percent.load(Ordering::Relaxed));
        let offer = state.offer.as_ref();
        let latest = offer.map(|offer| match offer {
            Offer::Current(r) | Offer::Available(r, _) => r,
            Offer::Ready(e) => &e.release,
        });
        let available = |version: &semver::Version| match l {
            Language::Ru => format!("Доступна {PRODUCT} {version}"),
            Language::En => format!("{PRODUCT} available · {version}"),
            Language::Es => format!("{PRODUCT} {version} disponible"),
            Language::Pt => format!("{PRODUCT} {version} disponível"),
            Language::Zh => format!("{PRODUCT} {version} 已发布"),
        };
        let heading = match action {
            Some(Action::Check | Action::Restore) => {
                l.t("Проверяем GitHub…", "Checking GitHub…").to_owned()
            }
            Some(Action::Open(_)) if state.restart => l
                .t(
                    "Готовим обновление и перезапуск…",
                    "Preparing update and restart…",
                )
                .to_owned(),
            #[cfg(windows)]
            Some(Action::Reveal(_)) => l.t("Проверяем файл…", "Verifying file…").to_owned(),
            Some(Action::Open(_)) => l.t("Проверяем файл…", "Verifying file…").to_owned(),
            Some(Action::Download) => format!("{} · {percent}%", l.t("Загрузка", "Downloading")),
            None => match offer {
                Some(Offer::Current(_)) => l.t("Обновлений нет", "Up to date").to_owned(),
                Some(Offer::Available(r, _)) => available(&r.version),
                Some(Offer::Ready(_)) => l.t("Пакет проверен", "Package verified").to_owned(),
                #[cfg(feature = "test-channel")]
                None if state.issue == Some(Issue::Access) => l
                    .t(
                        "Нужен доступ к resona-work",
                        "Access to resona-work required",
                    )
                    .to_owned(),
                None if state.issue.is_some() => state
                    .newer_version()
                    .map(available)
                    .unwrap_or_else(|| l.t("Проверка не завершена", "Check incomplete").to_owned()),
                None => l.t("Версия Resona", "Resona version").to_owned(),
            },
        };
        let channel = if TEST {
            l.t(" · Тестовый канал", " · Beta channel")
        } else if latest.is_some_and(|r| r.preview) {
            l.t(" · Предварительный выпуск", " · Preview release")
        } else {
            ""
        };
        let glyph: &'static [u8] = if matches!(offer, Some(Offer::Ready(_) | Offer::Current(_))) {
            include_bytes!("../../art/Check.svg")
        } else {
            include_bytes!("../../art/Download.svg")
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(19.))
            .child(
                div()
                    .id("update-status")
                    .flex_none()
                    .role(Role::Status)
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(icon(glyph, 21.).text_color(p.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(heading),
                            )
                            .child(div().text_color(p.muted).child(format!(
                                "{} {VERSION}{channel}",
                                l.t("Установлена", "Installed")
                            ))),
                    ),
            );
        if matches!(action, Some(Action::Download)) {
            panel = panel.child(
                div()
                    .id("update-progress")
                    .flex_none()
                    .role(Role::ProgressIndicator)
                    .aria_label(format!("{} {percent}%", l.t("Загрузка", "Downloading")))
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(p.active)
                    .child(
                        div()
                            .rounded_full()
                            .bg(p.accent)
                            .h_full()
                            .w(relative(percent as f32 / 100.)),
                    ),
            );
        }
        #[cfg(feature = "test-channel")]
        let access = state.access_visible();
        #[cfg(not(feature = "test-channel"))]
        let access = false;
        #[cfg(feature = "test-channel")]
        if access {
            panel = panel.child(div().flex_none().child(self.update_access(cx)));
        }
        if !access {
            if let Some(release) = latest {
                let text = release::notes(&release.notes, l);
                if !text.is_empty() {
                    panel = panel.child(
                        self.support_body(
                            div().max_h(self.notes_height()),
                            self.release_text(&text)
                                .id("help-scroll")
                                .role(Role::Region)
                                .aria_label(l.t("Что нового", "What’s new"))
                                .track_focus(&self.support.notes)
                                .tab_index(0)
                                .rounded(px(12.))
                                .bg(p.ink.opacity(0.04))
                                .focus_visible(|s| s.bg(p.accent.opacity(0.10)))
                                .py(px(10.))
                                .px(px(12.)),
                        ),
                    );
                }
            }
            if let Some(Offer::Ready(entry)) = offer {
                panel = panel.child(
                    div()
                        .flex_none()
                        .text_color(p.muted)
                        .child(if state.restart {
                            l.t("Resona заменит приложение и откроется снова. macOS может запросить подтверждение.",
                                "Resona will replace the app and reopen it. macOS may ask for confirmation.")
                        } else { instruction(entry.platform, l) }),
                );
            } else if matches!(offer, Some(Offer::Available(..))) {
                panel=panel.child(div().flex_none().text_color(p.muted).child(l.t(
                    "Resona проверит загруженный файл. Записи, настройки и модели сохранятся.",
                    "Resona will verify the download. Your recordings, settings and models will be kept."
                )));
            }
        }
        let missing = matches!(offer,Some(Offer::Available(r,_)) if r.asset.is_none());
        if let Some(issue) = state.issue.or(missing.then_some(Issue::Package))
            && !(TEST && issue == Issue::Access)
        {
            panel = panel.child(
                div()
                    .id("update-issue")
                    .flex_none()
                    .role(Role::Alert)
                    .child(problem(issue, l)),
            );
        }
        let mut actions = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .child(self.releases_button(latest.map(|r| r.version.to_string()), cx));
        #[cfg(feature = "test-channel")]
        if !state.busy() {
            let label = l.t("Доступ", "Access");
            actions = actions.child(
                p.button("update-access", label)
                    .h(px(34.))
                    .px(px(11.))
                    .child(label)
                    .aria_expanded(access)
                    .on_click(cx.listener(|app, _, win, cx| {
                        if !app.update_window(win) {
                            return;
                        }
                        app.updates.access = !app.updates.access;
                        app.close_token(win, cx);
                        cx.notify();
                    })),
            );
        }
        let button = |text: String, primary: bool| {
            let button = p
                .control("update-command", text.clone())
                .h(px(34.))
                .px(px(12.))
                .child(text);
            if primary {
                p.primary(button, true)
            } else {
                p.secondary_action(button, true)
            }
        };
        actions = actions.child(div().flex_1());
        if matches!(action, Some(Action::Check | Action::Download)) {
            actions = actions.child(button(l.t("Отменить", "Cancel").into(), false).on_click(
                cx.listener(|app, _, _, cx| {
                    app.updates.cancel();
                    cx.notify();
                }),
            ));
        } else if !state.busy() {
            let command = match offer {
                Some(Offer::Ready(entry)) if !access => {
                    #[cfg(windows)]
                    if matches!(entry.platform, Platform::Exe | Platform::Zip) {
                        let label = l.t("Показать файл в Проводнике", "Show file in Explorer");
                        actions = actions.child(
                            p.icon_button("reveal-update", label)
                                .size(px(34.))
                                .child(
                                    icon(include_bytes!("../../art/FolderOpen.svg"), 16.)
                                        .text_color(p.ink),
                                )
                                .on_click(cx.listener(|app, _, win, cx| {
                                    if win.is_window_active() && app.update_window(win) {
                                        app.update_action(
                                            Action::Reveal(win.window_handle().window_id()),
                                            cx,
                                        );
                                    }
                                })),
                        );
                    }
                    let label = match entry.platform {
                        Platform::Exe => l.t("Обновить и перезапустить", "Update and restart"),
                        Platform::Dmg if state.restart => {
                            l.t("Обновить и перезапустить", "Update and restart")
                        }
                        Platform::Dmg => l.t("Открыть образ", "Open disk image"),
                        Platform::Zip => l.t("Открыть архив", "Open ZIP"),
                    };
                    button(label.into(), true)
                        .on_click(cx.listener(|app, _, win, cx| app.verify_update(win, cx)))
                }
                Some(Offer::Available(release::Release { asset: Some(a), .. }, _)) if !access => {
                    let size = format!("{:.1}", a.size as f64 / 1048576.);
                    let size = match l {
                        Language::Ru | Language::Es | Language::Pt => size.replace('.', ","),
                        Language::En | Language::Zh => size,
                    };
                    let label = format!(
                        "{} · {size} {}",
                        l.t("Скачать", "Download"),
                        l.t("МБ", "MB")
                    );
                    button(label, true).on_click(cx.listener(|app, _, win, cx| {
                        if app.update_window(win) {
                            app.update_action(Action::Download, cx)
                        }
                    }))
                }
                Some(Offer::Current(_)) if !access => button(l.t("Закрыть", "Close").into(), false)
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_help(win, cx);
                    })),
                _ => {
                    let label = if access {
                        l.t("Проверить", "Check")
                    } else {
                        l.t("Повторить", "Try again")
                    };
                    button(label.into(), true).on_click(cx.listener(|app, _, win, cx| {
                        if app.update_window(win) {
                            app.update_action(Action::Check, cx)
                        }
                    }))
                }
            };
            actions = actions.child(command);
        }
        self.appearance
            .observe("update-body", panel.child(actions.flex_none()))
    }
}
