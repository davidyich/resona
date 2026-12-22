use super::*;

impl Resona {
    pub fn review_badge(&self, e: &Entry) -> Option<Div> {
        let count = self.pending_count(e);
        (count > 0).then(|| {
            div()
                .flex_none()
                .min_w(px(18.))
                .px(px(5.))
                .rounded(px(9.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_center()
                .text_color(self.palette.accent)
                .bg(self.palette.accent.opacity(0.12))
                .child(count.to_string())
        })
    }

    pub fn review_button(&self, e: &Entry, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let count = self.pending_count(e);
        if count == 0 {
            return None;
        }
        let (p, l) = (self.palette, self.lang);
        let id = e.id.clone();
        let label = format!("{} · {count}", l.t("Предложения", "Suggestions"));
        let disabled = self.is_analyzing(&id);
        Some(
            p.accent_secondary(
                p.control(SharedString::from(format!("review-{id}")), label.clone()),
                !disabled,
            )
            .h(px(30.))
            .px(px(8.))
            .text_size(px(12.))
            .flex_none()
            .child(icon(include_bytes!("../../../art/Sparkles.svg"), 14.))
            .child(label)
            .when(!disabled, |b| {
                b.on_click(cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    if app.is_analyzing(&id) {
                        return;
                    }
                    app.current = Some(id.clone());
                    app.tab = Tab::Tasks;
                    app.refresh_review(cx);
                    cx.notify();
                }))
            }),
        )
    }

