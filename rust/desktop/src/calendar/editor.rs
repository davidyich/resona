use super::{
    Item, day_offset,
    recurrence::{date_time, first_start, local, valid_event},
    spaces::{event_tags, tag_override},
    weekday,
};
use crate::{
    Resona,
    editor::{Editor, EditorEvent},
    style::Language,
};
use gpui::{prelude::*, *};
use jiff::{
    Zoned,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use serde_json::{Value, json};

#[cfg(all(test, windows))]
mod render_test;
mod tags;
use tags::TagDraft;

struct Fields {
    title: Entity<Editor>,
    start: Entity<Editor>,
    end: Entity<Editor>,
    tags: TagDraft,
    start_ms: i64,
    end_ms: i64,
}

pub(super) struct EventEditor {
    tag_names: Vec<String>,
    origin: Option<WeakFocusHandle>,
    dialog: FocusHandle,
    scope: FocusHandle,
    delete: FocusHandle,
    cancel: FocusHandle,
    save: FocusHandle,
    source: Value,
    occurrence: Option<Date>,
    fields: Fields,
    series: Option<Fields>,
    all: bool,
    confirm: bool,
    error: Option<String>,
    frequency: String,
    interval: Entity<Editor>,
    weekdays: Option<Vec<i8>>,
    month_days: Option<Vec<i8>>,
    legacy_month: bool,
    ordinal: Option<i8>,
    end_type: String,
    through: Entity<Editor>,
    count: Entity<Editor>,
}

fn input(
    cx: &mut Context<Resona>,
    win: &Window,
    value: String,
    label: &'static str,
) -> Entity<Editor> {
    let field = cx.new(|cx| Editor::new(value, label.into(), false, cx));
    cx.subscribe_in(&field, win, |app, _, event, win, cx| match event {
        EditorEvent::Escape => {
            app.cancel_calendar_event(win, cx);
        }
        EditorEvent::Submit => app.commit_calendar_event(false, win, cx),
        EditorEvent::Change => {
            if let Some(editor) = app.calendar.editor.as_mut() {
                editor.error = None;
            }
            cx.notify();
        }
    })
    .detach();
    field
}

fn local_input(tz: &TimeZone, ms: i64) -> String {
    date_time(tz, ms).map_or_else(String::new, |dt| dt.strftime("%Y-%m-%d %H:%M").to_string())
}

fn instant(tz: &TimeZone, text: &str, original: i64) -> Option<i64> {
    if text == local_input(tz, original) {
        return Some(original);
    }
    let dt = text.trim().parse::<DateTime>().ok()?;
    let timestamp = tz.to_timestamp(dt).ok()?;
    (tz.to_datetime(timestamp) == dt).then_some(timestamp.as_millisecond())
}

impl Fields {
    fn new(
        title: String,
        start_ms: i64,
        end_ms: i64,
        tags: Vec<String>,
        l: Language,
        tz: &TimeZone,
        win: &Window,
        cx: &mut Context<Resona>,
    ) -> Self {
        Self {
            title: input(cx, win, title, l.t("Название события", "Event name")),
            start: input(cx, win, local_input(tz, start_ms), l.t("Начало", "Start")),
            end: input(cx, win, local_input(tz, end_ms), l.t("Окончание", "End")),
            tags: TagDraft::new(tags, l, win, cx),
            start_ms,
            end_ms,
        }
    }
}

fn updated(
    events: &[Value],
    source: &Value,
    day: Option<Date>,
    fields: Option<Value>,
) -> Vec<Value> {
    let mut list = events
        .iter()
        .filter(|e| e["id"] != source["id"])
        .cloned()
        .collect::<Vec<_>>();
    if let Some(day) = day {
        let mut series = source.clone();
        series["exceptions"][day.to_string()] = fields.unwrap_or(Value::Null);
        list.push(series);
    } else if let Some(event) = fields {
        list.push(event);
    }
    list
}

fn validate_event_tags(tags: &[String], l: Language) -> Result<(), &'static str> {
    if tags.len() > 24
        || tags
            .iter()
            .any(|tag| tag.encode_utf16().count() > 48 || tag.chars().any(char::is_control))
    {
        return Err(l.t(
            "Не больше 24 тегов, каждый до 48 знаков.",
            "Use up to 24 tags, each up to 48 characters.",
        ));
    }
    Ok(())
}

