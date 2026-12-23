use super::*;

impl Resona {
    fn chat_status(&self, turn: &Turn, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let message = match &turn.status {
            TurnStatus::Preparing => l.t("Готовим контекст…", "Preparing context…"),
            TurnStatus::Waiting => l.t("Ждём ответ модели…", "Waiting for the model…"),
            TurnStatus::Saving => l.t("Сохраняем записи…", "Saving entries…"),
            TurnStatus::Failed(message) => message,
            TurnStatus::Canceled => l.t("Запрос отменён.", "Request canceled."),
            TurnStatus::Complete => return div(),
        };
        let row = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(8.))
            .when(turn.working(), |d| d.child(crate::style::spinner(p.accent)))
            .child(
                div()
                    .id(("chat-turn-status", turn.id))
                    .role(Role::Status)
                    .min_w_0()
                    .flex_1()
                    .text_color(p.muted)
                    .child(message.to_owned()),
            );
        let button = |label| {
            p.button(("chat-request-action", turn.id), label)
                .flex_none()
                .h(px(32.))
                .px(px(8.))
                .text_color(p.accent)
                .child(label)
        };
        if turn.working() {
            row.child(
                button(l.t("Отменить", "Cancel")).on_click(cx.listener(|app, _, win, cx| {
                    app.cancel_chat(cx);
                    app.chat.field.focus_handle(cx).focus(win, cx);
                })),
            )
        } else if !self.chat.busy() && self.chat_available() {
            let id = turn.id;
            row.child(button(l.t("Повторить", "Retry")).on_click(cx.listener(
                move |app, _, win, cx| {
                    app.retry_chat(id, cx);
                    app.chat.field.focus_handle(cx).focus(win, cx);
                },
            )))
        } else {
            row
        }
    }

    pub(super) fn visit_chat_source(
        &mut self,
        entry: &str,
        topic: Option<&str>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        let Some(e) = self.profile.library.get(entry) else {
            return;
        };
        if let Some(topic) = topic
            && !e.objects.iter().any(|object| {
                object["id"] == topic
                    && resona_library::objects::topic_enabled(
                        self.profile.library.settings(),
                        object,
                    )
            })
        {
            return;
        }
        self.chat.sources = None;
        self.search_open = false;
        self.focus.focus(win, cx);
        if let Some(topic) = topic {
            self.open_object(entry, topic, cx);
        } else {
            self.current = Some(entry.into());
            self.editing = None;
            self.tab = self.initial_tab(e);
        }
        cx.notify();
    }

    pub fn chat_log(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let available = self.profile.size.height;
        let height = (available
            - crate::dock::query_height(available)
            - px(154.)
            - px(if self.chat.references.is_empty() {
                0.
            } else {
                38.
            }))
        .clamp(px(68.), px(440.));
        let content = div()
            .rounded(px(18.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .map(|d| crate::motion::popup(d, "chat-panel", 0.5, 1., 0.035))
            .occlude();
        let hidden = self.chat.turns.is_empty() && !self.chat.busy() && self.chat.hint_hidden;
        if self.chat.mentions.open() {
            return content.child(self.mention_menu(height, cx));
        }
        if hidden {
            return div();
        }
        let mut log = div()
            .id("conversation")
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&self.chat.log)
            .px(px(16.))
            .pt(px(8.))
            .pb(px(14.))
            .line_height(px(20.))
            .when(self.chat_sources_open(), |log| {
                log.on_scroll(cx.listener(|app, event: &ScrollEvent, win, cx| {
                    if app
                        .chat
                        .sources
                        .as_ref()
                        .is_some_and(|menu| menu.scroll.bounds().contains(&event.position))
                    {
                        cx.stop_propagation();
                    } else {
                        app.close_chat_sources(win, cx);
                    }
                }))
            });
        if self.chat.turns.is_empty() && !self.chat.busy() {
            log=log.child(div().text_color(p.muted).text_size(px(13.)).child(if self.chat.note_edit.is_some() {
                l.t("Опишите, что изменить или добавить. Ассистент получит черновик и расшифровку. Вы сможете проверить результат перед применением.","Describe what to change or add. The assistant will receive the draft and transcript. Review the result before applying it.")
            } else {
                l.t("Введите @, чтобы выбрать источник или рецепт. Если источники не выбраны, Resona найдёт подходящие фрагменты сама.","Type @ to choose a source or recipe. If you skip source selection, Resona finds relevant excerpts for you.")
            }));
        }
        for (i, turn) in self.chat.turns.iter().enumerate() {
            let id = turn.id;
            log = log.child(
                div()
                    .id(("assistant-question", id))
                    .flex_none()
                    .bg(p.panel)
                    .py(px(6.))
                    .px(px(10.))
                    .rounded(px(12.))
                    .child(turn.request.question.clone()),
            );
            let mut answer = div().flex().flex_col().flex_none().gap(px(8.));
            let Some(reply) = turn.answer() else {
                log = log.child(
                    answer
                        .child(self.chat_status(turn, cx))
                        .id(("assistant-turn", turn.id)),
                );
                continue;
            };
            answer = answer.child(if reply.answer.contains("#resona-") {
                crate::markdown::linked(
                    &reply.answer,
                    p,
                    &self.note_references(self.current.as_deref().unwrap_or_default()),
                    cx.listener(move |app, link: &crate::editor::EditorLink, win, cx| {
                        if app.chat_turn_current(id) {
                            app.visit_chat_source(&link.entry, link.topic.as_deref(), win, cx);
                        }
                    }),
                )
            } else {
                crate::markdown::view(&reply.answer, p)
            });
            for (j, item) in turn.created.iter().enumerate() {
                let entry = item.entry_id.clone();
                let topic = item.object_id.clone();
                let task = item.kind == "task";
                let glyph = if task {
                    include_bytes!("../../art/Check.svg").as_slice()
                } else {
                    include_bytes!("../../art/FileText.svg").as_slice()
                };
                answer = answer.child(
                    p.secondary_button(
                        (SharedString::from(format!("created-{}", turn.id)), j),
                        item.title.clone(),
                    )
                    .h(px(34.))
                    .px(px(10.))
                    .gap(px(6.))
                    .justify_start()
                    .child(icon(glyph, 15.).text_color(p.muted))
                    .child(div().min_w_0().truncate().child(item.title.clone()))
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if !app.chat_turn_current(id) {
                            return;
                        }
                        if let Some(topic) = topic.as_deref().filter(|_| task) {
                            if !app.commit_inline(cx) || !app.flush_note(cx) {
                                return;
                            }
                            app.search_open = false;
                            app.edit_task_by_id(&entry, topic, win, cx);
                            cx.notify();
                        } else {
                            app.visit_chat_source(&entry, topic.as_deref(), win, cx);
                        }
                    })),
                );
            }
            let action = |key: &'static str, label: String, enabled| {
                p.secondary_action(p.control((key, i), label.clone()), enabled)
                    .h(px(34.))
                    .px(px(10.))
                    .justify_start()
                    .child(div().min_w_0().truncate().child(label))
            };
            if turn.request.note_edit.is_some() {
                let label = if turn.applied {
                    l.t("Применено к черновику", "Applied to draft")
                } else {
                    l.t("Применить к черновику", "Apply to draft")
                };
                answer = answer.child(action("apply-note", label.into(), !turn.applied).when(
                    !turn.applied,
                    |b| {
                        b.on_click(cx.listener(move |app, _, win, cx| {
                            if app.chat.turns.get(i).is_some_and(|t| t.id == id)
                                && app.chat_turn_current(id)
                            {
                                app.apply_note_edit(i, win, cx);
                            }
                        }))
                    },
                ));
            }
            if let Some(proposal) = &reply.proposal {
                let title = proposal["title"].as_str().unwrap_or_default();
                let label = format!(
                    "{} · {title}",
                    l.t("Проверить и добавить", "Review and add")
                );
                let topic = proposal.clone();
                let button = action("review-proposal", label, true)
                    .child(icon(include_bytes!("../../art/Plus.svg"), 15.).text_color(p.muted))
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if app.chat_turn_current(id) {
                            app.review_proposal(topic.clone(), win, cx);
                        }
                    }));
                answer = answer.child(
                    self.appearance
                        .observe("chat-review-proposal", div().child(button)),
                );
            }
            if let Some(doc) = &reply.document {
                let label = format!(
                    "{} · {}",
                    l.t("Проверить и создать файл", "Review and create file"),
                    doc.name
                );
                let turn = turn.id;
                let button = action("review-document", label, true)
                    .child(icon(include_bytes!("../../art/FileText.svg"), 15.).text_color(p.muted))
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if app.chat_turn_current(turn)
                            && let Some(doc) = app
                                .chat
                                .turns
                                .iter()
                                .find(|t| t.id == turn)
                                .and_then(Turn::answer)
                                .and_then(|r| r.document.clone())
                        {
                            app.review_document(turn, doc, win, cx);
                        }
                    }));
                answer = answer.child(
                    self.appearance
                        .observe("chat-review-document", div().child(button)),
                );
            }
            if let Some((entry, topic, name)) = &turn.file {
                let label = format!("{} · {name}", l.t("Открыть файл", "Open file"));
                let (entry, topic) = (entry.clone(), topic.clone());
                answer = answer.child(
                    action("chat-file", label, true)
                        .child(
                            icon(include_bytes!("../../art/FileText.svg"), 15.).text_color(p.muted),
                        )
                        .on_click(cx.listener(move |app, _, win, cx| {
                            if app.chat_turn_current(id) {
                                app.visit_chat_file(&entry, &topic, win, cx);
                            }
                        })),
                );
            }
            let answer = answer.children(self.chat_sources_button(turn, reply, cx));
            // Each Markdown document starts its paragraph offsets at zero.
            // Keep the accessibility subtree tied to this reply across edits.
            log = log.child(answer.id(("assistant-turn", turn.id)));
        }
        let actions = div()
            .flex()
            .items_center()
            .h(px(38.))
            .pt(px(6.))
            .gap(px(6.))
            .pl(px(15.))
            .pr(px(6.))
            .text_size(px(13.))
            .text_color(p.muted)
            .child(icon(include_bytes!("../../art/Sparkles.svg"), 16.).text_color(p.muted))
            .child(
                div().flex_1().min_w_0().truncate().child(
                    self.profile.library.settings()["assistantModel"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                ),
            )
            .when(!self.chat.turns.is_empty(), |d| {
                d.child(
                    p.button("clear-chat", l.t("Очистить чат", "Clear chat"))
                        .size(px(32.))
                        .child(
                            icon(include_bytes!("../../art/Trash2.svg"), 14.).text_color(p.muted),
                        )
                        .when(self.chat.busy(), |el| {
                            el.opacity(0.5).tab_stop(false).cursor_default()
                        })
                        .when(!self.chat.busy(), |el| {
                            el.on_click(cx.listener(|app, _, _, cx| {
                                app.chat.clear_history();
                                cx.notify();
                            }))
                        }),
                )
            })
            .child(
                p.button(
                    "collapse-chat",
                    if self.chat.turns.is_empty() {
                        l.t("Скрыть подсказку", "Dismiss hint")
                    } else {
                        l.t("Свернуть чат", "Collapse chat")
                    },
                )
                .size(px(32.))
                .child(icon(include_bytes!("../../art/X.svg"), 16.).text_color(p.muted))
                .on_click(cx.listener(|app, _, win, cx| {
                    app.collapse_chat();
                    app.focus.focus(win, cx);
                    cx.notify();
                })),
            );
        content
            .child(self.appearance.observe("chat-actions", actions))
            .child(log)
            .child(self.chat.scrollbar.for_content(&self.chat.log, p.ink))
    }

    pub fn mode_buttons(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        div()
            .flex()
            .flex_none()
            .w(px(70.))
            .h(px(36.))
            .p(px(2.))
            .rounded(px(18.))
            .bg(p.secondary)
            .gap(px(2.))
            .children([false, true].map(|chat| {
                let (label, glyph) = if chat {
                    (
                        l.t("Ассистент", "Assistant"),
                        include_bytes!("../../art/Sparkles.svg").as_slice(),
                    )
                } else {
                    (
                        l.t("Поиск", "Search"),
                        include_bytes!("../../art/Search.svg").as_slice(),
                    )
                };
                p.control(("mode-chat", usize::from(chat)), label)
                    .size(px(32.))
                    .rounded_full()
                    .aria_toggled((self.chat.active == chat).into())
                    .when(self.chat.active != chat, |el| el.hover(|s| s.bg(p.active)))
                    .when(self.chat.active == chat, |el| {
                        el.bg(white().opacity(if p.glass { 0.9 } else { 1. }))
                            .shadow_sm()
                            .hover(|s| s.bg(white()))
                    })
                    .child(icon(glyph, 16.).text_color(if self.chat.active == chat {
                        rgb(0x111111).into()
                    } else {
                        p.muted
                    }))
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.chat.active = chat;
                        app.search_open = true;
                        if chat {
                            app.chat.field.focus_handle(cx).focus(win, cx);
                        } else {
                            app.open_search(win, cx);
                        }
                        cx.notify();
                    }))
            }))
    }

    pub fn send_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let disabled = self.chat.busy() || self.chat.field.read(cx).value().trim().is_empty();
        p.control("send", self.lang.t("Отправить", "Send"))
            .size(px(32.))
            .rounded_full()
            .child(
                icon(include_bytes!("../../art/ArrowUp.svg"), 16.).text_color(if disabled {
                    p.muted
                } else {
                    p.bg
                }),
            )
            .when(disabled, |el| {
                el.bg(p.active).cursor_default().tab_stop(false)
            })
            .when(!disabled, |el| {
                el.bg(p.ink)
                    .hover(|s| s.bg(p.accent))
                    .on_click(cx.listener(|app, _, _, cx| app.ask(cx)))
            })
    }
}
