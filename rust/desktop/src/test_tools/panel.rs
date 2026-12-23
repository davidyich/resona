use super::*;
use crate::settings::{ACTION_HEIGHT, settings_stack};

impl Resona {
    fn test_button(
        &self,
        action: Action,
        title: &'static str,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let button = p
            .control(title, title)
            .h(px(ACTION_HEIGHT))
            // Onest is wider than the reference face, especially on short labels.
            .px(px(match action {
                Action::Reset | Action::Switch(_) => 9.,
                Action::Onboarding => 10.,
                _ => 11.,
            }))
            .whitespace_nowrap()
            .font_weight(FontWeight::MEDIUM)
            .flex_none();
        let button = match action {
            Action::Save => p.primary(button, enabled),
            Action::Create | Action::Clear => p.secondary_action(button, enabled),
            _ => self
                .setting_field(button)
                .when(!enabled, |d| {
                    d.opacity(0.5).tab_stop(false).cursor_default()
                })
                .when(enabled, |d| d.hover(|s| s.bg(p.field_hover()))),
        };
        button
            .when(enabled, |d| {
                d.on_click(cx.listener(move |app, _, win, cx| {
                    if matches!(action, Action::Onboarding | Action::Reset) {
                        app.test_tools.confirm = Some(action);
                        app.test_tools.focus.focus(win, cx);
                        cx.notify();
                    } else {
                        app.run_test_action(action, win, cx);
                    }
                }))
            })
            .child(title)
            .when(action == Action::Create, |d| {
                d.child(crate::style::icon(
                    include_bytes!("../../art/ArrowUpRight.svg"),
                    14.,
                ))
            })
    }