impl EventEditor {
    fn current(&self) -> &Fields {
        if self.all {
            self.series.as_ref().unwrap_or(&self.fields)
        } else {
            &self.fields
        }
    }

    fn current_mut(&mut self) -> &mut Fields {
        if self.all
            && let Some(series) = &mut self.series
        {
            series
        } else {
            &mut self.fields
        }
    }

    fn exception(&self) -> Option<Date> {
        self.occurrence.filter(|_| !self.all)
    }

    fn tab(&self, reverse: bool, win: &mut Window, cx: &mut App) {
        let first = if self.confirm {
            self.cancel.clone()
        } else if self.occurrence.is_some() {
            self.scope.clone()
        } else {
            self.current().title.focus_handle(cx)
        };
        let wrap = if reverse { &self.save } else { &first };
        let at_edge = if reverse {
            first.is_focused(win)
        } else {
            self.save.is_focused(win)
        };
        if at_edge || self.dialog.is_focused(win) || !self.dialog.contains_focused(win, cx) {
            wrap.focus(win, cx);
            return;
        }
        if reverse {
            win.focus_prev(cx);
        } else {
            win.focus_next(cx);
        }
        if !self.dialog.contains_focused(win, cx) {
            wrap.focus(win, cx);
        }
    }

    fn restore_origin(&self, fallback: &FocusHandle, win: &mut Window, cx: &mut App) {
        let Some(origin) = self
            .origin
            .as_ref()
            .and_then(WeakFocusHandle::upgrade)
            .filter(|origin| origin.is_rendered(win))
        else {
            fallback.focus(win, cx);
            return;
        };
        origin.focus(win, cx);

        // Saving can remove or move the tile. The first frame callback runs
        // before the new layout, so check the origin after that frame.
        let origin = origin.downgrade();
        let fallback = fallback.clone();
        win.on_next_frame(move |win, _| {
            win.on_next_frame(move |win, cx| {
                if win
                    .focused(cx)
                    .is_none_or(|focused| focused == origin && !focused.is_rendered(win))
                {
                    fallback.focus(win, cx);
                }
            });
        });
    }

