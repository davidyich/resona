use super::*;
use crate::provider::type_options;
use resona_library::normalize_topic_text;

pub(super) struct Extraction {
    choices: Vec<Choice>,
    features: Option<FocusHandle>,
}

impl Extraction {
    fn targets(&self) -> impl DoubleEndedIterator<Item = (usize, &FocusHandle)> {
        self.choices
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.focus.as_ref().map(|f| (i, f)))
            .chain(self.features.as_ref().map(|f| (self.choices.len(), f)))
    }
}

struct Choice {
    key: String,
    label: String,
    focus: Option<FocusHandle>,
}

fn enabled(p: &Value, key: &str) -> bool {
    if key == "task" {
        p["showTasks"] != false
    } else {
        p["showObjects"] == true
    }
}
fn checked(p: &Value, key: &str) -> bool {
    enabled(p, key) && !list(&p["excludedAnalysisTypes"]).iter().any(|t| t == key)
}

impl Resona {
    fn extraction_choices(&self) -> Vec<(String, String)> {
        let lib = &self.profile.library;
        let mut choices = ["person", "project", "term", "task"]
            .map(|key| {
                (
                    key.to_owned(),
                    type_label(key, self.lang == Language::Ru, true).to_owned(),
                )
            })
            .to_vec();
        let mut used = HashSet::new();
        for name in list(&lib.settings()["topicStyles"])
            .iter()
            .filter_map(|s| s["name"].as_str())
            .chain(
                lib.entries()
                    .into_iter()
                    .flat_map(|e| &e.objects)
                    .filter(|o| o["type"] == "custom")
                    .filter_map(|o| o["customType"].as_str()),
            )
        {
            let key = format!("custom:{}", normalize_topic_text(name));
            if used.insert(key.clone()) {
                choices.push((key, name.into()));
            }
        }
        choices
    }

    pub fn manage_object_types(&mut self, cx: &mut Context<Self>) {
        self.objects.dialog = Some(Dialog::Types);
        cx.notify();
    }