    pub(crate) fn testing(&self, cx: &Context<Self>) -> Div {
        if !test_identity(&self.profile) {
            return div();
        }
        let l = self.lang;
        let p = self.palette;
        let state = &self.test_tools;
        let current = self.profile.using_original();
        let test = Workspace::active(&self.profile) == Workspace::Test;
        let working = self.test_working() || state.yielding;
        let dirty = self.test_dirty(cx);
        let allowed = !working && !dirty;
        let row = |name, title: &'static str, action, label| {
            self.appearance.observe(
                name,
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(ACTION_HEIGHT))
                    .child(div().flex_1().min_w_0().child(title))
                    .child(self.test_button(action, label, allowed && test, cx)),
            )
        };
        let hint = |label: &'static str| {
            div()
                .text_color(p.muted)
                .text_size(px(13.))
                .line_height(px(20.))
                .child(label)
        };
        let active = Workspace::active(&self.profile);
        let mut choices = vec![(Workspace::Test, l.t("Тестовая", "Test"))];
        if self.profile.local_workspace.0 || self.profile.local_workspace.1.is_some() {
            choices.push((Workspace::Imported, l.t("Копия", "Copy")));
        }
        choices.push((Workspace::Original, l.t("Основная", "Original")));
        let fraction = 1. / choices.len() as f32;
        let offset = choices
            .iter()
            .position(|(id, _)| *id == state.selected)
            .unwrap_or(0) as f32
            * fraction;
        let thumb = div()
            .absolute()
            .top_0()
            .h_full()
            .w(relative(fraction))
            .bg(p.selected)
            .rounded(px(8.))
            .when(!p.glass && p.ink.l < 0.5, |d| d.shadow_sm());
        let thumb = if resona_platform::preferences::current().reduce_motion {
            thumb.left(relative(offset)).into_any_element()
        } else {
            thumb
                .with_spring(
                    "test-segment",
                    SpringAnimation::new(SpringConfig::new(740., 37., 1.)).to(offset),
                    |thumb, x| thumb.left(relative(x)),
                )
                .into_any_element()
        };
        let selector =
            div()
                .w(px(if choices.len() == 3 { 286. } else { 254. }))
                .min_w_0()
                .h(px(ACTION_HEIGHT))
                .bg(p.secondary)
                .p(px(3.))
                .rounded(px(11.))
                .child(self.appearance.observe(
                    "test-segments",
                    div().relative().flex().size_full().child(thumb).children(
                        choices.into_iter().map(|(target, label)| {
                            let active = state.selected == target;
                            p.control(label, label)
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .px(px(5.))
                                .font_weight(FontWeight::MEDIUM)
                                .rounded(px(8.))
                                .aria_selected(active)
                                .text_color(if active { p.ink } else { p.muted })
                                .hover(|s| s.text_color(p.ink))
                                .focus_visible(|s| s.text_color(p.ink).underline())
                                .child(label)
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.test_tools.selected = target;
                                    cx.notify();
                                }))
                        }),
                    ),
                ));
        let label = if current && state.selected == Workspace::Original {
            l.t("Обновить", "Refresh")
        } else {
            l.t("Открыть", "Open")
        };
        let note = if dirty {
            l.t(
                "Сначала сохраните или отмените изменения настроек.",
                "Save or discard your settings changes first.",
            )
        } else if working {
            l.t(
                "Дождитесь окончания записи и обработки.",
                "Wait for recording and processing to finish.",
            )
        } else if state.selected == Workspace::Imported {
            l.t("Отдельная копия из Resona 0.2.5. Правки в ней не меняют исходную библиотеку.", "A separate copy from Resona 0.2.5. Edits here leave the original library unchanged.")
        } else if state.selected == Workspace::Test {
            l.t(
                "У тестовой версии своя папка записей и свои настройки.",
                "The test app has its own recordings folder and settings.",
            )
        } else if self.shortcuts_reserved() {
            l.t("Обычная Resona использует библиотеку. Правки останутся в Test, синхронизация отключена. Для полного доступа закройте Resona через меню в трее.","Resona is using the library. Edits stay in Test and sync is off. Quit the regular app from the tray for full access.")
        } else if self.profile.library.is_preview() {
            l.t("Правки остаются в Test. Нажмите «Обновить», чтобы открыть основную библиотеку с полным доступом.","Edits stay in Test. Click Refresh to open the original library with full access.")
        } else {
            l.t("Правки записей и настроек сохраняются в основной библиотеке. Синхронизацией управляет обычная Resona.","Edits to recordings and settings are saved in the original library. The regular Resona app manages sync.")
        };
        let label_title = l.t("Библиотека в Resona Test", "Library in Resona Test");
        let choices = self.appearance.observe(
            "test-choice",
            div()
                .flex()
                .justify_between()
                .gap(px(8.))
                .items_center()
                .child(selector)
                .when(state.selected != active || current, |d| {
                    d.child(self.test_button(Action::Switch(state.selected), label, allowed, cx))
                }),
        );
        let workspace = self
            .display_group()
            .id("test-workspace")
            .role(Role::Group)
            .aria_label(label_title)
            .gap(px(8.))
            .child(choices)
            .child(hint(note));
        let actions = self
            .display_group()
            .child(row(
                "test-onboarding",
                l.t("Снова пройти первый запуск", "Run first-time setup again"),
                Action::Onboarding,
                l.t("Открыть онбординг", "Open onboarding"),
            ))
            .child(row(
                "test-reset",
                l.t("Сбросить доступы Resona Test", "Reset Resona Test access"),
                Action::Reset,
                l.t("Сбросить", "Reset"),
            ))
            .when(!test, |d| {
                d.child(hint(l.t(
                    "Для этих действий откройте тестовую библиотеку.",
                    "Open the test library to use these actions.",
                )))
            });
        settings_stack()
            .text_size(px(14.))
            .line_height(px(22.))
            .when_some(self.last_meeting_stats(state.window), |d, stats| {
                d.child(self.display_group().child(stats))
            })
            .child(self.settings_section(label_title, None).child(workspace))
            .child(
                self.settings_section(
                    l.t("Первый запуск и доступы", "First launch and access"),
                    None,
                )
                .child(actions),
            )
            .when_some(self.profile.library.original_archive(), |body, archive| {
                let library = &self.profile.library;
                let protection = if library.encrypted() {
                    l.t("Зашифрована", "Encrypted")
                } else {
                    l.t("Без шифрования", "Unencrypted")
                };
                let provider = if library.settings()["syncProvider"] == "cloudflare" {
                    "Cloudflare"
                } else {
                    "GitHub"
                };
                let target = if archive.connected {
                    archive.repo.clone()
                } else {
                    l.t("Не подключён", "Not connected").to_owned()
                };
                let line = || {
                    div()
                        .flex()
                        .items_center()
                        .min_h(px(ACTION_HEIGHT))
                        .gap(px(12.))
                };
                let archive_state = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(provider))
                    .when(archive.connected, |d| {
                        let protection = if archive.encrypted {
                            l.t("Архив зашифрован", "Encrypted archive")
                        } else {
                            l.t("Архив без шифрования", "Unencrypted archive")
                        };
                        let mode = if archive.auto_sync {
                            l.t("Автоматически", "Automatic")
                        } else {
                            l.t("Вручную", "Manual")
                        };
                        d.child(
                            div()
                                .mt(px(1.))
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(p.muted)
                                .child(format!("{protection} · {mode}")),
                        )
                    });
                let status = self
                    .display_group()
                    .child(
                        line()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(l.t("Основная библиотека", "Original library")),
                            )
                            .child(div().flex_1().min_w_0().child(protection)),
                    )
                    .child(
                        line()
                            .child(archive_state)
                            .child(div().flex_1().min_w_0().child(target)),
                    );
                body.child(
                    self.settings_section(
                        l.t("Защита и синхронизация", "Protection and sync"),
                        None,
                    )
                    .child(status),
                )
            })
    }

    pub(crate) fn update_access(&self, cx: &Context<Self>) -> Div {
        if !test_identity(&self.profile) {
            return div();
        }
        let l = self.lang;
        let p = self.palette;
        let state = &self.test_tools;
        let hint = |label: &'static str| {
            div()
                .text_color(p.muted)
                .text_size(px(13.))
                .line_height(px(20.))
                .child(label)
        };
        div().flex().flex_col().gap(px(10.))
            .child(hint(l.t("Войдите в GitHub CLI или создайте отдельный токен для davidyich/resona-work с правом Contents → Read-only. Токен хранится только на этом устройстве.","Sign in to GitHub CLI or create a separate token for davidyich/resona-work with Contents → Read-only. The token stays on this device.")))
            .child(div().id("test-token-state").role(Role::Status).child(if state.saved {l.t("Токен сохранён","Token saved")}else{l.t("Токен не сохранён","No saved token")}))
            .when(!state.saved||state.replacing,|d|d.child(div().flex().items_center().gap(px(8.))
                .child(div().flex_1().min_w_0().h(px(34.)).px(px(10.)).py(px(6.)).rounded(px(9.)).bg(p.active).child(state.token.clone()))
                .child(self.test_button(Action::Save,l.t("Сохранить","Save"),!state.token.read(cx).value().trim().is_empty(),cx))))
            .child(div().flex().flex_wrap().gap(px(8.)).child(self.test_button(Action::Create,l.t("Создать токен","Create token"),true,cx))
                .when(state.saved,|d|{
                    let label=if state.replacing {l.t("Отменить замену","Cancel replacement")}else{l.t("Заменить","Replace")};
                    d.child(p.secondary_button("replace-token",label).h(px(34.)).px(px(12.)).child(label)
                        .on_click(cx.listener(|app,_,win,cx|{
                            if app.test_tools.replacing {app.close_token(win,cx);}
                            else {app.test_tools.replacing=true;app.test_tools.token.focus_handle(cx).focus(win,cx);cx.notify();}
                        })))
                    .child(self.test_button(Action::Clear,l.t("Удалить","Remove"),true,cx))
                }))
    }

    pub(crate) fn test_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let action = self.test_tools.confirm?;
        let reset = action == Action::Reset;
        let l = self.lang;
        let p = self.palette;
        let title = if reset {
            l.t("Сбросить доступы?", "Reset access?")
        } else {
            l.t("Повторить первый запуск?", "Run first-time setup again?")
        };
        let message = if !reset {
            l.t("Resona Test перезапустится и откроет экран выбора функций. Записи и модели сохранятся.","Resona Test will restart and open feature selection. Recordings and models are kept.")
        } else if cfg!(target_os = "macos") && !self.profile.custom() {
            l.t("Resona Test удалит свой токен обновлений, сбросит системные разрешения приложения и перезапустится.","Resona Test will remove its update token, reset its system permissions, and restart.")
        } else if cfg!(windows) {
            l.t("Resona Test удалит свой токен обновлений и перезапустится. Системными разрешениями управляет Windows.","Resona Test will remove its update token and restart. Windows manages system permissions.")
        } else {
            l.t(
                "Resona Test удалит свой токен обновлений и перезапустится.",
                "Resona Test will remove its update token and restart.",
            )
        };
        let confirm = if reset {
            l.t("Сбросить и перезапустить", "Reset and restart")
        } else {
            l.t("Перезапустить", "Restart")
        };
        let cancel = l.t("Отменить", "Cancel");
        let enabled = !self.test_working()
            && !self.test_dirty(cx)
            && Workspace::active(&self.profile) == Workspace::Test;
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(self.palette.scrim())
                .map(crate::motion::shade)
                .child(
                    self.palette.enter(
                        "test-confirm-enter",
                        div()
                            .id("test-confirm")
                            .role(Role::Dialog)
                            .aria_label(title)
                            .track_focus(&self.test_tools.focus)
                            .flex()
                            .flex_col()
                            .gap(px(14.))
                            .w(px(440.))
                            .max_w(relative(0.92))
                            .bg(p.card)
                            .rounded(px(18.))
                            .shadow(p.floating_shadow())
                            .p(px(20.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(18.))
                                    .child(title),
                            )
                            .child(div().text_color(p.muted).child(message))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.))
                                    .child(
                                        p.secondary_button("cancel-test", cancel)
                                            .h(px(34.))
                                            .px(px(12.))
                                            .child(cancel)
                                            .on_click(cx.listener(|app, _, win, cx| {
                                                app.close_test_dialog(win, cx);
                                            })),
                                    )
                                    .child(
                                        p.control("confirm-test", confirm)
                                            .h(px(34.))
                                            .px(px(12.))
                                            .bg(if reset {
                                                Hsla::from(rgb(0xb92f40))
                                            } else {
                                                p.ink
                                            })
                                            .text_color(if reset { white() } else { p.bg })
                                            .when(enabled, |d| {
                                                d.hover(|style| style.opacity(0.85)).on_click(
                                                    cx.listener(move |app, _, win, cx| {
                                                        app.run_test_action(action, win, cx)
                                                    }),
                                                )
                                            })
                                            .when(!enabled, |d| d.opacity(0.5))
                                            .child(confirm),
                                    ),
                            )
                            .on_mouse_down_out(cx.listener(|app, _, win, cx| {
                                app.close_test_dialog(win, cx);
                            })),
                        200,
                    ),
                ),
        )
    }
}
