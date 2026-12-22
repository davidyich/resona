use super::*;
use crate::{settings::ACTION_HEIGHT, style::icon};

const TRASH: &[u8] = include_bytes!("../../art/Trash2.svg");

impl Resona {
    pub(crate) fn erase_settings(&self, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let danger = if p.ink.l < 0.5 {
            rgb(0xb6293a)
        } else {
            rgb(0xff8290)
        };
        let row = |id: &'static str,
                   title: &'static str,
                   hint: &'static str,
                   label: &'static str,
                   action: Option<Action>| {
            let enabled = self.cleanup_available(action.unwrap_or(Action::All));
            let btn = p
                .secondary_action(p.control(id, label), enabled)
                .px(px(12.))
                .h(px(ACTION_HEIGHT))
                .flex_none()
                .when(enabled && action.is_some(), |b| b.text_color(danger))
                .when(action == Some(Action::Models), |b| {
                    b.child(icon(TRASH, 15.).text_color(if enabled {
                        danger.into()
                    } else {
                        p.muted
                    }))
                })
                .child(label)
                .when(enabled, |b| {
                    b.on_click(cx.listener(move |app, _, win, cx| {
                        if let Some(action) = action {
                            app.ask_cleanup(action, win, cx);
                        } else if cfg!(windows)
                            && !cfg!(test)
                            && app.cleanup_origin(win)
                            && app.cleanup_available(Action::All)
                        {
                            cx.open_url("ms-settings:appsfeatures");
                        }
                    }))
                });
            self.appearance.observe(
                id,
                div()
                    .flex()
                    .gap(px(12.))
                    .items_center()
                    .min_h(px(ACTION_HEIGHT))
                    .flex_none()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(title))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(19.))
                                    .text_color(p.muted)
                                    .child(hint),
                            ),
                    )
                    .child(btn),
            )
        };
        let group = self
            .display_group()
            .flex_none()
            .child(row(
                "remove-models",
                l.t("Загруженные модели", "Downloaded models"),
                l.t(
                    "Записи и тексты сохранятся.",
                    "Recordings and transcripts will stay.",
                ),
                l.t("Удалить все", "Remove all"),
                Some(Action::Models),
            ))
            .when(cfg!(windows) || Target::can_uninstall(&self.profile), |g| {
                let (label, action) = if cfg!(windows) {
                    (l.t("Приложения Windows", "Windows apps"), None)
                } else {
                    (
                        l.t("Удалить Resona и модели", "Remove Resona and models"),
                        Some(Action::Application),
                    )
                };
                g.child(row(
                    "remove-application",
                    l.t("Удаление приложения", "Uninstall application"),
                    l.t(
                        "Папка библиотеки и её шифрование сохранятся.",
                        "The library folder and its encryption will be preserved.",
                    ),
                    label,
                    action,
                ))
            })
            .child(row(
                "erase-data",
                l.t("Сброс Resona", "Reset Resona"),
                l.t(
                    "Удалит библиотеку, настройки и модели с этого устройства.",
                    "Removes the library, settings and models from this device.",
                ),
                l.t("Стереть все данные", "Erase all data"),
                Some(Action::All),
            ));
        self.settings_section(l.t("Удаление данных", "Delete data"), None)
            .child(group)
            .when_some(self.erase.notice, |d, n| {
                d.child(
                    div()
                        .id("erase-notice")
                        .role(Role::Status)
                        .text_color(p.muted)
                        .child(n),
                )
            })
    }

    pub(crate) fn erase_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let dialog = self.erase.dialog.as_ref()?;
        let action = dialog.selection.action;
        let p = self.palette;
        let l = self.lang;
        let cleaning = self.erase.busy();
        let confirmed = self.confirmed_cleanup(cx);
        let title = match action {
            Action::All => l.t("Стереть все данные?", "Erase all data?"),
            Action::Application => l.t("Удалить Resona и модели?", "Remove Resona and models?"),
            Action::Models => l.t("Удалить все модели?", "Remove all models?"),
        };
        let message=match action{
            Action::All=>l.t("Resona удалит библиотеку, настройки, ключи и модели с этого устройства, затем откроет начальную настройку.","Resona will permanently delete your library, settings, keys and models from this device, then open first-time setup."),
            Action::Application=>l.t("Resona и загруженные модели перейдут в корзину. Приложение закроется. Записи, тексты и настройки сохранятся.","Resona and downloaded models will move to the trash. The app will close. Recordings, transcripts and settings will stay."),
            Action::Models=>l.t("Загруженные модели перейдут в корзину. Записи и тексты сохранятся. Модели можно скачать снова.","Downloaded models will move to the trash. Recordings and transcripts will stay. You can download models again."),
        };
        let cancel = l.t("Отмена", "Cancel");
        let commit = if cleaning {
            l.t("Удаление…", "Removing…")
        } else if action == Action::All {
            l.t("Стереть все данные", "Erase all data")
        } else {
            l.t("В корзину", "Move to trash")
        };
        let stale = dialog.selection.revision != self.profile.library.revision()
            || dialog.selection.library != self.profile.library.root();
        let error = dialog.error.clone().or_else(|| {
            (stale && !cleaning).then(|| {
                l.t(
                    "Библиотека изменилась. Откройте подтверждение заново.",
                    "The library changed. Open the confirmation again.",
                )
                .to_owned()
            })
        });
        let body = div()
            .id("erase-scroll")
            .pr(crate::scrollbar::GUTTER)
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(19.))
            .child(div().flex_none().child(message))
            .when(action == Action::All, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(px(4.))
                        .p(px(10.))
                        .rounded(px(10.))
                        .bg(p.secondary)
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(l.t("Папка библиотеки", "Library folder")),
                        )
                        .child(div().child(dialog.selection.library.display().to_string()))
                        .child(div().text_color(p.muted).child(l.t(
                            "Архив на сервере и исходные файлы импорта сохранятся.",
                            "Your remote archive and original imported files will stay.",
                        ))),
                )
            })
            .when_some(error, |d, message| {
                d.child(
                    div()
                        .id("erase-failure")
                        .flex_none()
                        .role(Role::Alert)
                        .text_color(if p.ink.l < 0.5 {
                            rgb(0xb6293a)
                        } else {
                            rgb(0xff8290)
                        })
                        .child(message),
                )
            });
        let actions = self.appearance.observe(
            "erase-actions",
            div()
                .flex_none()
                .flex()
                .gap(px(8.))
                .items_center()
                .justify_end()
                .child(
                    p.secondary_action(p.control("cancel-erase", cancel), !cleaning)
                        .track_focus(&dialog.cancel)
                        .h(px(ACTION_HEIGHT))
                        .px(px(12.))
                        .child(cancel)
                        .when(!cleaning, |b| {
                            b.on_click(cx.listener(|app, _, win, cx| {
                                app.close_erase(win, cx);
                            }))
                        }),
                )
                .child(
                    p.control("confirm-erase", commit)
                        .track_focus(&dialog.confirm)
                        .h(px(ACTION_HEIGHT))
                        .px(px(12.))
                        .bg(rgb(0xb92f40))
                        .text_color(white())
                        .when(!confirmed, |b| {
                            b.opacity(0.5).cursor_default().tab_stop(false)
                        })
                        .when(confirmed, |b| {
                            b.hover(|s| s.opacity(0.85))
                                .on_click(cx.listener(|app, _, win, cx| app.apply_cleanup(win, cx)))
                        })
                        .when(!cleaning, |b| b.child(icon(TRASH, 15.).text_color(white())))
                        .child(commit),
                ),
        );
        let panel = div()
            .id("erase-panel")
            .role(Role::Dialog)
            .aria_label(title)
            .track_focus(&dialog.focus)
            .capture_key_down(cx.listener(Self::cleanup_key))
            .flex()
            .flex_col()
            .w(px(480.))
            .max_w(relative(0.92))
            .max_h(relative(0.94))
            .gap(px(10.))
            .rounded(px(18.))
            .p(px(18.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .child(
                div()
                    .flex_none()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(crate::scrollbar::vertical(
                "erase-dialog-scroll",
                div().mr(-crate::scrollbar::GUTTER),
                body,
                p.ink,
            ))
            .when(action == Action::All, |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .child(l.t(
                            "Введите фразу для подтверждения",
                            "Enter the confirmation phrase",
                        ))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(phrase(l)))
                        .child(
                            div()
                                .h(px(ACTION_HEIGHT))
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(9.))
                                .bg(p.active)
                                .when(cleaning, |d| d.opacity(0.55).child(phrase(l)))
                                .when(!cleaning, |d| d.child(dialog.input.clone())),
                        ),
                )
            })
            .child(actions)
            .on_mouse_down_out(cx.listener(|app, _, win, cx| {
                app.close_erase(win, cx);
            }));
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(self.palette.scrim())
                .child(self.palette.enter("erase-view-dialog", panel, 200)),
        )
    }
}
