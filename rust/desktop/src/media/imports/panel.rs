use super::Phase;
use crate::{Resona, models::name, style::icon};
use gpui::{prelude::*, *};
use resona_library::Entry;

impl Resona {
    pub(crate) fn import_badge(&self, e: &Entry) -> Option<Div> {
        let l = self.lang;
        let p = self.palette;
        let incomplete = e.extra.get("incompleteAudio").is_some_and(|v| v == true);
        let (hint, glyph) = if incomplete {
            (l.t("При чтении файла обнаружена ошибка. Сохранили доступный звук, но часть записи могла не импортироваться. Проверьте запись.",
            "An error occurred while reading the file. The available audio was saved, but part of the recording may be missing. Check the recording."),include_bytes!("../../../art/CircleHelp.svg").as_slice())
        } else if e.extra.get("source").is_some_and(|v| v == "Импорт") {
            (
                l.t(
                    "Добавлено из аудио- или видеофайла.",
                    "Imported from an audio or video file.",
                ),
                include_bytes!("../../../art/Upload.svg").as_slice(),
            )
        } else {
            return None;
        };
        Some(
            div().flex_none().child(
                div()
                    .id(SharedString::from(format!("imported-{}", e.id)))
                    .role(Role::Image)
                    .aria_label(hint)
                    .tooltip(crate::appearance::hint(hint, p))
                    .tab_index(0)
                    .flex()
                    .h(px(34.))
                    .w(px(20.))
                    .items_center()
                    .justify_center()
                    .focus_visible(move |s| s.bg(p.active))
                    .rounded(px(7.))
                    .child(icon(glyph, 15.).text_color(if incomplete {
                        rgb(0xd67a24).into()
                    } else {
                        p.muted
                    })),
            ),
        )
    }

    pub(crate) fn close_import_dialog(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(s) = self
            .media
            .queue
            .0
            .as_mut()
            .filter(|s| s.details || s.menu.is_some())
        else {
            return false;
        };
        s.menu = None;
        s.details = false;
        self.focus.focus(win, cx);
        cx.notify();
        true
    }