    pub fn object_analysis_settings(&self, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let prefs = self.profile.library.settings();
        let choices = self.extraction_choices();
        let selected = choices
            .iter()
            .filter(|(key, _)| checked(prefs, key))
            .collect::<Vec<_>>();
        let count = selected.len();
        let total = choices.len();
        let caption = if count == 0 {
            l.t("Ничего не выбрано", "None selected").to_owned()
        } else if count == total {
            l.t("Все типы", "All types").to_owned()
        } else if count == 1 {
            selected[0].1.clone()
        } else if l == Language::Ru {
            format!("Выбрано {count} из {total}")
        } else {
            format!("{count} of {total} selected")
        };
        let title = l.t("Что извлекать", "What to extract");
        let text = if !enabled(prefs, "task") || !enabled(prefs, "person") {
            l.t(
                "Чтобы выбрать недоступные типы, включите их разделы.",
                "Enable hidden sections to select their types.",
            )
        } else if count == 0 {
            l.t(
                "Без выбранных типов останется только выжимка.",
                "With no types selected, you’ll get just the summary.",
            )
        } else {
            l.t("Выбор действует со следующего анализа. Сохранённые объекты останутся в библиотеке.","Applies to future analyses. Saved objects stay in your library.")
        };
        let narrow = self.profile.size.width < px(760.);
        let open = matches!(self.objects.dialog, Some(Dialog::Extraction(_)));
        let anchor = self.objects.extraction_anchor.clone();
        let focus = self
            .objects
            .extraction_focus
            .get_or_init(|| cx.focus_handle());
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .map(|d| {
                        if narrow {
                            d.flex_col()
                        } else {
                            d.items_center()
                        }
                    })
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .flex_col()
                            .gap(px(3.))
                            .when(!narrow, |d| d.flex_1())
                            .child(title)
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.muted)
                                    .child(text),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .max_w_full()
                            .on_children_prepainted(move |children, _, _| {
                                if let Some(bounds) = children.first() {
                                    anchor.set(*bounds);
                                }
                            })
                            .child(
                                p.button("analysis-type-picker", title)
                                    .track_focus(focus)
                                    .aria_expanded(open)
                                    .aria_value(caption.clone())
                                    .h(px(34.))
                                    .flex_none()
                                    .max_w_full()
                                    .px(px(10.))
                                    .gap(px(8.))
                                    .when(!narrow, |d| d.max_w(px(204.)))
                                    .bg(p.secondary)
                                    .child(div().min_w_0().truncate().child(caption))
                                    .child(crate::picker::chevron(open, p.muted))
                                    .on_click(cx.listener(|app, _, win, cx| {
                                        app.open_extraction(false, win, cx)
                                    }))
                                    .on_key_down(cx.listener(|app, e: &KeyDownEvent, win, cx| {
                                        if matches!(e.keystroke.key.as_str(), "up" | "down") {
                                            app.open_extraction(e.keystroke.key == "up", win, cx);
                                            win.prevent_default();
                                            cx.stop_propagation();
                                        }
                                    })),
                            ),
                    ),
            )
            .when(prefs["showObjects"] == true, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(l.t("Типы объектов", "Object types"))
                        .child(
                            p.secondary_button(
                                "analysis-types",
                                l.t("Настроить типы объектов", "Customize object types"),
                            )
                            .px(px(12.))
                            .h(px(34.))
                            .child(l.t("Настроить", "Customize"))
                            .on_click(cx.listener(|app, _, _, cx| app.manage_object_types(cx))),
                        ),
                )
            })
    }

    pub(super) fn open_extraction(&mut self, last: bool, win: &mut Window, cx: &mut Context<Self>) {
        let prefs = self.profile.library.settings();
        let choices = self
            .extraction_choices()
            .into_iter()
            .map(|(key, label)| {
                let focus = enabled(prefs, &key).then(|| cx.focus_handle());
                Choice { key, label, focus }
            })
            .collect::<Vec<_>>();
        let state = Extraction {
            features: choices
                .iter()
                .any(|t| t.focus.is_none())
                .then(|| cx.focus_handle()),
            choices,
        };
        let mut available = state.targets();
        if let Some((index, first)) = if last {
            available.next_back()
        } else {
            available.next()
        } {
            first.focus(win, cx);
            self.objects.dialog_scroll.scroll_to_item(index);
        }
        drop(available);
        self.objects.dialog = Some(Dialog::Extraction(state));
        cx.notify();
    }

    pub(super) fn toggle_extraction(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Dialog::Extraction(state)) = &self.objects.dialog else {
            return;
        };
        let Some(t) = state.choices.get(index) else {
            return;
        };
        let prefs = self.profile.library.settings();
        if !enabled(prefs, &t.key) {
            return;
        }
        let mut keys = list(&prefs["excludedAnalysisTypes"]).to_vec();
        if checked(prefs, &t.key) {
            keys.push(t.key.clone().into())
        } else {
            keys.retain(|v| v != &t.key)
        }
        if let Err(e) = self
            .profile
            .library
            .update_settings(json!({"excludedAnalysisTypes":keys}))
        {
            self.object_error(e)
        }
        cx.notify();
    }

    pub(super) fn extraction_popup(
        &self,
        state: &Extraction,
        cx: &Context<Self>,
    ) -> crate::picker::Panel {
        let (l, p) = (self.lang, self.palette);
        let prefs = self.profile.library.settings();
        let title = l.t("Что извлекать", "What to extract");
        let mut rows = crate::picker::ExitRows::default();
        let mut panel = div()
            .id("analysis-types-menu")
            .role(Role::Group)
            .aria_label(title)
            .w(px(264.))
            .flex()
            .flex_col()
            .p(px(4.))
            .rounded(px(13.))
            .gap(px(2.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        app.close_objects_overlay(win, cx);
                    }
                    "home" | "end" | "up" | "down" => {
                        let Some(Dialog::Extraction(state)) = &app.objects.dialog else {
                            return;
                        };
                        let choices = state.targets().collect::<Vec<_>>();
                        let n = choices.len();
                        let Some(from) =
                            choices.iter().position(|(_, focus)| focus.is_focused(win))
                        else {
                            return;
                        };
                        let next = match event.keystroke.key.as_str() {
                            "home" => 0,
                            "end" => n - 1,
                            "up" => (from + n - 1) % n,
                            _ => (from + 1) % n,
                        };
                        choices[next].1.focus(win, cx);
                        app.objects.dialog_scroll.scroll_to_item(choices[next].0);
                        cx.notify();
                    }
                    "tab" => {
                        app.close_objects_overlay(win, cx);
                        if event.keystroke.modifiers.shift {
                            win.focus_prev(cx)
                        } else {
                            win.focus_next(cx)
                        }
                    }
                    _ => return,
                }
                win.prevent_default();
                cx.stop_propagation();
            }));
        for (i, t) in state.choices.iter().enumerate() {
            let on = checked(prefs, &t.key);
            let enabled = t.focus.is_some();
            let (glyph, color) = self.type_glyph(&t.key);
            let name = t.label.clone();
            let row = rows.row(
                type_options::control(p, ("extract", i), name.clone(), on, enabled),
                move |row| {
                    type_options::face(
                        p,
                        row,
                        name.clone(),
                        icon(glyph, 16.)
                            .text_color(color)
                            .when(!enabled, |g| g.opacity(0.55)),
                        on,
                    )
                },
            );
            panel = panel.child(if let Some(focus) = &t.focus {
                row.track_focus(focus)
                    .tab_stop(false)
                    .on_click(cx.listener(move |app, _, _, cx| app.toggle_extraction(i, cx)))
            } else {
                row
            });
        }
        if let Some(focus) = &state.features {
            let label = l.t("Настроить функции", "Manage features");
            panel = panel.child(
                p.button("extraction-features", label)
                    .track_focus(focus)
                    .tab_stop(false)
                    .flex_none()
                    .h(px(34.))
                    .map(|button| rows.row(button, move |button| button.child(label)))
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_objects_overlay(win, cx);
                        app.open_settings(crate::settings::Tab::Features, cx);
                    })),
            );
        }
        crate::picker::Panel::new(panel)
            .at(self.objects.extraction_anchor.clone())
            .align_right()
            .track(
                &self.objects.dialog_scroll,
                &self.objects.panel_scrollbar,
                p.ink,
            )
            .exit_rows(rows)
    }
}
