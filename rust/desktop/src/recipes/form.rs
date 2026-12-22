use super::{Recipe, Resona, Value, json, now};
use crate::{
    editor::{Editor, EditorEvent},
    objects::picker::{Menu, OptionIcon, OptionRow, Picker},
    scrollbar::Scrollbar,
    settings::ACTION_HEIGHT,
    style::Language,
};
use gpui::{prelude::*, *};
use uuid::Uuid;

pub(super) struct Draft {
    original: Option<Value>,
    config: Recipe,
    title: Entity<Editor>,
    prompt: Entity<Editor>,
    days: Entity<Editor>,
    time: Entity<Editor>,
    relative: FocusHandle,
    sources: Picker,
    repeat: Picker,
    weekday: Picker,
    pub(super) dialog: FocusHandle,
    pub(super) close: FocusHandle,
    cancel: FocusHandle,
    apply: FocusHandle,
    pub(super) origin: Option<FocusHandle>,
    pub(super) scroll: ScrollHandle,
    pub(super) scrollbar: Scrollbar,
    focus_subscriptions: Vec<Subscription>,
}

impl super::Schedule {
    pub(super) fn close(&mut self, win: &mut Window, cx: &mut Context<Resona>) {
        let origin = self.draft.as_ref().and_then(|form| form.origin.clone());
        if self.dismiss() {
            if let Some(focus) = origin {
                focus.focus(win, cx);
            }
            cx.notify();
        }
    }

    pub(crate) fn back(&mut self, win: &mut Window, cx: &mut Context<Resona>) {
        if self
            .draft
            .as_mut()
            .is_some_and(|draft| draft.close_picker(win, cx))
        {
            return;
        }
        self.close(win, cx);
    }
}

impl Draft {
    fn close_picker(&mut self, win: &mut Window, cx: &mut Context<Resona>) -> bool {
        [&mut self.sources, &mut self.repeat, &mut self.weekday]
            .into_iter()
            .any(|picker| picker.handle_navigation(false, win, cx))
    }