    fn event(
        &self,
        tz: &TimeZone,
        l: Language,
        cx: &App,
    ) -> Result<(Value, Option<i64>), &'static str> {
        let fields = self.current();
        let title = fields.title.read(cx).value().trim();
        if title.is_empty() {
            return Err(l.t("Введите название события.", "Enter an event name."));
        }
        let invalid_time = l.t(
            "Указанное время отсутствует в эту дату.",
            "That local time does not exist on this date.",
        );
        let start =
            instant(tz, fields.start.read(cx).value(), fields.start_ms).ok_or(invalid_time)?;
        let end = instant(tz, fields.end.read(cx).value(), fields.end_ms).ok_or(invalid_time)?;
        if end <= start {
            return Err(l.t(
                "Укажите время окончания позже начала.",
                "End time must be after the start time.",
            ));
        }
        let mut event = json!({"title":title,"start":start,"end":end});
        let tags = fields.tags.value(cx);
        validate_event_tags(&tags, l)?;
        if let Some(day) = self.exception() {
            // An absent list inherits the series. An empty list clears it for this date.
            if tag_override(&self.source, Some(day)).is_some()
                || tags != event_tags(&self.source, None)
            {
                event["tags"] = json!(tags);
            }
            return Ok((event, Some(start)));
        }
        event["tags"] = json!(tags);
        let id = self.source["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        event["id"] = Value::String(id);
        let day = date_time(tz, start).ok_or(invalid_time)?.date();
        let error = l.t("Проверьте параметры повтора.", "Check the repeat settings.");
        let repeat = self.frequency.as_str();
        if repeat != "none" {
            let interval = self
                .interval
                .read(cx)
                .value()
                .parse::<i32>()
                .map_err(|_| error)?;
            let limit = match self.end_type.as_str() {
                "count" => {
                    json!({"type":"count","count":self.count.read(cx).value().parse::<i32>().map_err(|_|error)?})
                }
                "date" => json!({"type":"date","date":self.through.read(cx).value()}),
                _ => json!({"type":"never"}),
            };
            let mut rule = json!({"frequency":repeat,"interval":interval,"end":limit});
            if repeat == "weekly" || (repeat == "monthly" && self.ordinal.is_some()) {
                let weekdays = self
                    .weekdays
                    .clone()
                    .unwrap_or_else(|| vec![day.weekday().to_sunday_zero_offset()]);
                if weekdays.is_empty() {
                    return Err(l.t(
                        "Выберите хотя бы один день недели.",
                        "Choose at least one weekday.",
                    ));
                }
                rule["weekdays"] = json!(weekdays);
            }
            if repeat == "monthly" {
                if let Some(ordinal) = self.ordinal {
                    rule["ordinal"] = json!(ordinal);
                } else if !self.legacy_month {
                    if self.month_days.as_ref().is_some_and(Vec::is_empty) {
                        return Err(l.t(
                            "Выберите хотя бы одно число месяца.",
                            "Choose at least one month date.",
                        ));
                    }
                    rule["monthDays"] = json!(self.month_days.as_deref().unwrap_or(&[day.day()]));
                }
            }
            event["recurrence"] = rule;
            if let Some(exceptions) = self.source.get("exceptions") {
                event["exceptions"] = exceptions.clone();
            }
        }
        if !valid_event(&event) {
            return Err(error);
        }
        let first = first_start(&event, tz).ok_or(l.t(
            "До даты окончания нет повторов.",
            "No events occur by the end date.",
        ))?;
        Ok((event, (!self.all || repeat == "none").then_some(first)))
    }
}

