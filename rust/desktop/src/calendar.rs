mod editor;
mod grid;
mod period_picker;
mod recurrence;
mod schedules;
mod spaces;
mod summary;
#[cfg(test)]
mod tests;

use crate::{
    Resona,
    style::{Language, Palette, icon},
};
use editor::EventEditor;
use gpui::{prelude::*, *};
use grid::{GridSection, reveal_day};
use jiff::{Span, Zoned, civil::Date, tz::TimeZone};
use period_picker::{Period, PeriodPicker};
use recurrence::{Item, Kind, date_time, midnight, occurrences};
pub(crate) use recurrence::{day_offset, local, monday};
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell},
    ops::Range,
    rc::Rc,
    time::Duration,
};

const HOUR: f32 = 64.;
const COLUMN: f32 = 82.;

// Keep the same pigment for both states. Replacing a solid tile with an
// unrelated translucent hover can invert its contrast against the desktop.
fn calendar_tile(
    p: Palette,
    id: impl Into<ElementId>,
    label: String,
    tone: Hsla,
    solid: Hsla,
    compact: bool,
) -> Stateful<Div> {
    let (fill, hover) = if compact {
        (tone.opacity(0.52), tone.opacity(0.72))
    } else if p.glass {
        let alpha = if p.ink.l > 0.5 { 0.15 } else { 0.11 };
        (tone.opacity(alpha), tone.opacity(alpha + 0.06))
    } else {
        (solid, solid.blend(tone.opacity(0.07)))
    };
    p.control(id, label)
        .bg(fill)
        .text_color(tone)
        .hover(move |d| d.bg(hover).text_color(tone))
        .focus_visible(move |d| d.bg(hover).text_color(tone).shadow(vec![p.hairline()]))
}

pub struct Calendar {
    day: Date,
    picker: Option<Date>,
    period_picker: PeriodPicker,
    picker_focus: OnceCell<FocusHandle>,
    date_focus: OnceCell<FocusHandle>,
    date_anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    editor: Option<EventEditor>,
    pending_day: Option<Date>,
    summary_menu: bool,
    summary_scroll: ScrollHandle,
    summary_indicator: crate::scrollbar::Scrollbar,
    summary_focus: OnceCell<FocusHandle>,
    summary_anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    summary_draft: Option<schedules::Draft>,
    scroll: ScrollHandle,
    horizontal: ScrollHandle,
    selected_column: Cell<Option<(Date, Pixels)>>,
    reveal_event: Cell<Option<i64>>,
    reset: Cell<bool>,
    first: Cell<bool>,
    clock_running: Cell<bool>,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            day: Zoned::now().date(),
            picker: None,
            period_picker: PeriodPicker::default(),
            picker_focus: OnceCell::new(),
            date_focus: OnceCell::new(),
            date_anchor: Rc::default(),
            editor: None,
            pending_day: None,
            summary_menu: false,
            summary_scroll: ScrollHandle::new(),
            summary_indicator: Default::default(),
            summary_focus: OnceCell::new(),
            summary_anchor: Rc::default(),
            summary_draft: None,
            scroll: ScrollHandle::new(),
            horizontal: ScrollHandle::new(),
            selected_column: Cell::new(None),
            reveal_event: Cell::new(None),
            reset: Cell::new(true),
            first: Cell::new(true),
            clock_running: Cell::new(false),
        }
    }
}

impl Calendar {
    pub(crate) fn summary_busy(&self) -> bool {
        self.pending_day.is_some()
    }

    pub fn has_editor(&self) -> bool {
        self.editor.is_some() || self.summary_draft.is_some()
    }

    fn navigate(&mut self, date: Date) {
        self.browse(date);
        self.reveal_event.set(None);
        self.reset.set(true);
    }

    fn browse(&mut self, date: Date) {
        self.day = date;
        self.picker = None;
        self.period_picker.dismiss();
        self.summary_menu = false;
    }
}

pub(crate) fn weekday(day: Date, l: Language) -> &'static str {
    let i = day.weekday().to_monday_zero_offset() as usize;
    l.t(
        ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"][i],
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][i],
    )
}

pub(crate) fn month(date: Date, l: Language, alone: bool) -> &'static str {
    let i = (date.month() - 1) as usize;
    let ru = if alone {
        [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ]
    } else {
        [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ]
    };
    l.t(
        ru[i],
        [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ][i],
    )
}

