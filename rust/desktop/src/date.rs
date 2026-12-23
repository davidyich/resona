use crate::{
    Resona,
    calendar::{day_offset, local, monday, month, weekday},
    editor::{Editor, EditorEvent},
    style::icon,
};
use gpui::{prelude::*, *};
use jiff::{
    Span, Timestamp, Zoned,
    civil::{Date, Time},
    tz::TimeZone,
};
use resona_library::Entry;
use serde_json::{Value, json};

pub struct Picker {
    id: String,
    revision: i64,
    anchor: Point<Pixels>,
    grid: FocusHandle,
    time: Entity<Editor>,
    selected: Date,
    cursor: Date,
}
#[cfg(all(test, windows))]
impl Picker {
    pub(crate) fn clock(&self) -> Entity<Editor> {
        self.time.clone()
    }
}

fn parse_clock(s: &str) -> Option<Time> {
    let (h, m) = s.split_once(':')?;
    if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

pub fn shift(s: &str, hours: bool, delta: i32) -> Option<String> {
    let time = parse_clock(s)?;
    let minutes = (i32::from(time.hour()) * 60
        + i32::from(time.minute())
        + delta * if hours { 60 } else { 1 })
    .rem_euclid(1440);
    Some(format!("{:02}:{:02}", minutes / 60, minutes % 60))
}

fn move_day(day: Date, key: &str) -> Option<Date> {
    let weekday = i32::from(day.weekday().to_monday_zero_offset());
    let offset = match key {
        "left" => -1,
        "right" => 1,
        "up" => -7,
        "down" => 7,
        "home" => -weekday,
        "end" => 6 - weekday,
        "pageup" | "pagedown" => {
            return day
                .checked_add(Span::new().months(if key == "pageup" { -1 } else { 1 }))
                .ok();
        }
        _ => return None,
    };
    Some(day_offset(day, offset))
}

fn change(entry: &Entry, millis: i64) -> Value {
    let mut patch = json!({"createdAt":millis});
    if let Some(end) = entry.extra.get("endedAt").and_then(Value::as_i64) {
        patch["endedAt"] = json!(end.saturating_sub(entry.created_at).saturating_add(millis));
    }
    patch
}

impl Resona {
    pub fn date_button(
        &self,
        entry: &Entry,
        mut label: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let l = self.lang;
        let p = self.palette;
        if let Some(end) = entry
            .extra
            .get("endedAt")
            .and_then(Value::as_i64)
            .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        {
            label.push_str(&format!(
                " – {}",
                end.to_zoned(TimeZone::system()).strftime("%H:%M")
            ));
        }
        let editable = self.profile.library.is_writable()
            && !matches!(
                entry.status.as_str(),
                "recording" | "processing" | "importing"
            );
        p.button(
            "edit-date",
            l.t("Изменить дату и время", "Edit date and time"),
        )
        .h(px(34.))
        .px(px(7.))
        .gap(px(5.))
        .min_w_0()
        .aria_expanded(self.date.is_some())
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(icon(include_bytes!("../art/CalendarClock.svg"), 14.).text_color(p.muted))
        .child(div().truncate().child(label))
        .when(!editable, |b| b.cursor_default().tab_stop(false))
        .when(editable, |b| {
            b.on_click(
                cx.listener(|app, ev: &ClickEvent, win, cx| app.open_date(ev.position(), win, cx)),
            )
        })
    }

    fn open_date(&mut self, anchor: Point<Pixels>, win: &mut Window, cx: &mut Context<Self>) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        let Some(entry) = self
            .current
            .as_deref()
            .and_then(|id| self.profile.library.get(id))
        else {
            return;
        };
        let Ok(start) = Timestamp::from_millisecond(entry.created_at) else {
            return;
        };
        let start = start.to_zoned(TimeZone::system());
        let l = self.lang;
        let time = cx.new(|cx| {
            Editor::new(
                start.strftime("%H:%M").to_string(),
                l.t("ЧЧ:ММ", "HH:MM").into(),
                false,
                cx,
            )
            .label(l.t("Время", "Time"))
            .clock()
        });
        cx.subscribe_in(&time, win, |app, field, event, win, cx| {
            if app.date.as_ref().is_none_or(|p| &p.time != field) {
                return;
            }
            match event {
                EditorEvent::Submit => app.commit_date(win, cx),
                EditorEvent::Escape => {
                    app.dismiss_date(win, cx);
                }
                EditorEvent::Change => cx.notify(),
            }
        })
        .detach();
        let grid = cx.focus_handle().tab_index(0).tab_stop(true);
        grid.focus(win, cx);
        self.date = Some(Picker {
            id: entry.id.clone(),
            revision: entry.updated_at,
            anchor,
            grid,
            time,
            selected: start.date(),
            cursor: start.date(),
        });
        cx.notify();
    }

    pub fn dismiss_date(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.date.take().is_none() {
            return false;
        }
        self.focus.focus(win, cx);
        cx.notify();
        true
    }

    fn commit_date(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &self.date else { return };
        let Some(time) = parse_clock(picker.time.read(cx).value()) else {
            return;
        };
        let Some(millis) = local(&TimeZone::system(), picker.selected, time) else {
            return;
        };
        let id = &picker.id;
        let lib = &mut self.profile.library;
        if let Some(entry) = lib
            .get(id)
            .filter(|e| e.updated_at == picker.revision && self.current.as_ref() == Some(id))
        {
            if millis != entry.created_at
                && let Err(error) = lib.update(id, change(entry, millis))
            {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        } else {
            self.error = Some(
                self.lang
                    .t(
                        "Запись изменилась. Выберите дату ещё раз.",
                        "The recording changed. Choose the date again.",
                    )
                    .into(),
            );
        }
        self.dismiss_date(win, cx);
    }

    pub fn date_popup(&self, cx: &Context<Self>) -> Option<Div> {
        let picker = self.date.as_ref()?;
        let cursor = picker.cursor;
        let first = monday(cursor.first_of_month());
        let today = Zoned::now().date();
        let p = self.palette;
        let l = self.lang;
        let valid = parse_clock(picker.time.read(cx).value()).is_some();
        let move_month = |forward: bool| {
            let (glyph, title) = if forward {
                (
                    include_bytes!("../art/ChevronRight.svg").as_slice(),
                    l.t("Следующий месяц", "Next month"),
                )
            } else {
                (
                    include_bytes!("../art/ChevronLeft.svg").as_slice(),
                    l.t("Предыдущий месяц", "Previous month"),
                )
            };
            p.icon_button(title, title)
                .size(px(30.))
                .child(icon(glyph, 16.).text_color(p.ink))
                .on_click(cx.listener(move |app, _, win, cx| {
                    if let Some(picker) = &mut app.date
                        && let Some(day) = move_day(
                            picker.cursor.first_of_month(),
                            if forward { "pagedown" } else { "pageup" },
                        )
                    {
                        picker.cursor = day;
                        picker.grid.focus(win, cx);
                        cx.notify();
                    }
                }))
        };
        let grid = div()
            .id("date-grid")
            .track_focus(&picker.grid)
            .flex()
            .flex_col()
            .gap(px(2.))
            .on_key_down(cx.listener(|app, ev: &KeyDownEvent, _, cx| {
                let Some(picker) = &mut app.date else { return };
                let key = ev.keystroke.key.as_str();
                if let Some(day) = move_day(picker.cursor, key) {
                    picker.cursor = day;
                } else if matches!(key, "enter" | "space") {
                    picker.selected = picker.cursor;
                } else {
                    return;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(p.muted)
                    .children((0..7).map(|i| {
                        div()
                            .flex_1()
                            .text_center()
                            .child(weekday(day_offset(first, i), l))
                    })),
            )
            .children((0..6).map(|week| {
                div().flex().gap(px(2.)).children((0..7).map(|col| {
                    let index = 7 * week + col;
                    let day = day_offset(first, index);
                    p.button(("record-day", index as usize), day.to_string())
                        .flex_1()
                        .h(px(30.))
                        .tab_stop(false)
                        .aria_selected(day == picker.selected)
                        .when(day.month() != cursor.month(), |b| b.text_color(p.muted))
                        .when(day == today, |b| b.font_weight(FontWeight::MEDIUM))
                        .when(day == picker.selected, |b| {
                            b.bg(p.accent.opacity(0.20)).text_color(p.ink)
                        })
                        .when(day == cursor, |b| b.text_color(p.accent).underline())
                        .child(day.day().to_string())
                        .on_click(cx.listener(move |app, _, win, cx| {
                            if let Some(picker) = &mut app.date {
                                picker.selected = day;
                                picker.cursor = day;
                                picker.grid.focus(win, cx);
                                cx.notify();
                            }
                        }))
                }))
            }));
        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(13.))
            .child(l.t("Время", "Time"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(36.))
                    .w(px(92.))
                    .px(px(9.))
                    .rounded(px(9.))
                    .bg(p.panel)
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .when(!valid, |row| {
                        row.text_color(rgb(if p.ink.l > 0.5 { 0xffafbc } else { 0xa22943 }))
                    })
                    .child(icon(include_bytes!("../art/Clock.svg"), 15.).text_color(p.muted))
                    .child(div().flex_1().h_full().child(picker.time.clone())),
            )
            .child(div().flex_1())
            .child(
                p.secondary_action(p.control("apply-date", l.t("Готово", "Done")), valid)
                    .h(px(36.))
                    .px(px(12.))
                    .when(valid, |b| {
                        b.on_click(cx.listener(|app, _, win, cx| app.commit_date(win, cx)))
                    })
                    .child(l.t("Готово", "Done")),
            );
        let panel = div()
            .id("record-time")
            .map(|d| crate::motion::popup(d, "record-time-motion", 0.5, 0., 0.05))
            .role(Role::Dialog)
            .aria_label(l.t("Дата и время", "Date and time"))
            .flex()
            .flex_col()
            .gap(px(7.))
            .w(px(282.))
            .p(px(8.))
            .rounded(px(14.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .occlude()
            .on_mouse_down_out(cx.listener(|app, _, win, cx| {
                app.dismiss_date(win, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .pl(px(4.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().flex_1().child(format!(
                        "{} {}",
                        month(cursor, l, true),
                        cursor.year()
                    )))
                    .child(move_month(false))
                    .child(move_month(true)),
            )
            .child(grid)
            .child(footer);
        Some(
            div().absolute().inset_0().child(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position(picker.anchor)
                    .offset(point(px(-40.), px(16.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{change, move_day, parse_clock, shift};
    use resona_library::Entry;
    use serde_json::json;
    #[test]
    fn month_keyboard_and_clock() {
        let leap = jiff::civil::date(2024, 2, 29);
        assert_eq!(
            move_day(jiff::civil::date(2024, 1, 31), "pagedown"),
            Some(leap)
        );
        assert_eq!(move_day(leap, "home"), Some(jiff::civil::date(2024, 2, 26)));
        assert_eq!(move_day(leap, "end"), Some(jiff::civil::date(2024, 3, 3)));
        assert_eq!(shift("23:55", true, 1).as_deref(), Some("00:55"));
        assert_eq!(shift("00:00", false, -1).as_deref(), Some("23:59"));
        for invalid in ["+1:10", "00:60", "24:00", "9:45", "20:4"] {
            assert!(parse_clock(invalid).is_none());
        }
    }
    #[test]
    fn length_unchanged_when_rescheduled() {
        let mut entry = Entry::new("meeting", "fixture");
        entry.created_at = 70000;
        entry.extra.insert("endedAt".into(), json!(82456));
        assert_eq!(
            change(&entry, 20000),
            json!({"createdAt":20000,"endedAt":32456})
        );
    }
}