impl Resona {
    fn month_pattern(&self, edit: &EventEditor, day: i8, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let mut controls = div().flex().flex_none().flex_col().gap(px(5.));
        if edit.legacy_month {
            controls = controls.child(l.t(
                "В дату начала (или последний день)",
                "Start date (or last day)",
            ));
        }
        controls = controls.child(
            div().flex().gap(px(3.)).children(
                [
                    (false, l.t("По числам месяца", "On month dates")),
                    (true, l.t("По дням недели", "On weekdays")),
                ]
                .map(|(by_week, label)| {
                    let selected = !edit.legacy_month && edit.ordinal.is_some() == by_week;
                    p.button(label, label)
                        .flex_1()
                        .h(px(36.))
                        .child(label)
                        .aria_selected(selected)
                        .when(selected, |d| d.bg(p.active))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(e) = &mut app.calendar.editor {
                                e.legacy_month = false;
                                e.ordinal = by_week.then_some(e.ordinal.unwrap_or(1));
                                cx.notify();
                            }
                        }))
                }),
            ),
        );
        if let Some(ordinal) = edit.ordinal {
            let options = [
                (1, l.t("Первые", "First")),
                (2, l.t("Вторые", "Second")),
                (3, l.t("Третьи", "Third")),
                (4, l.t("Четвёртые", "Fourth")),
                (-1, l.t("Последние", "Last")),
                (0, l.t("Каждые", "Every")),
            ];
            for row in options.chunks(3) {
                controls = controls.child(div().flex().gap(px(3.)).children(
                    row.iter().copied().map(|(n, label)| {
                        p.button(label, label)
                            .flex_1()
                            .h(px(36.))
                            .child(label)
                            .aria_selected(ordinal == n)
                            .when(ordinal == n, |d| d.bg(p.active))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(e) = &mut app.calendar.editor {
                                    e.ordinal = Some(n);
                                    cx.notify();
                                }
                            }))
                    }),
                ));
            }
        } else if !edit.legacy_month {
            let days = edit.month_days.clone().unwrap_or_else(|| vec![day]);
            controls = controls.child(div().flex().flex_wrap().gap(px(3.)).children((1..=31).map(
                |n| {
                    p.button(("month-day", n as usize), n.to_string())
                        .size(px(32.))
                        .aria_selected(days.contains(&n))
                        .when(days.contains(&n), |d| d.bg(p.active))
                        .child(n.to_string())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(e) = &mut app.calendar.editor {
                                let days = e.month_days.get_or_insert_with(|| vec![day]);
                                if days.contains(&n) {
                                    days.retain(|d| *d != n);
                                } else {
                                    days.push(n);
                                }
                                cx.notify();
                            }
                        }))
                },
            )));
        }
        controls
    }

    pub(super) fn open_calendar_event(
        &mut self,
        item: Option<&Item>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_calendar_event(item, self.calendar.day, Vec::new(), win, cx);
    }

    pub(crate) fn new_space_event(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.calendar.has_editor() || !self.visible_pages().contains(&crate::Page::Calendar) {
            return;
        }
        let tags = super::spaces::unique_tags(self.active_task_space());
        self.edit_calendar_event(None, Zoned::now().date(), tags, win, cx);
    }

    fn edit_calendar_event(
        &mut self,
        item: Option<&Item>,
        day: Date,
        new_tags: Vec<String>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Zoned::now();
        let tz = now.time_zone();
        let l = self.lang;
        let minute = if day == now.date() {
            (i16::from(now.hour()) * 60 + i16::from(now.minute() / 30 + 1) * 30).min(1410)
        } else {
            540
        };
        let start = local(
            tz,
            day,
            day.at((minute / 60) as i8, (minute % 60) as i8, 0, 0)
                .time(),
        )
        .unwrap_or_else(|| now.timestamp().as_millisecond());
        let source = item
            .and_then(|selected| {
                self.calendar_events()
                    .iter()
                    .find(|e| e["id"] == selected.id)
            })
            .cloned()
            .unwrap_or_else(|| json!({"id":"","title":"","start":start,"end":start+3600000}));
        let occurrence = item.and_then(|i| i.instance);
        let fields = match item {
            Some(item) => Fields::new(
                item.title.clone(),
                item.start,
                item.end,
                event_tags(&source, occurrence),
                l,
                tz,
                win,
                cx,
            ),
            None => Fields::new(
                String::new(),
                start,
                start + 3600000,
                new_tags,
                l,
                tz,
                win,
                cx,
            ),
        };
        let series = occurrence.map(|_| {
            Fields::new(
                source["title"].as_str().unwrap_or_default().into(),
                source["start"].as_i64().unwrap_or(start),
                source["end"].as_i64().unwrap_or(start + 3600000),
                event_tags(&source, None),
                l,
                tz,
                win,
                cx,
            )
        });
        let rule = &source["recurrence"];
        let list = |field: &str| {
            rule[field].as_array().map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_i64().map(|n| n as i8))
                    .collect()
            })
        };
        let origin = win.focused(cx).map(|origin| origin.downgrade());
        fields.title.focus_handle(cx).focus(win, cx);
        self.calendar.picker = None;
        self.calendar.editor = Some(EventEditor {
            tag_names: self.known_space_tags(),
            origin,
            dialog: cx.focus_handle(),
            scope: cx.focus_handle().tab_stop(true),
            delete: cx.focus_handle().tab_stop(true),
            cancel: cx.focus_handle().tab_stop(true),
            save: cx.focus_handle().tab_stop(true),
            frequency: rule["frequency"].as_str().unwrap_or("none").into(),
            interval: input(
                cx,
                win,
                rule["interval"].as_i64().unwrap_or(1).to_string(),
                l.t("Интервал", "Interval"),
            ),
            weekdays: list("weekdays"),
            month_days: list("monthDays"),
            legacy_month: rule["frequency"] == "monthly"
                && rule.get("weekdays").is_none()
                && rule.get("monthDays").is_none(),
            ordinal: rule["ordinal"].as_i64().map(|n| n as i8),
            end_type: rule["end"]["type"].as_str().unwrap_or("never").to_owned(),
            through: input(
                cx,
                win,
                rule["end"]["date"]
                    .as_str()
                    .map_or_else(|| day.to_string(), str::to_owned),
                l.t("До даты включительно", "Through date"),
            ),
            count: input(
                cx,
                win,
                rule["end"]["count"].as_i64().unwrap_or(10).to_string(),
                l.t("Количество", "Count"),
            ),
            source,
            occurrence,
            fields,
            series,
            all: false,
            confirm: false,
            error: None,
        });
        cx.notify();
    }

    pub(super) fn cancel_calendar_event(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut edit) = self.calendar.editor.take() else {
            return false;
        };
        if edit.confirm {
            edit.confirm = false;
            edit.delete.focus(win, cx);
            self.calendar.editor = Some(edit);
        } else {
            edit.restore_origin(&self.focus, win, cx);
        }
        cx.notify();
        true
    }

    fn commit_calendar_event(&mut self, remove: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(mut edit) = self.calendar.editor.take() else {
            return;
        };
        if edit.confirm && !remove {
            self.calendar.editor = Some(edit);
            return;
        }
        let tz = TimeZone::system();
        let (fields, focus) = if remove {
            (None, None)
        } else {
            match edit.event(&tz, self.lang, cx) {
                Ok((fields, focus)) => (Some(fields), focus),
                Err(message) => {
                    edit.error = Some(message.to_owned());
                    self.calendar.editor = Some(edit);
                    cx.notify();
                    return;
                }
            }
        };
        let events = updated(
            self.calendar_events(),
            &edit.source,
            edit.exception(),
            fields,
        );
        match self
            .profile
            .library
            .update_settings(json!({"events":events}))
        {
            Ok(()) => {
                if let Some(dt) = focus.and_then(|time| date_time(&tz, time)) {
                    self.calendar.navigate(dt.date());
                }
                edit.restore_origin(&self.focus, win, cx);
            }
            Err(error) => {
                edit.error = Some(error.to_string());
                self.calendar.editor = Some(edit);
            }
        }
        cx.notify();
    }

    pub(super) fn calendar_dialog(&self, edit: &EventEditor, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let fields = edit.current();
        let new = edit.source["id"] == "";
        let title = if new {
            l.t("Новое событие", "New event")
        } else {
            l.t("Изменить событие", "Edit event")
        };
        let field = |label: &'static str, input: &Entity<Editor>| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h(px(62.))
                .gap(px(4.))
                .child(div().text_size(px(13.)).text_color(p.muted).child(label))
                .child(
                    div()
                        .h(px(36.))
                        .rounded(px(9.))
                        .px(px(10.))
                        .bg(p.active)
                        .child(input.clone()),
                )
        };
        let mut form = div()
            .id("edit-calendar")
            .role(Role::Dialog)
            .aria_label(title)
            .track_focus(&edit.dialog)
            .tab_group()
            .tab_stop(false)
            .capture_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "tab"
                    && let Some(edit) = &app.calendar.editor
                {
                    edit.tab(event.keystroke.modifiers.shift, win, cx);
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "escape" && app.cancel_calendar_event(win, cx) {
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .bg(p.card)
            .rounded(px(18.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_size(px(14.))
            .line_height(px(22.))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
        if edit.occurrence.is_some() && !edit.confirm {
            form = form.child(
                div().flex().gap(px(5.)).children(
                    [
                        (false, l.t("Только это событие", "This event")),
                        (true, l.t("Вся серия", "Entire series")),
                    ]
                    .map(|(all, title)| {
                        p.button(title, title)
                            .when(!all, |d| d.track_focus(&edit.scope))
                            .flex_1()
                            .h(px(36.))
                            .when(all == edit.all, |d| d.bg(p.active))
                            .aria_selected(all == edit.all)
                            .child(title)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(edit) = &mut app.calendar.editor {
                                    edit.all = all;
                                    edit.error = None;
                                    cx.notify();
                                }
                            }))
                    }),
                ),
            );
        }
        if edit.confirm {
            let question = if edit.exception().is_some() {
                l.t("Удалить только это событие?", "Delete only this event?")
            } else if edit.all {
                l.t("Удалить всю серию?", "Delete the entire series?")
            } else {
                l.t("Удалить событие?", "Delete this event?")
            };
            form = form
                .child(question)
                .child(fields.title.read(cx).value().to_owned());
        } else {
            form = form
                .child(field(l.t("Название", "Name"), &fields.title))
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(field(l.t("Начало", "Start"), &fields.start))
                        .child(field(l.t("Окончание", "End"), &fields.end)),
                )
                .child(self.calendar_tag_field(&fields.tags, &edit.tag_names, cx));
            if edit.exception().is_none() {
                let frequencies = [
                    ("none", l.t("Нет", "None")),
                    ("daily", l.t("День", "Daily")),
                    ("weekly", l.t("Неделя", "Weekly")),
                    ("monthly", l.t("Месяц", "Monthly")),
                    ("yearly", l.t("Год", "Yearly")),
                ];
                form =
                    form.child(div().text_color(p.muted).child(l.t("Повтор", "Repeat")))
                        .child(div().flex().gap(px(3.)).children(frequencies.map(
                            |(freq, label)| {
                                p.button(freq, label)
                                    .flex_1()
                                    .h(px(36.))
                                    .aria_selected(edit.frequency == freq)
                                    .when(edit.frequency == freq, |d| d.bg(p.active))
                                    .child(label)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some(e) = &mut app.calendar.editor {
                                            e.frequency = freq.to_owned();
                                            e.error = None;
                                            cx.notify();
                                        }
                                    }))
                            },
                        )));
                if edit.frequency != "none" {
                    let mut limits = div()
                        .flex()
                        .items_end()
                        .gap(px(5.))
                        .child(field(l.t("Интервал", "Interval"), &edit.interval));
                    for (kind, label) in [
                        ("never", l.t("Без конца", "Never")),
                        ("count", l.t("Раз", "Count")),
                        ("date", l.t("До даты", "Until")),
                    ] {
                        limits = limits.child(
                            p.button(kind, label)
                                .h(px(36.))
                                .px(px(9.))
                                .child(label)
                                .when(edit.end_type == kind, |d| d.bg(p.active))
                                .aria_selected(edit.end_type == kind)
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(e) = &mut app.calendar.editor {
                                        e.end_type = kind.to_owned();
                                        cx.notify();
                                    }
                                })),
                        );
                    }
                    form = form.child(limits);
                    if edit.end_type == "count" {
                        form = form.child(field(l.t("Количество", "Count"), &edit.count));
                    }
                    if edit.end_type == "date" {
                        form = form.child(field(
                            l.t("До даты включительно", "Through date"),
                            &edit.through,
                        ));
                    }
                    if edit.frequency == "monthly" {
                        let start = fields
                            .start
                            .read(cx)
                            .value()
                            .get(..10)
                            .and_then(|s| s.parse::<Date>().ok())
                            .unwrap_or(self.calendar.day);
                        form = form.child(self.month_pattern(edit, start.day(), cx));
                    }
                    if edit.frequency == "weekly"
                        || (edit.frequency == "monthly" && edit.ordinal.is_some())
                    {
                        let start = fields
                            .start
                            .read(cx)
                            .value()
                            .get(..10)
                            .and_then(|s| s.parse::<Date>().ok())
                            .unwrap_or(self.calendar.day);
                        let default = start.weekday().to_sunday_zero_offset();
                        let selected = edit.weekdays.clone().unwrap_or_else(|| vec![default]);
                        let base = super::monday(start);
                        form = form.child(div().flex().gap(px(3.)).children((0..7).map(|i| {
                            let day = day_offset(base, i);
                            let n = day.weekday().to_sunday_zero_offset();
                            let label = weekday(day, l);
                            p.button(label, label)
                                .flex_1()
                                .h(px(36.))
                                .aria_selected(selected.contains(&n))
                                .when(selected.contains(&n), |d| d.bg(p.active))
                                .child(label)
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(edit) = &mut app.calendar.editor {
                                        let list =
                                            edit.weekdays.get_or_insert_with(|| vec![default]);
                                        if list.contains(&n) {
                                            list.retain(|d| *d != n);
                                        } else {
                                            list.push(n);
                                        }
                                        cx.notify();
                                    }
                                }))
                        })));
                    }
                }
            }
        }
        if let Some(message) = &edit.error {
            form = form.child(div().text_color(rgb(0xcf293b)).child(message.clone()));
        }
        let cancel = l.t("Отмена", "Cancel");
        let delete = l.t("Удалить", "Delete");
        let action = if edit.confirm {
            delete
        } else {
            l.t("Сохранить", "Save")
        };
        let remove = edit.confirm;
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .when(!new && !remove, |d| {
                d.child(
                    p.button("delete-event", delete)
                        .track_focus(&edit.delete)
                        .h(px(36.))
                        .px(px(12.))
                        .text_color(rgb(0xcf293b))
                        .child(delete)
                        .on_click(cx.listener(|app, _, win, cx| {
                            if let Some(e) = &mut app.calendar.editor {
                                e.confirm = true;
                                e.cancel.focus(win, cx);
                                cx.notify();
                            }
                        })),
                )
            })
            .child(div().flex_1())
            .child(
                p.button("cancel-event", cancel)
                    .track_focus(&edit.cancel)
                    .h(px(36.))
                    .px(px(12.))
                    .child(cancel)
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.cancel_calendar_event(win, cx);
                    })),
            )
            .child(
                p.action_fill(p.control("save-event", action), true, remove)
                    .track_focus(&edit.save)
                    .h(px(36.))
                    .px(px(12.))
                    .child(action)
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.commit_calendar_event(remove, win, cx)
                    })),
            );
        #[cfg(test)]
        let actions = self.appearance.observe("calendar-actions", actions);
        form = form.child(actions);
        let frame = div()
            .w(px(520.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .min_h_0()
            .rounded(px(18.))
            .shadow(p.floating_shadow())
            .child(crate::scrollbar::vertical(
                "calendar-event-scroll",
                div().max_h_full(),
                form,
                p.ink,
            ));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(self.palette.scrim())
            .map(crate::motion::shade)
            .p(px(20.))
            .child(self.palette.enter("calendar-editor-dialog", frame, 200))
    }
}