fn period(first: Date, last: Date, today: Date, l: Language, compact: bool) -> String {
    let one = |d: Date, year: bool| {
        if compact {
            if l == Language::Ru {
                format!("{:02}.{:02}", d.day(), d.month())
            } else {
                format!("{}/{}", d.month(), d.day())
            }
        } else {
            let m = month(d, l, false);
            let day = d.day();
            let y = d.year();
            if l == Language::Ru {
                format!(
                    "{day} {m}{}",
                    if year {
                        format!(" {y} г.")
                    } else {
                        String::new()
                    }
                )
            } else {
                format!(
                    "{m} {day}{}",
                    if year {
                        format!(", {y}")
                    } else {
                        String::new()
                    }
                )
            }
        }
    };
    if first == last {
        return one(first, first.year() != today.year());
    }
    if first.month() != last.month() {
        return format!(
            "{}–{}",
            one(first, first.year() != last.year()),
            one(
                last,
                last.year() != today.year() || first.year() != last.year()
            )
        );
    }
    if l == Language::Ru {
        return format!("{}–{}", first.day(), one(last, last.year() != today.year()));
    }
    let year = if !compact && first.year() != today.year() {
        format!(", {}", first.year())
    } else {
        String::new()
    };
    format!("{}–{}{year}", one(first, false), last.day())
}

struct Lane<'a> {
    item: &'a Item,
    start: i64,
    end: i64,
    index: usize,
    columns: usize,
}

// Half-open intervals, clipped before sorting so adjacent short meetings
// occupy one column. Each connected group has its own column count.
fn lanes(items: &[Item], day: Range<i64>) -> Vec<Lane<'_>> {
    let mut result = items
        .iter()
        .filter(|item| item.overlaps(&day))
        .map(|item| Lane {
            item,
            start: item.start.max(day.start),
            end: item.end.min(day.end),
            index: 0,
            columns: 1,
        })
        .collect::<Vec<_>>();
    result.sort_by_key(|item| (item.start, std::cmp::Reverse(item.end)));
    let mut ends = Vec::new();
    let mut group = 0;
    let mut latest = i64::MIN;
    for i in 0..result.len() {
        if result[i].start >= latest {
            for entry in &mut result[group..i] {
                entry.columns = ends.len();
            }
            ends.clear();
            group = i;
        }
        let current = &mut result[i];
        current.index = ends
            .iter()
            .position(|&end| end <= current.start)
            .unwrap_or(ends.len());
        if current.index == ends.len() {
            ends.push(current.end);
        } else {
            ends[current.index] = current.end;
        }
        latest = latest.max(current.end);
    }
    for entry in &mut result[group..] {
        entry.columns = ends.len();
    }
    result
}

fn minute(tz: &TimeZone, day: &Range<i64>, time: i64) -> f32 {
    if time <= day.start {
        return 0.;
    }
    if time >= day.end {
        return 1440.;
    }
    date_time(tz, time).map_or(0., |dt| {
        f32::from(dt.hour()) * 60. + f32::from(dt.minute()) + f32::from(dt.second()) / 60.
    })
}

