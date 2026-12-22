use super::*;
use std::sync::LazyLock;

pub(super) struct Grid {
    pub(super) handles: Vec<FocusHandle>,
}

impl Grid {
    pub(super) fn new(count: usize, cx: &App) -> Self {
        Self {
            handles: (0..count).map(|_| cx.focus_handle()).collect(),
        }
    }
    fn focus(&self, index: usize, win: &mut Window, cx: &mut App) {
        if let Some(target) = self.handles.get(index) {
            target.focus(win, cx);
        }
    }
    fn navigate(&self, key: &str, count: usize, cols: usize, win: &mut Window, cx: &mut App) {
        let Some(from) = self
            .handles
            .iter()
            .take(count)
            .position(|h| h.is_focused(win))
        else {
            return;
        };
        let next = match key {
            "home" => Some(0),
            "end" => count.checked_sub(1),
            "up" => from.checked_sub(cols),
            "down" => Some(from + cols),
            "left" => from.checked_sub(1),
            "right" => Some(from + 1),
            _ => return,
        };
        if let Some(index) = next.filter(|&n| n < count) {
            self.focus(index, win, cx)
        }
        cx.stop_propagation();
    }
}

impl StyleEdit {
    pub(super) fn choices(&self, cx: &App) -> Vec<usize> {
        static SEARCH: LazyLock<Vec<String>> = LazyLock::new(|| {
            icons::SYMBOLS
                .iter()
                .map(|s| {
                    format!("{} {} {} {}", s.id, s.en, s.ru, s.keywords)
                        .to_lowercase()
                        .replace('ё', "е")
                })
                .collect()
        });
        let filter = normalize_topic_text(self.query.read(cx).value()).replace('ё', "е");
        SEARCH
            .iter()
            .enumerate()
            .filter_map(|(i, name)| name.contains(&filter).then_some(i))
            .collect()
    }
}

impl Resona {
    pub(super) fn style_grid(&self, edit: &StyleEdit, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let width = (f32::from(self.profile.size.width) - 36.).min(454.) - 36.;
        let color_cols = (((width + 4.) / 36.) as usize).clamp(1, COLORS.len());
        let icon_cols = (((width + 4.) / (SIZE + 4.)) as usize).max(1);
        let names = if l == Language::Ru {
            [
                "Цвет приложения",
                "Серый",
                "Красный",
                "Оранжевый",
                "Янтарный",
                "Зелёный",
                "Бирюзовый",
                "Синий",
                "Фиолетовый",
                "Розовый",
            ]
        } else {
            [
                "App accent",
                "Gray",
                "Red",
                "Orange",
                "Amber",
                "Green",
                "Teal",
                "Blue",
                "Purple",
                "Pink",
            ]
        };
        let mut colors = div()
            .id("topic-colors")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .role(Role::Group)
            .aria_label(l.t("Цвет", "Color"))
            .on_key_down(cx.listener(move |app, e: &KeyDownEvent, win, cx| {
                if let Some(Dialog::Style(edit)) = &app.objects.dialog {
                    edit.colors
                        .navigate(&e.keystroke.key, COLORS.len(), color_cols, win, cx);
                }
            }));
        for r in (0..COLORS.len()).step_by(color_cols) {
            let mut row = div().flex().gap(px(4.)).flex_none();
            for i in r..(r + color_cols).min(COLORS.len()) {
                let name = COLORS[i];
                let selected = edit.color == name;
                let color = self.object_color(name);
                row = row.child(
                    p.icon_button(("style-color", i), names[i])
                        .track_focus(&edit.colors.handles[i])
                        .tab_stop(selected)
                        .aria_toggled(selected.into())
                        .h(px(SIZE))
                        .w(px((width + 4.) / color_cols as f32 - 4.))
                        .rounded(px(8.))
                        .child(
                            div()
                                .size(px(29.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(selected, |d| d.border_2().border_color(color))
                                .child(
                                    div()
                                        .size(px(21.))
                                        .rounded_full()
                                        .bg(color)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .when(selected, |d| {
                                            d.child(
                                                icon(include_bytes!("../../../art/Check.svg"), 14.)
                                                    .text_color(p.bg),
                                            )
                                        }),
                                ),
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(Dialog::Style(edit)) = &mut app.objects.dialog {
                                edit.color = name.into()
                            }
                            cx.notify();
                        })),
                );
            }
            colors = colors.child(row);
        }
        let choices = edit.choices(cx);
        let selected = choices
            .iter()
            .position(|&i| icons::SYMBOLS[i].id == edit.symbol)
            .unwrap_or(0);
        let count = choices.len();
        let search = div()
            .id("topic-symbol-search")
            .flex()
            .flex_none()
            .items_center()
            .h(px(SIZE))
            .bg(p.active)
            .rounded(px(9.))
            .gap(px(7.))
            .px(px(10.))
            .child(icon(include_bytes!("../../../art/Search.svg"), 16.).text_color(p.muted))
            .child(div().flex_1().min_w_0().h_full().child(edit.query.clone()))
            .capture_key_down(cx.listener(move |app, e: &KeyDownEvent, win, cx| {
                let Some(Dialog::Style(edit)) = &mut app.objects.dialog else {
                    return;
                };
                match e.keystroke.key.as_str() {
                    "down" if count > 0 => edit.icons.focus(0, win, cx),
                    "enter" => {
                        if let Some(i) = edit.choices(cx).first() {
                            edit.symbol = icons::SYMBOLS[*i].id.into()
                        }
                    }
                    "escape" => {
                        app.close_objects_overlay(win, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }));
        let icons = div();
        #[cfg(test)]
        let icons = {
            let record = self.appearance.bounds_recorder("topic-symbols");
            icons.on_children_prepainted(move |rows, _, _| {
                if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
                    record(&[*first, *last]);
                }
            })
        };
        let mut icons = icons
            .id("topic-symbols")
            .role(Role::Group)
            .aria_label(l.t("Иконка", "Icon"))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .on_key_down(cx.listener(move |app, e: &KeyDownEvent, win, cx| {
                if let Some(Dialog::Style(edit)) = &app.objects.dialog {
                    edit.icons
                        .navigate(&e.keystroke.key, count, icon_cols, win, cx);
                }
            }));
        if choices.is_empty() {
            icons = icons.child(
                div()
                    .text_color(p.muted)
                    .text_center()
                    .child(l.t("Иконок не найдено", "No icons found")),
            )
        }
        let color = self.object_color(&edit.color);
        for (r, chunk) in choices.chunks(icon_cols).enumerate() {
            let mut row = div().flex().flex_none().gap(px(4.));
            for (c, &index) in chunk.iter().enumerate() {
                let entry = &icons::SYMBOLS[index];
                let i = r * icon_cols + c;
                let on = entry.id == edit.symbol;
                row = row.child(
                    p.icon_button(("topic-symbol", index), l.t(entry.ru, entry.en))
                        .track_focus(&edit.icons.handles[i])
                        .tab_stop(selected == i)
                        .aria_toggled(on.into())
                        .h(px(SIZE))
                        .w(px((width + 4.) / icon_cols as f32 - 4.))
                        .rounded(px(8.))
                        .when(on, |d| d.bg(color.opacity(0.18)))
                        .child(icon(entry.data, 18.).text_color(if on { color } else { p.ink }))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(Dialog::Style(edit)) = &mut app.objects.dialog {
                                edit.symbol = entry.id.into()
                            }
                            cx.notify();
                        })),
                );
            }
            icons = icons.child(row);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .flex_none()
            .child(colors)
            .child(search)
            .child(icons)
    }
}