#[cfg(test)]
mod tests {
    use super::{instant, updated, valid_event};
    use jiff::tz::TimeZone;
    use resona_library::Library;
    use serde_json::json;

    #[test]
    fn series_changes_are_scoped_and_survive_reopen() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut library = Library::open_writable(dir.path())?;
        let series = json!({
            "id":"a","title":"Planning","start":1772650800000i64,"end":1772654400000i64,
            "recurrence":{"frequency":"weekly","weekdays":[3,4],"interval":1,"end":{"type":"never"}}
        });
        let other =
            json!({"id":"b","title":"Review","start":1772650800000i64,"end":1772654400000i64});
        let changed = json!({"title":"Shorter","start":1772650800000i64,"end":1772652600000i64});
        let events = updated(
            &[other.clone(), series.clone()],
            &series,
            Some("2026-03-05".parse()?),
            Some(changed.clone()),
        );
        let events = updated(&events, &events[1], Some("2026-03-11".parse()?), None);
        assert!(events.iter().all(valid_event));
        library.update_settings(json!({"calendarView":"week","events":events}))?;
        drop(library);
        let library = Library::open(dir.path())?;
        let loaded = library.settings()["events"].as_array().unwrap();
        assert_eq!(loaded[0], other);
        assert_eq!(loaded[1]["recurrence"], series["recurrence"]);
        assert_eq!(
            loaded[1]["exceptions"],
            json!({"2026-03-05":changed,"2026-03-11":null})
        );
        assert_eq!(updated(loaded, &loaded[1], None, None), vec![other]);
        Ok(())
    }

    #[test]
    fn editor_rejects_nonexistent_local_clock_and_preserves_partial_minutes() {
        let tz = TimeZone::get("America/New_York").unwrap();
        assert_eq!(instant(&tz, "2026-03-08 02:30", 0), None);
        assert!(instant(&tz, "2026-03-08 03:30", 0).is_some());
        assert_eq!(instant(&tz, "1969-12-31 19:00", 1250), Some(1250));
    }
}