fn time_label(minute: f32) -> String {
    let mins = minute as i32;
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

impl Resona {
    pub(crate) fn calendar_scroll(&self) -> &ScrollHandle {
        &self.calendar.scroll
    }

    pub(crate) fn show_day(&mut self, day: Date, cx: &mut Context<Self>) {
        if self.calendar.has_editor() || !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        self.appearance.reset();
        self.page = crate::Page::Calendar;
        self.current = None;
        self.editing = None;
        self.provider = None;
        self.search_open = false;
        self.drawer = false;
        self.filter = crate::Filter::All;
        self.calendar.navigate(day);
        cx.notify();
    }

    pub fn calendar_overlay(&self, cx: &Context<Self>) -> Option<Div> {
        if let Some(draft) = &self.calendar.summary_draft {
            return Some(self.schedule_dialog(draft, cx));
        }
        self.calendar
            .editor
            .as_ref()
            .map(|edit| self.calendar_dialog(edit, cx))
    }

    pub fn close_calendar_overlay(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.calendar.period_picker.close(win, cx) {
            cx.notify();
            return true;
        }
        if self.cancel_calendar_event(win, cx) {
            return true;
        }
        let focus = if self.calendar.summary_draft.take().is_some() {
            &self.focus
        } else if self.calendar.picker.take().is_some() {
            self.calendar.date_focus.get().unwrap_or(&self.focus)
        } else if std::mem::take(&mut self.calendar.summary_menu) {
            self.calendar.summary_focus.get().unwrap_or(&self.focus)
        } else {
            return false;
        };
        focus.focus(win, cx);
        cx.notify();
        true
    }

    fn month_picker(
        &self,
        date: Date,
        today: Date,
        tz: &TimeZone,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = self.lang;
        let p = self.palette;
        let first = monday(date.first_of_month());
        let items = self.calendar_items(first, day_offset(first, 42), tz);
        // Share the height reduction across all six weeks in a short window.
        let shortfall = (px(440.) - self.profile.size.height).max(px(0.));
        let day_height = (px(32.) - shortfall / 6.).max(px(27.));
        let arrow = |forward: bool| {
            let label = if forward {
                l.t("Следующий месяц", "Next month")
            } else {
                l.t("Предыдущий месяц", "Previous month")
            };
            p.button(label, label)
                .size(px(30.))
                .child(icon(
                    if forward {
                        include_bytes!("../art/ChevronRight.svg")
                    } else {
                        include_bytes!("../art/ChevronLeft.svg")
                    },
                    16.,
                ))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.calendar.picker = date
                        .checked_add(Span::new().months(if forward { 1 } else { -1 }))
                        .ok();
                    cx.notify();
                }))
        };
        let mut picker = div()
            .id("date-picker")
            .when(!self.calendar.period_picker.is_open(), |d| {
                d.on_mouse_down_out(cx.listener(|app, ev: &MouseDownEvent, _, cx| {
                    if !app
                        .calendar
                        .date_anchor
                        .get()
                        .is_some_and(|bounds| bounds.contains(&ev.position))
                    {
                        app.calendar.picker = None;
                        cx.notify();
                    }
                }))
            })
            .role(Role::Group)
            .aria_label(l.t("Выбрать дату", "Choose date"))
            .bg(p.card)
            .rounded(px(17.))
            .occlude()
            .p(px(11.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                self.appearance.observe(
                    "date-picker-controls",
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .child(arrow(false))
                        .child(self.period_trigger(Period::Month, date, cx).flex_1())
                        .child(self.period_trigger(Period::Year, date, cx).w(px(66.)))
                        .child(arrow(true)),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .children((0..7).map(|i| {
                        div()
                            .flex_1()
                            .text_center()
                            .child(weekday(day_offset(first, i), l))
                    })),
            )
            .on_key_down(cx.listener(|app, ev: &KeyDownEvent, win, cx| {
                if ev.keystroke.key == "escape" && app.close_calendar_overlay(win, cx) {
                    cx.stop_propagation();
                }
            }));
        for row in 0..6 {
            let week = div().flex().flex_none();
            // A tracked scroll viewport gives child bounds to its scroll handle.
            // Measure the last week's own day buttons instead.
            #[cfg(test)]
            let week = week.when(row == 5, |week| {
                self.appearance.observe("date-picker-last-week", week)
            });
            picker = picker.child(week.children((0..7).map(|col| {
                let day = day_offset(first, row * 7 + col);
                let range = midnight(tz, day)..midnight(tz, day_offset(day, 1));
                let has_item = items.iter().any(|entry| entry.overlaps(&range));
                p.button(
                    ("picker-day", (row * 7 + col) as usize),
                    period(day, day, today, l, false),
                )
                .h(day_height)
                .flex_1()
                .tab_stop(day == date)
                .when(day == date, |d| {
                    d.track_focus(self.calendar.picker_focus.get_or_init(|| cx.focus_handle()))
                })
                .aria_selected(day == date)
                .rounded(px(8.))
                .when(day.month() != date.month(), |d| {
                    d.text_color(p.muted.opacity(0.65))
                })
                .when(date == day, |d| d.bg(p.active))
                .when(day == today, |d| d.bg(rgb(0xcf293b)).text_color(white()))
                .child(day.day().to_string())
                .when(has_item, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(2.))
                            .size(px(3.))
                            .rounded_full()
                            .bg(if day == today { white() } else { p.accent }),
                    )
                })
                .on_key_down(cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                    let next = match ev.keystroke.key.as_str() {
                        "left" => day_offset(day, -1),
                        "right" => day_offset(day, 1),
                        "up" => day_offset(day, -7),
                        "down" => day_offset(day, 7),
                        "home" => monday(day),
                        "end" => day_offset(monday(day), 6),
                        "pageup" => day.checked_add(Span::new().months(-1)).unwrap_or(day),
                        "pagedown" => day.checked_add(Span::new().months(1)).unwrap_or(day),
                        _ => return,
                    };
                    app.calendar.picker = Some(next);
                    if let Some(focus) = app.calendar.picker_focus.get() {
                        focus.focus(win, cx);
                    }
                    cx.notify();
                    cx.stop_propagation();
                }))
                .on_click(cx.listener(move |app, _, win, cx| {
                    app.calendar.navigate(day);
                    if let Some(focus) = app.calendar.date_focus.get() {
                        focus.focus(win, cx);
                    }
                    cx.notify();
                }))
            })));
        }
        crate::scrollbar::vertical(
            "date-picker-scroll",
            div()
                .absolute()
                .top(px(54.))
                .left(px(14.))
                .w(px(292.))
                .max_h((self.profile.size.height - px(68.)).max(px(0.)))
                .rounded(px(17.))
                .shadow(p.floating_shadow())
                .map(|d| crate::motion::popup(d, "calendar-popup", 0., 0., 0.05)),
            picker,
            p.ink,
        )
    }

    pub fn calendar_at(&self, width: Pixels, cx: &Context<Self>) -> Div {
        if !self.calendar.clock_running.replace(true) {
            cx.spawn(async move |app, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(30))
                        .await;
                    if !app
                        .update(cx, |app, cx| {
                            let visible = app.page == crate::Page::Calendar;
                            app.calendar.clock_running.set(visible);
                            if visible {
                                cx.notify();
                            }
                            visible
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        let p = self.palette;
        let l = self.lang;
        let now = Zoned::now();
        let today = now.date();
        let tz = now.time_zone();
        let day = self.calendar.day;
        let week = self.profile.library.settings()["calendarView"] == "week";
        let first = if week { monday(day) } else { day };
        let count = if week { 7 } else { 1 };
        let entries = self.profile.library.entries();
        let items = self.calendar_items_for(first, day_offset(first, count), tz, &entries);
        let days = (0..count).map(|i| day_offset(first, i)).collect::<Vec<_>>();
        // A weekly grid scrolls at its own minimum width. Breakpoints refer to
        // the calendar's content box even when that grid extends beyond it.
        let content_width = width - px(36.);
        let axis = if content_width <= px(590.) { 64. } else { 72. };
        let red = Hsla::from(rgb(if p.ink.l > 0.5 { 0xff6b76 } else { 0xcf293b }));
        if self.calendar.reset.replace(false) {
            let opening = self.calendar.first.replace(false) && days.contains(&today);
            let today_range = midnight(tz, today)..midnight(tz, day_offset(today, 1));
            let selected = midnight(tz, day)..midnight(tz, day_offset(day, 1));
            let nearest = items
                .iter()
                .find(|item| item.overlaps(&selected))
                .or_else(|| items.first());
            let time = if let Some(start) = self.calendar.reveal_event.take() {
                minute(tz, &selected, start)
            } else if !opening && let Some(item) = nearest {
                let focus = if item.overlaps(&selected) {
                    day
                } else {
                    date_time(tz, item.start).map_or(first, |dt| dt.date().max(first))
                };
                minute(
                    tz,
                    &(midnight(tz, focus)..midnight(tz, day_offset(focus, 1))),
                    item.start,
                )
            } else if days.contains(&today) {
                minute(tz, &today_range, now.timestamp().as_millisecond())
            } else {
                480.
            };
            self.calendar
                .scroll
                .set_offset(point(px(0.), px(-(time * HOUR / 60. - 48.).max(0.))));
        }
        let day_width =
            ((f32::from(content_width) - axis) / count as f32).max(if week { COLUMN } else { 0. });
        let selection = week.then_some((day, content_width));
        if self.calendar.selected_column.replace(selection) != selection {
            let scroll = &self.calendar.horizontal;
            let offset = if week {
                reveal_day(
                    scroll.offset().x,
                    px(day_width),
                    day.weekday().to_monday_zero_offset(),
                    (content_width - px(axis)).max(px(0.)),
                )
            } else {
                px(0.)
            };
            scroll.set_offset(point(offset, px(0.)));
        }
        let section = GridSection {
            scroll: &self.calendar.horizontal,
            gutter: px(axis),
        };
        let mut header = div().flex().flex_1().min_w_0();
        let mut all_day = div().flex().flex_1().min_w_0().items_center();
        let mut show_all_day = false;
        // Keep the last hour reachable above the actual dock. The GPUI
        // scroll mask uses the scrollport's bottom padding as its depth.
        let dock = if self.profile.library.has_searchable_entries() {
            self.dock_clearance
        } else {
            px(0.)
        };
        let fade = (dock - px(6.)).max(px(28.));
        let minimum = if self.profile.size.height <= px(520.) {
            px(76.)
        } else {
            px(88.)
        };
        let tail = minimum.max(dock + px(32.)) - fade;
        let mut grid = div().flex().flex_1().min_w_0();
        for (index, date) in days.into_iter().enumerate() {
            let range = midnight(tz, date)..midnight(tz, day_offset(date, 1));
            let title = period(date, date, today, l, false);
            header = header.child(
                p.button(("week-day", index), title.clone())
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(if date == today { red } else { p.muted })
                    .aria_selected(date == day)
                    .gap(px(5.))
                    .child(weekday(date, l))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(23.))
                            .rounded(px(6.))
                            .text_color(p.ink)
                            .when(date == day, |d| d.bg(p.active))
                            .when(date == today, |d| d.bg(rgb(0xcf293b)).text_color(white()))
                            .child(date.day().to_string()),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.calendar.browse(date);
                        cx.notify();
                    })),
            );
            let key = date.to_string();
            let marks: Vec<_> = entries
                .iter()
                .filter(|e| {
                    e.kind == "note"
                        && e.extra.get("dayKey").and_then(Value::as_str) == Some(&key)
                        && e.extra.get("objectRecord") != Some(&Value::Bool(true))
                        && e.extra.get("deleted") != Some(&Value::Bool(true))
                })
                .collect();
            let width = (day_width - 4.) / marks.len().max(1) as f32 - 2.;
            let mut cell = div()
                .flex()
                .flex_1()
                .min_w_0()
                .px(px(3.))
                .gap(px(2.))
                .h(px(28.));
            for entry in &marks {
                show_all_day = true;
                let id = entry.id.clone();
                let label = if entry
                    .extra
                    .get("digestKey")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with("weekly/"))
                {
                    l.t("Итоги недели", "Weekly summary")
                } else {
                    l.t("Итоги дня", "Daily summary")
                };
                let name = if entry.title.trim().is_empty() {
                    label
                } else {
                    entry.title.as_str()
                };
                let hint = if name.contains(&title) {
                    name.to_owned()
                } else {
                    format!("{name} · {title}")
                };
                let accessible = if hint.starts_with(label) {
                    hint.clone()
                } else {
                    format!("{label} · {hint}")
                };
                cell = cell.child(
                    calendar_tile(
                        p,
                        SharedString::from(id.clone()),
                        accessible,
                        p.ink,
                        p.bg.blend(p.active),
                        false,
                    )
                    .tooltip(crate::appearance::hint(hint, p))
                    .flex_1()
                    .min_w(px(18.))
                    .overflow_hidden()
                    .rounded(px(7.))
                    .h(px(28.))
                    .gap(px(4.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(include_bytes!("calendar/ClipboardList.svg"), 14.))
                    .when(width >= 54., |d| {
                        d.justify_start()
                            .px(px(5.))
                            .child(div().min_w_0().truncate().child(label))
                    })
                    .on_click(cx.listener(move |app, _, _, cx| app.calendar_open(&id, cx))),
                );
            }
            #[cfg(test)]
            let cell = if marks.len() > 1 {
                self.appearance.observe("calendar-marks", cell)
            } else {
                cell
            };
            all_day = all_day.child(
                cell.id(("all-day", index))
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis(),
            );
            let mut column = div()
                .id(("calendar-day", index))
                .role(Role::Region)
                .aria_label(title.clone())
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(24. * HOUR))
                .border_l_1()
                .border_color(p.ink.opacity(0.08))
                .children((0..=24).map(|hour| {
                    div()
                        .absolute()
                        .top(px(hour as f32 * HOUR))
                        .w_full()
                        .h(px(1.))
                        .bg(p.ink.opacity(0.08))
                }));
            for (slot, lane) in lanes(&items, range.clone()).into_iter().enumerate() {
                column = column.child(self.calendar_slot(
                    lane,
                    &range,
                    tz,
                    (&title, day_width),
                    slot,
                    cx,
                ));
            }
            if date == today {
                let y = minute(tz, &range, now.timestamp().as_millisecond()) * HOUR / 60.;
                column = column.child(
                    div()
                        .absolute()
                        .top(px(y))
                        .w_full()
                        .h(px(1.))
                        .bg(red.opacity(0.75))
                        .child(
                            div()
                                .absolute()
                                .top(px(-2.))
                                .size(px(5.))
                                .rounded_full()
                                .bg(red),
                        ),
                );
            }
            grid = grid.child(column);
        }
        let label = if week {
            l.t("Календарь на неделю", "Weekly calendar")
        } else {
            l.t("Календарь на день", "Daily calendar")
        };
        let all_day_label = l.t("Весь день", "All day");
        let axis_labels = div()
            .relative()
            .flex_none()
            .w(px(axis))
            .text_color(p.muted)
            .text_size(px(12.))
            .line_height(px(18.))
            .children((0..=24).map(|hour| {
                div()
                    .absolute()
                    .right(px(8.))
                    .top(px(hour as f32 * HOUR - 9.))
                    .child(format!("{hour:02}:00"))
            }));
        let axis_labels = self.appearance.observe("calendar-axis", axis_labels);
        let grid = div()
            .flex()
            .flex_none()
            .w_full()
            .h(px(24. * HOUR + 58.) + tail)
            .pt(px(13.))
            .child(section.labels(axis_labels))
            .child(section.columns(grid));
        let header = self.appearance.observe("calendar-week-header", header);
        let frame = div()
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .w_full()
            .when(week, |d| {
                d.min_w(px(axis + COLUMN * 7.)).child(
                    div()
                        .flex()
                        .flex_none()
                        .h(px(43.))
                        .child(div().w(px(axis)).flex_none())
                        .child(section.columns(header)),
                )
            })
            .when(show_all_day, |d| {
                d.child(
                    div()
                        .id("calendar-all-day")
                        .role(Role::Group)
                        .aria_label(all_day_label)
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(36.))
                        .child(
                            section.labels(
                                div()
                                    .w(px(axis))
                                    .flex_none()
                                    .pr(px(8.))
                                    .text_right()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .child(all_day_label),
                            ),
                        )
                        .child(section.columns(all_day)),
                )
            })
            .child(
                div()
                    .id("calendar-scroll")
                    .pb(fade)
                    .role(Role::Region)
                    .aria_label(label)
                    .tab_index(0)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.calendar.scroll)
                    .child(grid),
            );
        div()
            .relative()
            .size_full()
            .min_h_0()
            .pt(px(10.))
            .px(px(18.))
            .flex()
            .flex_col()
            .child(self.calendar_toolbar(
                week,
                today,
                content_width,
                self.summary_button(&entries, tz, cx),
                cx,
            ))
            .child(
                div()
                    .id("calendar-frame")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.calendar.horizontal)
                    .child(frame),
            )
            .when_some(self.calendar.picker, |d, date| {
                d.child(self.month_picker(date, today, tz, cx))
                    .when(self.calendar.period_picker.is_open(), |d| {
                        d.child(self.period_dismiss_area(cx))
                    })
            })
    }

    fn calendar_events(&self) -> &[Value] {
        self.profile.library.settings()["events"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }

    fn calendar_items(&self, first: Date, to: Date, tz: &TimeZone) -> Vec<Item> {
        self.calendar_items_for(first, to, tz, &self.profile.library.entries())
    }

    fn calendar_items_for(
        &self,
        first: Date,
        to: Date,
        tz: &TimeZone,
        entries: &[&resona_library::Entry],
    ) -> Vec<Item> {
        let range = midnight(tz, first)..midnight(tz, to);
        let mut items = occurrences(self.calendar_events(), tz, first, to);
        for &entry in entries {
            if entry.extra.get("deleted") == Some(&Value::Bool(true))
                || entry.extra.get("objectRecord") == Some(&Value::Bool(true))
                || entry
                    .extra
                    .get("dayKey")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
                || entry.kind == "dictation"
                || entry.status == "importing"
            {
                continue;
            }
            let start = entry.created_at;
            let end = entry
                .extra
                .get("endedAt")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| start.saturating_add(entry.duration as i64))
                .max(start);
            if start >= range.end || end < range.start {
                continue;
            }
            let kind = if entry.kind == "meeting" {
                Kind::Meeting
            } else {
                Kind::Note
            };
            let title = if !entry.title.trim().is_empty() {
                entry.title.clone()
            } else if kind == Kind::Meeting {
                self.lang.t("Встреча", "Meeting").into()
            } else {
                self.lang.t("Заметка", "Note").into()
            };
            items.push(Item {
                id: entry.id.clone(),
                kind,
                title,
                start,
                end,
                instance: None,
            });
        }
        items.sort_by_key(|item| (item.start, std::cmp::Reverse(item.end)));
        items
    }

    fn calendar_open(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(entry) = self.profile.library.get(id) {
            self.current = Some(id.to_owned());
            self.tab = self.initial_tab(entry);
            cx.notify();
        }
    }

    fn calendar_toolbar(
        &self,
        week: bool,
        today: Date,
        content_width: Pixels,
        summaries: Option<Div>,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let day = self.calendar.day;
        let compact = content_width <= px(650.);
        let icon_only = content_width <= px(520.) && content_width > px(390.);
        let first = if week { monday(day) } else { day };
        let end = if week { day_offset(first, 6) } else { day };
        let arrow = |forward: bool| {
            let title = match (forward, week) {
                (true, true) => l.t("Следующая неделя", "Next week"),
                (false, true) => l.t("Предыдущая неделя", "Previous week"),
                (true, false) => l.t("Следующий день", "Next day"),
                (false, false) => l.t("Предыдущий день", "Previous day"),
            };
            p.button(title, title)
                .w(px(28.))
                .h(px(30.))
                .rounded(px(6.))
                .child(icon(
                    if forward {
                        include_bytes!("../art/ChevronRight.svg")
                    } else {
                        include_bytes!("../art/ChevronLeft.svg")
                    },
                    17.,
                ))
                .on_click(cx.listener(move |app, _, _, cx| {
                    let delta = if week { 7 } else { 1 };
                    app.calendar
                        .navigate(day_offset(day, if forward { delta } else { -delta }));
                    cx.notify();
                }))
        };
        let choose = format!(
            "{}: {}",
            l.t("Выбрать дату", "Choose date"),
            period(first, end, today, l, false)
        );
        let today_text = l.t("Сегодня", "Today");
        let date_anchor = self.calendar.date_anchor.clone();
        let group = self.segments("calendar-view", 2, usize::from(week), cx);
        let switch = group.row(6.).h(px(36.)).rounded(px(9.)).children(
            [(false, l.t("День", "Day")), (true, l.t("Неделя", "Week"))].map(|(weekly, label)| {
                group
                    .button(usize::from(weekly), label, move |app, index, cx| {
                        let weekly = index == 1;
                        if week != weekly {
                            let next = if weekly { "week" } else { "day" };
                            if let Err(error) = app
                                .profile
                                .library
                                .update_settings(json!({"calendarView":next}))
                            {
                                app.error = Some(error.to_string());
                            }
                            app.calendar.navigate(day);
                            cx.notify();
                        }
                    })
                    .font_weight(FontWeight::NORMAL)
                    .h(px(30.))
                    .w(px(if l == Language::Ru { 68. } else { 54. }))
                    .rounded(px(6.))
            }),
        );
        let tools = div()
            .flex()
            .flex_none()
            .w_full()
            .h(px(36.))
            .gap(px(6.))
            .mb(px(9.))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .p(px(3.))
                    .rounded(px(9.))
                    .gap(px(2.))
                    .bg(p.active)
                    .child(arrow(false))
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .on_children_prepainted(move |children, _, _| {
                                date_anchor.set(children.first().copied());
                            })
                            .child(
                                p.button("choose-date", choose)
                                    .track_focus(
                                        self.calendar.date_focus.get_or_init(|| cx.focus_handle()),
                                    )
                                    .h(px(30.))
                                    .min_w_0()
                                    .px(px(8.))
                                    .rounded(px(6.))
                                    .aria_expanded(self.calendar.picker.is_some())
                                    .child(
                                        div()
                                            .truncate()
                                            .child(period(first, end, today, l, compact)),
                                    )
                                    .on_click(cx.listener(move |app, _, win, cx| {
                                        if app.calendar.picker.is_some() {
                                            app.close_calendar_overlay(win, cx);
                                        } else {
                                            app.calendar.summary_menu = false;
                                            app.calendar.picker = Some(day);
                                            app.calendar
                                                .picker_focus
                                                .get_or_init(|| cx.focus_handle())
                                                .focus(win, cx);
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(arrow(true)),
            )
            .child(
                p.button("today", today_text)
                    .flex_none()
                    .px(px(10.))
                    .h_full()
                    .bg(p.active)
                    .child(today_text)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.calendar.navigate(today);
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .children(summaries)
            .child(switch)
            .child(
                p.primary(
                    p.control("event", l.t("Добавить событие", "Add event")),
                    true,
                )
                .h_full()
                .flex_none()
                .px(px(if icon_only { 10. } else { 12. }))
                .child(icon(include_bytes!("../art/Plus.svg"), 16.))
                .when(!icon_only, |d| d.child(l.t("Событие", "Event")))
                .on_click(cx.listener(|app, _, win, cx| app.open_calendar_event(None, win, cx))),
            );
        #[cfg(test)]
        let tools = self.appearance.observe("calendar-toolbar", tools);
        tools
    }

    fn calendar_slot(
        &self,
        lane: Lane<'_>,
        range: &Range<i64>,
        tz: &TimeZone,
        (day, day_width): (&str, f32),
        index: usize,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let l = self.lang;
        let dark = p.ink.l > 0.5;
        let item = lane.item.clone();
        let start = minute(tz, range, lane.start);
        let end = minute(tz, range, lane.end);
        let duration = (end - start) * HOUR / 60.;
        let height = if duration > 3. {
            duration - 1.
        } else {
            duration.max(1.)
        };
        let from = time_label(start);
        let until = time_label(end);
        let end_label = (from != until).then(|| format!("–{until}"));
        let (kind, tone, fill) = match item.kind {
            Kind::Meeting => (
                l.t("Запись встречи", "Meeting recording"),
                p.ink,
                Hsla::from(rgb(if dark { 0x363943 } else { 0xe9edf4 })),
            ),
            Kind::Note => (
                l.t("Заметка", "Note"),
                Hsla::from(rgb(if dark { 0xefc78a } else { 0x705426 })),
                Hsla::from(rgb(if dark { 0x443725 } else { 0xfbefdc })),
            ),
            Kind::Event => (
                if item.instance.is_some() {
                    l.t("Повторяющееся событие", "Recurring event")
                } else {
                    l.t("Событие", "Event")
                },
                p.accent,
                p.bg.blend(p.accent.opacity(0.12)),
            ),
        };
        let recording = (item.kind != Kind::Event)
            .then(|| self.profile.library.get(&item.id))
            .flatten();
        let incomplete = recording
            .and_then(|entry| entry.extra.get("incompleteAudio"))
            .is_some_and(|value| value == true);
        let imported = incomplete
            || recording
                .and_then(|entry| entry.extra.get("source"))
                .is_some_and(|source| source == "Импорт");
        let imported_label = l.t("Импортировано", "Imported");
        let mut label = format!(
            "{kind}: {} · {day}, {from}{}",
            item.title,
            end_label.as_deref().unwrap_or_default(),
        );
        if imported {
            label.push_str(" · ");
            label.push_str(imported_label);
        }
        let hint = if incomplete {
            format!(
                "{}\n{}",
                label,
                l.t(
                    "Сохранили доступный звук. Часть записи могла не импортироваться.",
                    "The available audio was saved. Part of the recording may be missing."
                )
            )
        } else {
            label.clone()
        };
        let width = day_width / (lane.columns as f32) - 6.;
        let icon_only = width < 39.;
        let wrap = height >= 54. && item.title.trim().contains(char::is_whitespace);
        let mut title = div().flex().items_center().w_full().min_w_0().gap(px(4.));
        if imported {
            title = title.child(icon(include_bytes!("../art/Upload.svg"), 13.).flex_none());
        } else {
            match item.kind {
                Kind::Meeting => {
                    title =
                        title.child(icon(include_bytes!("../art/AudioLines.svg"), 13.).flex_none())
                }
                Kind::Note => {
                    title =
                        title.child(icon(include_bytes!("../art/FileText.svg"), 13.).flex_none())
                }
                Kind::Event if item.instance.is_some() => {
                    title =
                        title.child(icon(include_bytes!("calendar/Repeat2.svg"), 12.).flex_none())
                }
                Kind::Event if icon_only => {
                    title = title
                        .child(icon(include_bytes!("../art/CalendarDays.svg"), 13.).flex_none())
                }
                Kind::Event => (),
            }
        }
        title = if icon_only {
            title.justify_center()
        } else {
            title.child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .when(wrap, |d| d.whitespace_normal().line_clamp(2).max_h(px(30.)))
                    .when(!wrap, |d| d.truncate())
                    .child(item.title.clone()),
            )
        };
        let slot = div();
        #[cfg(test)]
        let slot = if item.kind == Kind::Meeting {
            self.appearance.observe("calendar-meeting", slot)
        } else {
            slot
        };
        let id = if item.kind == Kind::Event {
            ElementId::from(SharedString::from(format!(
                "calendar-event:{}:{:?}:{}",
                item.id, item.instance, range.start
            )))
        } else {
            ElementId::from(("slot", index))
        };
        slot.absolute()
            .top(px(start * HOUR / 60.))
            .h(px(height))
            .px(px(3.))
            .left(relative(lane.index as f32 / lane.columns as f32))
            .w(relative(1. / lane.columns as f32))
            .child(
                calendar_tile(p, id, label, tone, fill, height < 15.)
                    .tooltip(crate::appearance::hint(hint, p))
                    .size_full()
                    .flex_col()
                    .items_start()
                    .justify_start()
                    .gap_0()
                    .overflow_hidden()
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .rounded(px(8.))
                    .when(height >= 15., |d| {
                        d.when(!icon_only, |d| d.pl(px(7.)).pr(px(5.))).child(title)
                    })
                    .when(height >= 34., |d| d.py(px(3.)))
                    .when(height >= 34. && width >= 48., |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_none()
                                .flex_wrap()
                                .w_full()
                                .h(px(15.))
                                .overflow_hidden()
                                .child(div().flex_none().child(from))
                                .children(end_label.map(|end| div().flex_none().child(end))),
                        )
                    })
                    .when(height < 34. || icon_only, |d| d.justify_center())
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if item.kind == Kind::Event {
                            app.open_calendar_event(Some(&item), win, cx)
                        } else {
                            app.calendar_open(&item.id, cx)
                        }
                    })),
            )
    }
}