    pub(crate) fn import_errors(&self, cx: &Context<Self>) -> Option<Div> {
        let s = self.media.queue.0.as_ref()?;
        if let Some(menu) = &s.menu {
            return self.import_model_menu(menu, cx);
        }
        if !s.details || s.issues.is_empty() {
            return None;
        }
        let l = self.lang;
        let p = self.palette;
        let title = l.t("Ошибки импорта", "Import errors");
        let body = div()
            .id("import-errors-modal")
            .role(Role::Dialog)
            .aria_label(title)
            .flex()
            .flex_col()
            .w(px(500.))
            .max_w_full()
            .relative()
            .p(px(20.))
            .gap(px(14.))
            .rounded(px(18.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        p.button("import-errors-close", l.t("Закрыть", "Close"))
                            .size(px(34.))
                            .child(icon(include_bytes!("../../../art/X.svg"), 15.))
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.close_import_dialog(win, cx);
                            })),
                    ),
            )
            .child(crate::scrollbar::vertical(
                "import-issues-scroll",
                div()
                    .max_h(self.profile.size.height * 0.55)
                    .mr(-crate::scrollbar::GUTTER),
                div()
                    .id("import-issues")
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .pr(crate::scrollbar::GUTTER)
                    .children(s.issues.iter().map(|(file, message)| {
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(file.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.muted)
                                    .child(message.clone()),
                            )
                    })),
                p.ink,
            ));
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
                .p(px(16.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, win, cx| {
                        app.close_import_dialog(win, cx);
                    }),
                )
                .child(self.palette.enter("media-imports-panel-dialog", body, 200)),
        )
    }

    pub(crate) fn import_summary(&self, cx: &Context<Self>) -> Option<Div> {
        let s = self.media.queue.0.as_ref()?;
        let p = self.palette;
        let l = self.lang;
        let narrow = self.main_width() < px(700.);
        let tight = self.main_width() < px(510.);
        let ended = s.phase.ended();
        let phase = match s.phase {
            Phase::Reading => l.t("Импорт", "Importing"),
            Phase::Queued => l.t("В очереди", "Queued"),
            Phase::Transcribing => l.t("Расшифровка", "Transcribing"),
            Phase::Analyzing => l.t("Анализ", "Analyzing"),
            Phase::Stopping => l.t("Останавливаем…", "Stopping…"),
            Phase::Stopped => l.t("Остановлено", "Stopped"),
            Phase::Complete => l.t("Обработано", "Processed"),
        };
        let position = if ended {
            s.completed
        } else {
            (s.completed + 1).min(s.total)
        };
        let mut headline = format!("{phase} {position} / {}", s.total);
        if s.phase == Phase::Transcribing
            && let Some(pct) = s.id.as_ref().and_then(|id| self.transcription_percent(id))
        {
            headline.push_str(&format!(" · {pct}%"));
        }
        let pending = s.pending.len().saturating_sub(s.retryable);
        let mut detail = Vec::new();
        for (number, label) in [
            (s.ready, l.t("С текстом", "Transcribed")),
            (pending, l.t("Ждут расшифровки", "Pending")),
            (s.issues.len(), l.t("Ошибок", "Failed")),
        ] {
            if number > 0 {
                detail.push(format!("{label} {number}"));
            }
        }
        let last = s
            .issues
            .last()
            .map(|(file, message)| format!("{file} · {message}"));
        let summary = if !ended {
            s.file.clone()
        } else if s.ready + pending == 0 {
            last.unwrap_or_else(|| l.t("Файлы не добавлены", "No files added").into())
        } else {
            detail.join(" · ")
        };
        let caption = if !ended && let Some(model) = s.model {
            format!("{headline} · {summary} · {}", name(model))
        } else {
            format!("{headline} · {summary}")
        };
        let status = div()
            .id("import-summary")
            .role(Role::Status)
            .aria_label(caption.clone())
            .tooltip(crate::appearance::hint(caption, p))
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(headline),
            )
            .when(!narrow, |el| {
                el.child(div().min_w_0().truncate().child(summary))
            });
        let mut row = div().flex().min_w_0().items_center().h(px(24.)).gap(px(8.));
        if ended && !s.issues.is_empty() {
            row = row.child(
                p.button("import-errors", l.t("Ошибки импорта", "Import errors"))
                    .size(px(24.))
                    .rounded(px(7.))
                    .flex_none()
                    .child(
                        icon(include_bytes!("../../../art/CircleAlert.svg"), 14.)
                            .text_color(rgb(0xd67a24)),
                    )
                    .on_click(cx.listener(|app, _, win, cx| {
                        if let Some(s) = &mut app.media.queue.0 {
                            s.details = true;
                            app.focus.focus(win, cx);
                            cx.notify();
                        }
                    })),
            );
        } else if !ended {
            row = row.child(crate::style::spinner(p.muted));
        } else {
            let glyph = match s.phase {
                Phase::Stopped => include_bytes!("../../../art/Square.svg").as_slice(),
                _ => include_bytes!("../../../art/Check.svg").as_slice(),
            };
            row = row.child(icon(glyph, 16.).text_color(p.muted));
        }
        row = row.child(status);
        if ended {
            if !s.pending.is_empty() {
                let (model, choices) = self.import_models();
                let label = if model.is_none() {
                    l.t("Настроить модель", "Set up model")
                } else if pending > 0 {
                    l.t("Расшифровать", "Transcribe")
                } else {
                    l.t("Повторить", "Retry")
                };
                let mut buttons = div().flex().flex_none().gap(px(2.)).child(
                    p.secondary_button("transcribe-imports", label)
                        .h(px(24.))
                        .rounded(px(7.))
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .px(px(6.))
                        .when(choices.len() > 1, |el| el.rounded_r(px(3.)))
                        .when_some(model, |el, id| el.aria_description(name(id)))
                        .child(
                            icon(include_bytes!("../../../art/AudioLines.svg"), 14.)
                                .text_color(p.muted),
                        )
                        .when(!tight, |el| el.child(label))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(model) = model {
                                app.transcribe_imports(model, cx);
                            } else {
                                app.open_settings(crate::settings::Tab::Voice, cx);
                            }
                        })),
                );
                if choices.len() > 1 {
                    buttons = buttons.child(crate::actions::ModelMenu::trigger(
                        s.menu.as_ref(),
                        p.secondary_button(
                            "import-choose-model",
                            l.t("Расшифровать с помощью…", "Transcribe with…"),
                        )
                        .size(px(24.))
                        .rounded(px(7.))
                        .rounded_l(px(3.))
                        .child(
                            icon(include_bytes!("../../../art/ChevronDown.svg"), 14.)
                                .text_color(p.muted),
                        ),
                        cx,
                        |app, menu, win, cx| {
                            if let Some(s) = &mut app.media.queue.0 {
                                s.menu = Some(menu);
                                app.focus.focus(win, cx);
                                cx.notify();
                            }
                        },
                    ));
                }
                row = row.child(self.appearance.observe("import-actions", buttons));
            }
            row = row.child(
                p.button(
                    "dismiss-imports",
                    l.t("Скрыть итог импорта", "Dismiss import summary"),
                )
                .size(px(24.))
                .rounded(px(7.))
                .flex_none()
                .child(icon(include_bytes!("../../../art/X.svg"), 14.).text_color(p.muted))
                .on_click(cx.listener(|app, _, _, cx| {
                    if !app.imports_busy() {
                        app.media.queue.0 = None;
                        cx.notify();
                    }
                })),
            );
        } else {
            let label = l.t("Остановить", "Stop");
            row = row.child(
                p.secondary_action(p.control("stop-imports", label), s.phase != Phase::Stopping)
                    .h(px(24.))
                    .rounded(px(7.))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .px(px(6.))
                    .flex_none()
                    .aria_description(l.t(
                        "Остановить очередь. Готовые записи останутся в библиотеке.",
                        "Stop the queue. Completed imports stay in the library.",
                    ))
                    .child(icon(include_bytes!("../../../art/Square.svg"), 11.).text_color(p.muted))
                    .when(!tight, |el| el.child(label))
                    .when(s.phase != Phase::Stopping, |el| {
                        el.on_click(cx.listener(|app, _, _, cx| app.stop_imports(cx)))
                    }),
            );
        }
        Some(self.appearance.observe("import-controls", row))
    }
}