    pub fn review_actions(&self, cx: &Context<Self>) -> Option<Div> {
        let state = &self.objects.review;
        if state.selected.is_empty()
            || self.current.as_deref() != Some(&state.entry)
            || self.tab != Tab::Tasks
        {
            return None;
        }
        let (p, l) = (self.palette, self.lang);
        let locked = self.review_locked();
        let count = state.selected.len();
        let submit = state.label(l);
        let reject = l.t("Отклонить", "Reject");
        let cancel = l.t("Отмена", "Cancel");
        let red = Hsla::from(rgb(if p.bg.l < 0.5 { 0xff8585 } else { 0xb11b30 }));
        let button = |key: &'static str, label: &'static str| {
            p.control(key, label)
                .h(px(36.))
                .flex_none()
                .rounded(px(14.))
                .px(px(12.))
                .bg(p.secondary)
                .child(label)
                .when(locked, |d| {
                    d.cursor_default().tab_stop(false).text_color(p.muted)
                })
        };
        let actions = div()
            .flex()
            .flex_none()
            .when(self.main_width() < px(490.), |d| d.flex_wrap())
            .justify_center()
            .items_center()
            .p(px(4.))
            .bg(p.card)
            .occlude()
            .rounded(px(18.))
            .shadow(p.dock_shadow())
            .gap(px(6.))
            .child(
                div()
                    .id("review-count")
                    .role(Role::Status)
                    .aria_label(format!("{} {count}", l.t("Выбрано", "Selected")))
                    .min_w(px(24.))
                    .text_center()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(count.to_string()),
            )
            .when(state.rejecting, |d| {
                d.child(
                    div()
                        .w(px(196.))
                        .when(self.main_width() < px(740.), |d| d.hidden())
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(p.muted)
                        .child(l.t(
                            "Отклонить выбранные предложения?",
                            "Reject selected suggestions?",
                        )),
                )
                .child(button("review-cancel", cancel).when(!locked, |d| {
                    d.hover(|s| s.bg(p.active))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.objects.review.rejecting = false;
                            cx.notify();
                        }))
                }))
            })
            .child(
                (if state.rejecting {
                    p.action_fill(button("review-reject", reject), !locked, true)
                } else {
                    button("review-reject", reject)
                        .text_color(red)
                        .bg(red.opacity(0.11))
                        .when(!locked, |d| d.hover(|s| s.bg(red.opacity(0.19))))
                })
                .when(!locked, |d| {
                    d.on_click(cx.listener(|app, _, _, cx| app.review_submit(true, cx)))
                }),
            )
            .when(!state.rejecting, |d| {
                d.child(
                    p.primary(button("review-accept", submit), !locked)
                        .when(!locked, |d| {
                            d.on_click(cx.listener(|app, _, _, cx| app.review_submit(false, cx)))
                        }),
                )
            });
        Some(self.appearance.observe("review-actions", actions))
    }

    fn review_filter(&self, locked: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let s = &self.objects.review;
        let mut options = vec![(
            String::new(),
            l.t("Все типы", "All types").to_owned(),
            s.rows.len(),
        )];
        for topic in &s.rows {
            let key = topic_type_key(topic);
            if let Some((_, _, count)) = options.iter_mut().find(|(k, _, _)| k == &key) {
                *count += 1;
            } else {
                let title = topic["customType"]
                    .as_str()
                    .unwrap_or_else(|| type_label(&key, l == Language::Ru, true));
                options.push((key, title.to_owned(), 1));
            }
        }
        let index = options
            .iter()
            .position(|(key, _, _)| key == &s.filter)
            .unwrap_or_default();
        self.select_field(
            crate::picker::Select {
                id: "review-filter",
                title: l.t("Тип предложения", "Suggestion type"),
                labels: options
                    .iter()
                    .map(|(_, label, count)| format!("{label} ({count})").into())
                    .collect(),
                selected: index,
                open: s.choosing.then_some(&s.cursor),
                disabled: locked,
                menu_width: 236.,
            },
            |app| Some(&mut app.objects.review.cursor),
            |app, shown| app.objects.review.choosing = shown,
            move |app, i, cx| {
                let review = &mut app.objects.review;
                if review.filter != options[i].0 {
                    review.choose(options[i].0.clone());
                }
                review.choosing = false;
                cx.notify();
            },
            cx,
        )
        .h(px(36.))
        .w(px(220.))
        .min_w(px(110.))
        .max_w_full()
        .flex_shrink(1.)
    }

    fn review_row(
        &self,
        index: usize,
        topic_ix: usize,
        locked: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let s = &self.objects.review;
        let (p, l) = (self.palette, self.lang);
        let topic = &s.rows[topic_ix];
        let title = string(&topic["title"]).to_owned();
        let kind = topic["customType"]
            .as_str()
            .unwrap_or_else(|| type_label(string(&topic["type"]), l == Language::Ru, false));
        let suffix = if topic["existingId"].is_string() {
            format!("{} · {kind}", l.t("Связать", "Link"))
        } else {
            kind.to_owned()
        };
        let mut text = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .min_w_0()
                            .max_w_full()
                            .font_weight(FontWeight::MEDIUM)
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(p.muted)
                            .child(suffix.clone()),
                    ),
            );
        for (i, key) in [
            &topic["description"],
            &topic["evidence"][0]["quote"],
            &topic["noteQuote"],
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(value) = key.as_str().filter(|s| !s.is_empty()) {
                let phrase = match i {
                    0 => value.to_owned(),
                    1 => format!("“{value}”"),
                    _ => format!("{} · “{value}”", l.t("Из заметок", "From notes")),
                };
                text = text.child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(p.muted)
                        .child(phrase),
                );
            }
        }
        let selected = s.selected.contains(&topic_ix);
        let row = p
            .checkbox(
                ("review-row", topic_ix),
                format!("{title} · {suffix}"),
                selected.into(),
                !locked,
            )
            .track_focus(&s.focus[topic_ix])
            .tab_stop(!locked)
            .flex_none()
            .w_full()
            .min_h(px(54.))
            .p(px(12.))
            .gap(px(12.))
            .items_start()
            .justify_start()
            .bg(if selected {
                p.accent.opacity(0.15)
            } else {
                p.panel
            })
            .child(text);
        if locked {
            return row;
        }
        row.hover(move |d| {
            d.bg(if selected {
                p.accent.opacity(0.23)
            } else {
                p.accent.opacity(0.12)
            })
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, e: &MouseDownEvent, win, cx| {
                let s = &mut app.objects.review;
                if let Some(focus) = s.focus.get(topic_ix) {
                    focus.focus(win, cx);
                }
                s.start(index, e.modifiers.shift, true);
                cx.notify();
            }),
        )
        .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
            if !matches!(e, ClickEvent::Mouse(_)) {
                app.objects.review.start(index, e.modifiers().shift, false);
                cx.notify();
            }
        }))
        .on_key_down(cx.listener(move |app, e: &KeyDownEvent, _, cx| {
            if e.keystroke.modifiers.shift && matches!(e.keystroke.key.as_str(), "enter" | "space")
            {
                app.objects.review.start(index, true, false);
                cx.stop_propagation();
                cx.notify();
            }
        }))
    }

    pub fn review_list(&self, cx: &Context<Self>) -> Option<Div> {
        let s = &self.objects.review;
        if s.rows.is_empty() || self.current.as_deref() != Some(&s.entry) || self.tab != Tab::Tasks
        {
            return None;
        }
        let (p, l) = (self.palette, self.lang);
        let locked = s.rejecting || self.review_locked();
        let toggle = if s.all_visible() {
            l.t("Снять выбор", "Clear selection")
        } else {
            l.t("Выбрать все", "Select all")
        };
        let tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(self.review_filter(locked, cx))
            .child(div().flex_1())
            .child(
                p.button("review-select-all", toggle)
                    .h(px(36.))
                    .px(px(12.))
                    .bg(p.panel)
                    .child(toggle)
                    .when(locked, |b| b.cursor_default().opacity(0.5).tab_stop(false))
                    .when(!locked, |b| {
                        b.on_click(cx.listener(|app, _, _, cx| {
                            app.objects.review.toggle_all();
                            cx.notify();
                        }))
                    }),
            )
            .child(div().text_size(px(12.)).text_color(p.muted).child(format!(
                "{} / {}",
                s.selected.len(),
                s.rows.len()
            )));
        let bounds = s.bounds.clone();
        let items = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .on_children_prepainted(move |rows, _, _| {
                *bounds.borrow_mut() = rows;
            })
            .children(
                s.visible
                    .iter()
                    .enumerate()
                    .map(|(i, &topic)| self.review_row(i, topic, locked, cx)),
            )
            .id("review-items")
            .role(Role::Group)
            .aria_label(l.t(
                "Предложения. Проведите мышью для выбора.",
                "Suggestions. Drag to select.",
            ))
            .on_mouse_move(cx.listener(|app, e: &MouseMoveEvent, _, cx| {
                let s = &mut app.objects.review;
                if s.drag.is_some() {
                    s.travel(e);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.objects.review.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.objects.review.drag = None),
            );
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .mt(px(24.))
                .mb(px(24.))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!(
                            "{} · {}",
                            l.t("Предложения ИИ", "AI suggestions"),
                            s.rows.len()
                        )),
                )
                .child(self.appearance.observe("review-tools", tools))
                .child(items)
                .when_some(s.error.clone(), |d, error| {
                    d.child(
                        div()
                            .id("review-error")
                            .role(Role::Alert)
                            .text_size(px(13.))
                            .text_color(rgb(if p.bg.l < 0.5 { 0xff8585 } else { 0xb11b30 }))
                            .child(error),
                    )
                })
                .when(self.review_unsaved(), |d| {
                    d.child(div().text_size(px(12.)).text_color(p.muted).child(l.t(
                        "Сначала сохраните или отмените изменения записи.",
                        "Save or discard your edits first.",
                    )))
                }),
        )
    }
}