    pub fn existing(&self) -> bool {
        self.original.is_some()
    }
    fn new(
        original: Option<Value>,
        l: Language,
        cx: &mut Context<Resona>,
    ) -> serde_json::Result<Self> {
        let config: Recipe = if let Some(value) = original.clone() {
            serde_json::from_value(value)?
        } else {
            Recipe {
                id: Uuid::new_v4().to_string(),
                title: l.t("Новый рецепт", "New recipe").into(),
                prompt: l
                    .t(
                        "Подготовь документ по материалам за выбранный период.",
                        "Prepare a document using sources from the selected period.",
                    )
                    .into(),
                types: vec!["meeting".into(), "note".into(), "task".into()],
                range: "relative".into(),
                days: 7,
                from: String::new(),
                to: String::new(),
                repeat: "manual".into(),
                time: "18:00".into(),
                weekday: 5,
                since: now(),
            }
        };
        let mut field = |value: &str, title: &'static str, multiline: bool, clock: bool| {
            let field = cx.new(|cx| {
                let editor = Editor::new(
                    value.into(),
                    if clock { "18:00" } else { "" }.into(),
                    multiline,
                    cx,
                )
                .label(title);
                if clock { editor.clock() } else { editor }
            });
            cx.subscribe(&field, |_, _, event, cx| {
                if matches!(event, EditorEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            field
        };
        Ok(Self {
            title: field(&config.title, l.t("Название", "Name"), false, false),
            prompt: field(
                &config.prompt,
                l.t("Инструкция", "Instruction"),
                true,
                false,
            ),
            days: field(
                &config.days.to_string(),
                l.t("Количество дней", "Number of days"),
                false,
                false,
            ),
            time: field(
                &config.time,
                l.t("Местное время", "Local time"),
                false,
                true,
            ),
            relative: cx.focus_handle(),
            sources: Picker::new(cx).modal(),
            repeat: Picker::new(cx).modal(),
            weekday: Picker::new(cx).modal(),
            dialog: cx.focus_handle(),
            close: cx.focus_handle(),
            cancel: cx.focus_handle(),
            apply: cx.focus_handle(),
            origin: None,
            scroll: ScrollHandle::new(),
            scrollbar: Scrollbar::default(),
            focus_subscriptions: Vec::new(),
            config,
            original,
        })
    }

    fn value(&self, cx: &App) -> Recipe {
        let mut item = self.config.clone();
        item.title = self.title.read(cx).value().trim().into();
        item.prompt = self.prompt.read(cx).value().into();
        if item.range == "relative" {
            item.days = self.days.read(cx).value().parse().unwrap_or(0);
        }
        item.time = self.time.read(cx).value().into();
        item
    }
}

impl Resona {
    pub(crate) fn edit_recipe(
        &mut self,
        position: Option<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let original = position.and_then(|i| self.saved_recipes().get(i)).cloned();
        match Draft::new(original, self.lang, cx) {
            Ok(mut form) => {
                form.origin = win.focused(cx);
                for (focus, index) in [
                    (form.prompt.focus_handle(cx), 0),
                    (form.sources.trigger().clone(), 1),
                    (form.repeat.trigger().clone(), 1),
                    (form.weekday.trigger().clone(), 2),
                    (form.time.focus_handle(cx), 2),
                    (form.relative.clone(), 2),
                ] {
                    let scroll = form.scroll.clone();
                    form.focus_subscriptions
                        .push(cx.on_focus(&focus, win, move |_, win, _| {
                            scroll.scroll_to_item(index);
                            win.refresh();
                        }));
                }
                form.time.update(cx, |time, cx| {
                    time.place_caret(time.value().len(), win, cx);
                });
                form.title.focus_handle(cx).focus(win, cx);
                form.title
                    .update(cx, |title, cx| title.select_all_text(win, cx));
                self.schedule.draft = Some(form);
            }
            Err(err) => self.error = Some(err.to_string()),
        }
        cx.notify();
    }

    fn commit_recipe(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.schedule.draft.as_ref() else {
            return;
        };
        let mut item = form.value(cx);
        if !item.valid() {
            return;
        }
        let focus = form.origin.clone().unwrap_or_else(|| self.focus.clone());
        let mut next = self.saved_recipes().to_vec();
        if let Some(old) = &form.original {
            let Some(i) = next.iter().position(|v| v == old) else {
                self.error = Some(
                    self.lang
                        .t(
                            "Рецепт изменился. Откройте его заново.",
                            "Recipe changed. Reopen it.",
                        )
                        .into(),
                );
                cx.notify();
                return;
            };
            if old["repeat"] != item.repeat
                || old["time"] != item.time
                || old["weekday"] != item.weekday
            {
                item.since = now();
            }
            next[i] = json!(item);
        } else {
            item.since = now();
            next.push(json!(item));
        }
        self.save_recipes(next, cx);
        if self.schedule.draft.is_none() {
            focus.focus(win, cx);
        }
    }

    pub(super) fn recipe_fields(
        &self,
        body: Stateful<Div>,
        form: &Draft,
        width: Pixels,
        cx: &Context<Self>,
    ) -> (Div, Stateful<Div>) {
        let l = self.lang;
        let p = self.palette;
        let narrow = width < px(420.);
        let field = |name, label, editor: &Entity<Editor>, height| {
            labeled(label, p).child(
                self.appearance.observe(
                    name,
                    div().child(
                        div()
                            .h(px(height))
                            .min_w_0()
                            .px(px(10.))
                            .when(height > ACTION_HEIGHT, |surface| surface.py(px(8.)))
                            .rounded(px(9.))
                            .bg(p.active)
                            .hover(|style| style.bg(p.field_hover()))
                            .child(editor.clone()),
                    ),
                ),
            )
        };
        let config = &form.config;
        let mut types = vec![
            ("meeting", l.t("Встречи", "Meetings")),
            ("note", l.t("Заметки", "Notes")),
            ("task", l.t("Задачи", "Tasks")),
            ("person", l.t("Люди", "People")),
            ("project", l.t("Проекты", "Projects")),
            ("term", l.t("Термины", "Terms")),
            ("fact", l.t("Факты", "Facts")),
            ("file", l.t("Файлы", "Files")),
            ("link", l.t("Ссылки", "Links")),
            ("custom", l.t("Все свои типы", "All custom types")),
        ]
        .into_iter()
        .map(|(key, label)| (key.to_owned(), label.to_owned()))
        .collect::<Vec<_>>();
        for ty in resona_library::objects::type_catalog(&self.profile.library) {
            if ty.key.starts_with("custom:") {
                types.push((ty.key, ty.label));
            }
        }
        let mut removed = false;
        for key in &config.types {
            if let Some(name) = key.strip_prefix("custom:")
                && !types.iter().any(|(known, _)| known == key)
            {
                removed = true;
                types.push((
                    key.clone(),
                    format!("{}{name}", l.t("Удалённый тип: ", "Removed type: ")),
                ));
            }
        }
        let title = l.t("Типы данных", "Data types");
        let choices = recipe_picker(
            &form.sources,
            "recipe-source-trigger",
            "recipe-source-options",
            title,
            types
                .into_iter()
                .map(|(key, label)| {
                    let glyph = match key.as_str() {
                        "meeting" => (include_bytes!("../../art/Video.svg").as_slice(), p.accent),
                        "note" => (include_bytes!("../../art/Mic.svg").as_slice(), p.accent),
                        _ => self.type_glyph(&key),
                    };
                    OptionRow {
                        selected: config.types.contains(&key),
                        key,
                        label,
                        glyph: Some(OptionIcon::new(glyph, 16.)),
                    }
                })
                .collect(),
            true,
            self,
            cx,
            |app| app.schedule.draft.as_mut().map(|form| &mut form.sources),
            |app, key, _, _| {
                if let Some(form) = &mut app.schedule.draft {
                    let types = &mut form.config.types;
                    if types.iter().any(|item| item == key) {
                        types.retain(|item| item != key);
                    } else if types.len() < 200 {
                        types.push(key.into());
                    }
                }
            },
        );
        let sources = labeled(title, p).child(
            self.appearance
                .observe("recipe-source-trigger", div().child(choices)),
        );
        let guidance = div().flex().flex_col().gap(px(4.)).child(hint(
                l.t(
                    "Для объектов важна дата записи. Рецепт не учитывает диктовки и результаты других рецептов.",
                    "Objects use the recording date. Dictations and outputs from other recipes are excluded.",
                ),
                p,
            ))
            .when(removed, |group| {
                group.child(hint(
                    l.t(
                        "Выберите актуальный тип данных и снимите удалённый фильтр.",
                        "Choose a current data type and remove the deleted filter.",
                    ),
                    p,
                ))
            });

        let basics = div()
            .flex()
            .gap(px(12.))
            .child(
                field(
                    "recipe-name",
                    l.t("Название", "Name"),
                    &form.title,
                    ACTION_HEIGHT,
                )
                .flex_1(),
            )
            .when(config.range == "relative", |row| {
                row.child(
                    field(
                        "recipe-days",
                        l.t("Последние дни", "Recent days"),
                        &form.days,
                        ACTION_HEIGHT,
                    )
                    .w(px(128.))
                    .flex_none(),
                )
            });

        let schedule = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(17.))
            .bg(p.active);
        let mut body = body.flex().flex_col().gap(px(16.)).child(
            field(
                "recipe-instruction",
                l.t("Инструкция", "Instruction"),
                &form.prompt,
                76.,
            )
            .flex_none(),
        );
        if config.range == "fixed" {
            let date = |value: &str| {
                value.parse::<jiff::civil::Date>().map_or_else(
                    |_| value.to_owned(),
                    |date| date.strftime(l.t("%d.%m.%Y", "%b %d, %Y")).to_string(),
                )
            };
            let switch = l.t("Перейти на последние дни", "Switch to recent days");
            body = body.child(sources.flex_none().child(guidance)).child(schedule.flex_none()
                .child(format!(
                    "{} · {} – {}",
                    l.t("Сохранённый период", "Saved period"),
                    date(&config.from),
                    date(&config.to),
                ))
                .child(hint(
                    l.t(
                        "Этот рецепт запускается вручную. Чтобы настроить повтор, замените даты последними днями.",
                        "Run this recipe manually, or switch to recent days to set up a schedule.",
                    ),
                    p,
                ))
                .child(self.appearance.observe(
                    "recipe-relative",
                    div().child(p.button("recipe-relative", switch)
                        .track_focus(&form.relative)
                        .h(px(ACTION_HEIGHT))
                        .px(px(10.))
                        .bg(p.active)
                        .child(switch)
                        .on_click(cx.listener(|app, _, win, cx| {
                            if let Some(form) = &mut app.schedule.draft {
                                form.config.range = "relative".into();
                                form.config.from.clear();
                                form.config.to.clear();
                                form.days.focus_handle(cx).focus(win, cx);
                                form.scroll.set_offset(Point::default());
                                cx.notify();
                            }
                        })),
                ))));
        } else {
            let repeat_label = l.t("Повторять", "Repeat");
            let repeat = recipe_picker(
                &form.repeat,
                "recipe-repeat-trigger",
                "recipe-repeat-options",
                repeat_label,
                [
                    ("manual", l.t("Только вручную", "Manual only")),
                    ("daily", l.t("Каждый день", "Daily")),
                    ("weekly", l.t("Каждую неделю", "Weekly")),
                ]
                .into_iter()
                .map(|(key, label)| OptionRow {
                    key: key.into(),
                    label: label.into(),
                    selected: config.repeat == key,
                    glyph: None,
                })
                .collect(),
                false,
                self,
                cx,
                |app| app.schedule.draft.as_mut().map(|form| &mut form.repeat),
                |app, key, _, cx| {
                    if let Some(form) = &mut app.schedule.draft {
                        form.config.repeat = key.into();
                        if key == "manual" && !valid_time(form.time.read(cx).value()) {
                            form.time
                                .update(cx, |time, cx| time.set_value("18:00".into(), cx));
                        }
                    }
                },
            );
            let weekday_label = l.t("День недели", "Weekday");
            let rows = [1u8, 2, 3, 4, 5, 6, 0].into_iter().map(|day| OptionRow {
                key: day.to_string(),
                label: match l {
                    Language::Ru => [
                        "Воскресенье",
                        "Понедельник",
                        "Вторник",
                        "Среда",
                        "Четверг",
                        "Пятница",
                        "Суббота",
                    ],
                    Language::En => [
                        "Sunday",
                        "Monday",
                        "Tuesday",
                        "Wednesday",
                        "Thursday",
                        "Friday",
                        "Saturday",
                    ],
                }[usize::from(day)]
                .into(),
                glyph: None,
                selected: config.weekday == day,
            });
            let fields = div()
                .flex()
                .gap(px(12.))
                .when(narrow, |row| row.flex_col())
                .child(sources.flex_1().min_w_0())
                .child(
                    labeled(repeat_label, p).flex_1().child(
                        self.appearance
                            .observe("recipe-repeat-trigger", div().child(repeat)),
                    ),
                );
            body = body.child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(8.))
                    .child(fields)
                    .child(guidance),
            );
            if config.repeat != "manual" {
                let timing = div()
                    .flex()
                    .gap(px(12.))
                    .when(narrow, |row| row.flex_col())
                    .when(config.repeat == "weekly", |row| {
                        let weekday = recipe_picker(
                            &form.weekday,
                            "recipe-weekday-trigger",
                            "recipe-weekday-options",
                            weekday_label,
                            rows.collect(),
                            false,
                            self,
                            cx,
                            |app| app.schedule.draft.as_mut().map(|form| &mut form.weekday),
                            |app, key, _, _| {
                                if let Some(form) = &mut app.schedule.draft
                                    && let Ok(day) = key.parse()
                                {
                                    form.config.weekday = day;
                                }
                            },
                        );
                        row.child(
                            labeled(weekday_label, p).flex_1().child(
                                self.appearance
                                    .observe("recipe-weekday-trigger", div().child(weekday)),
                            ),
                        )
                    })
                    .child(
                        field(
                            "recipe-time",
                            l.t("Местное время", "Local time"),
                            &form.time,
                            ACTION_HEIGHT,
                        )
                        .flex_1(),
                    );
                body = body.child(schedule.flex_none().child(timing).child(hint(l.t(
                    "Расписание работает, пока Resona открыта. При запуске приложение обработает последний пропущенный период.",
                    "Schedules run while Resona is open. When you reopen it, it catches up on the latest missed period.",
                ), p)));
            }
        }
        (basics.flex_1().min_w_0(), body)
    }

    pub(super) fn recipe_actions(&self, form: &Draft, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let item = form.value(cx);
        let enabled = item.valid();
        let cancel = l.t("Отменить", "Cancel");
        let done = l.t("Готово", "Done");
        let issue = if item.title.is_empty() {
            l.t("Добавьте название рецепта.", "Add a recipe name.")
        } else if item.title.encode_utf16().count() > 120 {
            l.t(
                "Название должно содержать не больше 120 символов.",
                "Use up to 120 characters in the name.",
            )
        } else if item.prompt.trim().is_empty() {
            l.t("Добавьте инструкцию.", "Add an instruction.")
        } else if item.prompt.encode_utf16().count() > 6000 {
            l.t(
                "Инструкция должна содержать не больше 6000 символов.",
                "Use up to 6000 characters in the instruction.",
            )
        } else if item.types.is_empty() {
            l.t(
                "Выберите хотя бы один тип данных.",
                "Choose at least one data type.",
            )
        } else if !(1..=366).contains(&item.days) {
            l.t(
                "Укажите от 1 до 366 дней.",
                "Choose between 1 and 366 days.",
            )
        } else if !valid_time(&item.time) {
            l.t("Укажите время в формате ЧЧ:ММ.", "Enter time as HH:MM.")
        } else {
            l.t(
                "Проверьте источники, период и расписание.",
                "Check the sources, dates and schedule.",
            )
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(!enabled, |footer| {
                footer.child(
                    div()
                        .id("recipe-issue")
                        .role(Role::Alert)
                        .text_color(p.muted)
                        .child(issue),
                )
            })
            .child(
                self.appearance.observe(
                    "recipe-actions",
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            p.button("cancel-recipe", cancel)
                                .track_focus(&form.cancel)
                                .h(px(ACTION_HEIGHT))
                                .px(px(14.))
                                .bg(p.active)
                                .child(cancel)
                                .on_click(
                                    cx.listener(|app, _, win, cx| app.schedule.close(win, cx)),
                                ),
                        )
                        .child(
                            p.primary(
                                p.control("apply-recipe", done).track_focus(&form.apply),
                                enabled,
                            )
                            .h(px(ACTION_HEIGHT))
                            .px(px(14.))
                            .child(done)
                            .when(enabled, |button| {
                                button.on_click(
                                    cx.listener(|app, _, win, cx| app.commit_recipe(win, cx)),
                                )
                            }),
                        ),
                ),
            )
    }

    pub(super) fn recipe_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" => self.schedule.back(win, cx),
            "tab" => {
                let Some(form) = &self.schedule.draft else {
                    return;
                };
                if form.sources.is_open() || form.repeat.is_open() || form.weekday.is_open() {
                    return;
                }
                let last = if form.value(cx).valid() {
                    &form.apply
                } else {
                    &form.cancel
                };
                if event.keystroke.modifiers.shift {
                    if form.title.focus_handle(cx).is_focused(win) {
                        last.focus(win, cx);
                    } else {
                        win.focus_prev(cx);
                    }
                } else if last.is_focused(win) {
                    form.title.focus_handle(cx).focus(win, cx);
                } else {
                    win.focus_next(cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn labeled(label: &'static str, p: crate::style::Palette) -> Div {
    div().flex().flex_col().min_w_0().gap(px(8.)).child(
        div()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.ink)
            .child(label),
    )
}

fn hint(text: &'static str, p: crate::style::Palette) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(p.muted)
        .child(text)
}

fn valid_time(time: &str) -> bool {
    matches!(
        time.as_bytes(),
        [b'0'..=b'1', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
            | [b'2', b'0'..=b'3', b':', b'0'..=b'5', b'0'..=b'9']
    )
}

fn recipe_picker(
    picker: &Picker,
    trigger_id: &'static str,
    menu_id: &'static str,
    title: &'static str,
    rows: Vec<OptionRow>,
    multiple: bool,
    app: &Resona,
    cx: &Context<Resona>,
    state: impl Fn(&mut Resona) -> Option<&mut Picker> + Copy + 'static,
    choose: impl Fn(&mut Resona, &str, &mut Window, &mut Context<Resona>) + Copy + 'static,
) -> Div {
    let p = app.palette;
    let selected = rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let selected = if selected.is_empty() {
        app.lang.t("Выбрать…", "Choose…").to_owned()
    } else {
        selected
    };
    picker.render(
        p.control(trigger_id, title)
            .role(Role::ComboBox)
            .aria_value(selected.clone())
            .h(px(ACTION_HEIGHT))
            .w_full()
            .px(px(10.))
            .bg(p.active)
            .hover(|style| style.bg(p.field_hover()))
            .child(div().flex_1().min_w_0().truncate().child(selected))
            .child(crate::picker::chevron(picker.is_open(), p.muted)),
        Menu {
            id: menu_id,
            label: title,
            height: px(ACTION_HEIGHT),
            multiple,
            rows,
        },
        app,
        cx,
        state,
        choose,
    )
}
#[cfg(all(test, windows))]
fn check_source_picker(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> anyhow::Result<()> {
    use crate::objects::test_click as click;
    use anyhow::{Context as _, ensure};

    root.update(cx, |app, cx| app.edit_recipe(None, win, cx));
    win.draw(cx).clear(cx);
    let bounds = |name, index, cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds(name, index)
            .context(name)
    };
    let reveal = |index, win: &mut Window, cx: &mut App| -> anyhow::Result<()> {
        root.read(cx)
            .schedule
            .draft
            .as_ref()
            .context("missing recipe editor")?
            .scroll
            .scroll_to_item(index);
        win.draw(cx).clear(cx);
        Ok(())
    };
    let height = bounds("recipe-source-trigger", 0, cx)?.size.height;
    ensure!(height == px(ACTION_HEIGHT));
    for (name, index) in [
        ("recipe-actions", 1),
        ("recipe-name", 0),
        ("recipe-days", 0),
    ] {
        ensure!(bounds(name, index, cx)?.size.height == height);
    }
    let offset = |cx: &App| -> anyhow::Result<Pixels> {
        Ok(bounds("recipe-actions", 1, cx)?.top() - bounds("recipe-source-trigger", 0, cx)?.top())
    };
    reveal(1, win, cx)?;
    ensure!(bounds("recipe-actions", 1, cx)?.bottom() <= win.viewport_size().height);
    let before = offset(cx)?;
    click(root, "recipe-source-trigger", 0, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(
        offset(cx)? == before,
        "source picker changed recipe form layout"
    );
    let menu = bounds("recipe-source-options", 0, cx)?;
    ensure!(menu.top() >= px(0.) && menu.bottom() <= win.viewport_size().height);
    let press = |key, win: &mut Window, cx: &mut App| -> anyhow::Result<()> {
        let keystroke = Keystroke::parse(key)?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        Ok(())
    };
    for key in ["down", "space", "end", "space"] {
        press(key, win, cx)?;
    }
    let schedule = &root.read(cx).schedule;
    let draft = schedule.draft.as_ref().context("missing recipe draft")?;
    ensure!(draft.sources.is_open());
    ensure!(draft.config.types == ["meeting", "task", "custom"]);
    ensure!(win.dispatch_keystroke(Keystroke::parse("alt-left")?, cx));
    win.draw(cx).clear(cx);
    let draft = root
        .read(cx)
        .schedule
        .draft
        .as_ref()
        .context("Back lost recipe draft")?;
    ensure!(!draft.sources.is_open() && draft.config.types == ["meeting", "task", "custom"]);
    click(root, "recipe-source-trigger", 0, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    win.draw(cx).clear(cx);
    ensure!(
        !root
            .read(cx)
            .schedule
            .draft
            .as_ref()
            .context("Escape lost recipe draft")?
            .sources
            .is_open()
    );
    reveal(1, win, cx)?;
    click(root, "recipe-repeat-trigger", 0, win, cx)?;
    let repeat = root
        .read(cx)
        .schedule
        .draft
        .as_ref()
        .context("missing schedule")?;
    ensure!(repeat.repeat.is_open());
    press("end", win, cx)?;
    press("enter", win, cx)?;
    reveal(2, win, cx)?;
    let repeat = root
        .read(cx)
        .schedule
        .draft
        .as_ref()
        .context("lost schedule")?;
    ensure!(repeat.config.repeat == "weekly" && repeat.repeat.trigger().is_focused(win));
    let repeat_bounds = bounds("recipe-repeat-trigger", 0, cx)?;
    let source = bounds("recipe-source-trigger", 0, cx)?;
    let weekday = bounds("recipe-weekday-trigger", 0, cx)?;
    let time = bounds("recipe-time", 0, cx)?;
    ensure!(source.top() == repeat_bounds.top() && source.right() < repeat_bounds.left());
    ensure!(weekday.top() > repeat_bounds.bottom() && weekday.top() == time.top());
    ensure!(weekday.size.height == height && time.size.height == height);
    ensure!(bounds("recipe-name", 0, cx)?.top() == bounds("recipe-days", 0, cx)?.top());
    click(root, "recipe-weekday-trigger", 0, win, cx)?;
    let position = point(px(4.), px(4.));
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    let draft = root
        .read(cx)
        .schedule
        .draft
        .as_ref()
        .context("outside click closed the editor")?;
    ensure!(!draft.weekday.is_open() && draft.weekday.trigger().is_focused(win));
    ensure!(bounds("recipe-repeat-trigger", 0, cx)?.size == repeat_bounds.size);
    click(root, "recipe-weekday-trigger", 0, win, cx)?;
    press("home", win, cx)?;
    press("enter", win, cx)?;
    click(root, "recipe-actions", 1, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(!root.read(cx).schedule.open());
    ensure!(root.read(cx).saved_recipes()[0]["types"] == json!(["meeting", "task", "custom"]));
    ensure!(root.read(cx).saved_recipes()[0]["repeat"] == "weekly");
    ensure!(root.read(cx).saved_recipes()[0]["weekday"] == 1);
    #[cfg(feature = "gpu-probe")]
    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
        let dir = std::path::PathBuf::from(dir);
        let app = root.read(cx);
        let original_lang = app.lang;
        let prefs = app.profile.library.settings();
        let original_appearance = json!({"theme":prefs["theme"], "glass":prefs["glass"]});
        for lang in [Language::En, Language::Ru] {
            for theme in ["light", "dark"] {
                for glass in [false, true] {
                    root.update(cx, |app, cx| {
                        app.lang = lang;
                        app.save_setting(json!({"theme":theme, "glass":glass}), cx);
                        app.edit_recipe(Some(0), win, cx);
                    });
                    win.draw(cx).clear(cx);
                    if !resona_platform::preferences::current().reduce_motion {
                        std::thread::sleep(std::time::Duration::from_millis(220));
                        win.draw(cx).clear(cx);
                    }
                    let name = format!("recipe-{}-{theme}-{glass}", lang.code());
                    win.render_to_image()?
                        .save(dir.join(format!("{name}.png")))?;
                    reveal(2, win, cx)?;
                    win.render_to_image()?
                        .save(dir.join(format!("{name}-schedule.png")))?;
                    reveal(1, win, cx)?;
                    click(root, "recipe-source-trigger", 0, win, cx)?;
                    ensure!(
                        root.read(cx)
                            .schedule
                            .draft
                            .as_ref()
                            .is_some_and(|form| form.sources.is_open())
                    );
                    win.render_to_image()?
                        .save(dir.join(format!("{name}-sources.png")))?;
                    root.update(cx, |app, cx| app.schedule.close(win, cx));
                    win.draw(cx).clear(cx);
                }
            }
        }
        root.update(cx, |app, cx| {
            app.lang = original_lang;
            app.save_setting(original_appearance, cx);
        });
        win.draw(cx).clear(cx);
    }
    let mut fixed = root.read(cx).saved_recipes()[0].clone();
    fixed["range"] = json!("fixed");
    fixed["from"] = json!("2026-03-01");
    fixed["to"] = json!("2026-03-15");
    fixed["repeat"] = json!("manual");
    root.update(cx, |app, cx| {
        app.profile
            .library
            .update_settings(json!({"recipes":[fixed]}))?;
        app.edit_recipe(Some(0), win, cx);
        anyhow::Ok(())
    })?;
    reveal(2, win, cx)?;
    click(root, "recipe-actions", 1, win, cx)?;
    let saved = &root.read(cx).saved_recipes()[0];
    ensure!(saved["from"] == "2026-03-01" && saved["to"] == "2026-03-15");
    root.update(cx, |app, cx| app.edit_recipe(Some(0), win, cx));
    win.draw(cx).clear(cx);
    reveal(2, win, cx)?;
    click(root, "recipe-relative", 0, win, cx)?;
    click(root, "recipe-actions", 1, win, cx)?;
    let converted = &root.read(cx).saved_recipes()[0];
    ensure!(converted["range"] == "relative" && converted["from"] == "" && converted["to"] == "");
    Ok(())
}

#[cfg(all(test, windows))]
#[::core::prelude::v1::test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn native_recipe_editor() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use std::{cell::RefCell, rc::Rc};

    let temp = tempfile::tempdir()?;
    let mut profile = crate::Profile::load_with_args([
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
        "--size=560x410".into(),
    ])?;
    profile.library.update_settings(json!({
        "assistantEnabled":false,"modelsReviewed":true,"onboarded":true,
        "listen":false,"cliEnabled":false,"autoSync":false,"recipes":[],"schedules":{}
    }))?;
    let result = Rc::new(RefCell::new(None));
    let outcome = result.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        crate::editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    profile.size,
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.phase = crate::Phase::Library;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let check = async {
                let window: AnyWindowHandle = open.await?.into();
                let viewport = size(px(560.), px(410.));
                window.update(cx, |_, win, _| win.resize(viewport))?;
                let mut settled = false;
                for _ in 0..100 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(12))
                        .await;
                    if window.update(cx, |_, win, _| win.viewport_size() == viewport)? {
                        settled = true;
                        break;
                    }
                }
                anyhow::ensure!(settled, "recipe viewport did not settle at {viewport:?}");
                window.update(cx, |root, win, cx| {
                    let root = root
                        .downcast::<Resona>()
                        .ok()
                        .context("missing recipe editor root")?;
                    check_source_picker(&root, win, cx)?;
                    win.remove_window();
                    anyhow::Ok(())
                })??;
                anyhow::Ok(())
            };
            *outcome.borrow_mut() = Some(check.await);
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing recipe editor result")?
}
