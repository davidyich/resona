use super::{Resona, month};
use crate::style::{Language, icon};
use gpui::{prelude::*, *};
use jiff::{Span, civil::Date};
use std::{
    cell::OnceCell,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Period {
    Month,
    Year,
}

impl Period {
    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Month => l.t("Месяц", "Month"),
            Self::Year => l.t("Год", "Year"),
        }
    }

    fn value(self, date: Date, l: Language) -> String {
        match self {
            Self::Month => month(date, l, true).into(),
            Self::Year if l == Language::Zh => format!("{}年", date.year()),
            Self::Year => date.year().to_string(),
        }
    }

    fn choices(self, date: Date) -> Vec<Date> {
        let period = i16::from(date.month());
        match self {
            Self::Month => (1 - period..=12 - period)
                .filter_map(|offset| date.checked_add(Span::new().months(offset)).ok())
                .collect(),
            Self::Year => (-10..=10)
                .filter_map(|offset| date.checked_add(Span::new().years(offset)).ok())
                .collect(),
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Month => "calendar-month-options",
            Self::Year => "calendar-year-options",
        }
    }
}

struct Options {
    period: Period,
    dates: Vec<Date>,
    active: usize,
    search: Option<(Instant, String)>,
}

#[derive(Default)]
pub(super) struct PeriodPicker {
    open: Option<Options>,
    triggers: [OnceCell<FocusHandle>; 2],
    focused: OnceCell<FocusHandle>,
    scroll: ScrollHandle,
    indicator: crate::scrollbar::Scrollbar,
}

impl PeriodPicker {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn dismiss(&mut self) {
        self.open = None;
    }

    pub fn close(&mut self, win: &mut Window, cx: &mut App) -> bool {
        let Some(options) = self.open.take() else {
            return false;
        };
        self.trigger(options.period, cx).focus(win, cx);
        true
    }

    fn trigger(&self, period: Period, cx: &App) -> &FocusHandle {
        self.triggers[period as usize].get_or_init(|| cx.focus_handle())
    }

    fn show(&mut self, period: Period, date: Date, win: &mut Window, cx: &mut App) {
        let dates = period.choices(date);
        let active = dates
            .iter()
            .position(|choice| *choice == date)
            .unwrap_or_default();
        self.open = Some(Options {
            period,
            dates,
            active,
            search: None,
        });
        self.scroll.set_offset(Point::default());
        self.center(active);
        self.focused
            .get_or_init(|| cx.focus_handle())
            .focus(win, cx);
    }

    fn move_focus(&mut self, ev: &KeyDownEvent, l: Language) -> bool {
        let Some(options) = &mut self.open else {
            return false;
        };
        let key = &ev.keystroke;
        let last = options.dates.len().saturating_sub(1);
        options.active = match key.key.as_str() {
            "up" => options.active.saturating_sub(1),
            "down" => (options.active + 1).min(last),
            "home" => 0,
            "end" => last,
            character
                if character.chars().count() == 1
                    && !key.modifiers.alt
                    && !key.modifiers.control
                    && !key.modifiers.platform =>
            {
                let now = Instant::now();
                let character = character.to_lowercase();
                let mut query = options
                    .search
                    .take()
                    .filter(|(time, _)| now.duration_since(*time) < Duration::from_millis(550))
                    .map(|(_, text)| text)
                    .unwrap_or_default();
                query.push_str(&character);
                let prefix = if query.chars().all(|c| character.starts_with(c)) {
                    &character
                } else {
                    &query
                };
                let next = options.dates.iter().position(|&date| {
                    options
                        .period
                        .value(date, l)
                        .to_lowercase()
                        .starts_with(prefix)
                });
                options.search = Some((now, query));
                next.unwrap_or(options.active)
            }
            _ => return false,
        };
        let active = options.active;
        let offset = self.scroll.offset().y;
        let visible = self.scroll.bounds().inset(px(14.));
        if self.scroll.bounds_for_item(active).is_none_or(|row| {
            row.top() + offset < visible.top() || row.bottom() + offset > visible.bottom()
        }) {
            self.center(active);
        }
        true
    }

    fn center(&self, active: usize) {
        if active > 3 {
            self.scroll.scroll_to_top_of_item(active - 3);
        } else {
            self.scroll.set_offset(Point::default());
        }
    }
}

impl Resona {
    pub(super) fn period_trigger(&self, period: Period, date: Date, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let picker = &self.calendar.period_picker;
        let open = picker
            .open
            .as_ref()
            .filter(|options| options.period == period);
        let value = period.value(date, self.lang);
        let label = period.label(self.lang);
        let height = px(30.);
        let trigger = p
            .button(("calendar-period-trigger", period as usize), label)
            .role(Role::ComboBox)
            .aria_expanded(open.is_some())
            .aria_value(value.clone())
            .track_focus(picker.trigger(period, cx))
            .size_full()
            .px(px(6.))
            .justify_between()
            .gap(px(4.))
            .rounded(px(7.))
            .bg(p.panel)
            .child(div().min_w_0().truncate().child(value))
            .child(
                icon(include_bytes!("../../art/ChevronDown.svg"), 13.)
                    .flex_none()
                    .text_color(p.muted),
            )
            .on_click(cx.listener(move |app, _, win, cx| {
                app.calendar.period_picker.show(period, date, win, cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                if matches!(ev.keystroke.key.as_str(), "up" | "down" | "home" | "end") {
                    app.calendar.period_picker.show(period, date, win, cx);
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        let control = div().relative().min_w_0().h(height).child(trigger);
        let Some(open) = open else {
            return control;
        };
        let options = self.period_options(date, open, cx);
        control.child(options)
    }

    fn period_options(
        &self,
        date: Date,
        open: &Options,
        cx: &Context<Self>,
    ) -> crate::picker::Panel {
        let p = self.palette;
        let period = open.period;
        let mut rows = crate::picker::ExitRows::default();
        let list = div()
            .id(period.id())
            .role(Role::ListBox)
            .aria_label(period.label(self.lang))
            .w(px(152.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(5.))
            .rounded(px(12.))
            .bg(p.popup_surface(28.))
            .shadow(p.floating_shadow())
            .occlude()
            .on_key_down(cx.listener(|app, ev: &KeyDownEvent, win, cx| {
                if ev.keystroke.key == "tab" {
                    app.close_calendar_overlay(win, cx);
                    if ev.keystroke.modifiers.shift {
                        win.focus_prev(cx);
                    } else {
                        win.focus_next(cx);
                    }
                } else if ev.keystroke.key == "escape" {
                    app.close_calendar_overlay(win, cx);
                } else if !app.calendar.period_picker.move_focus(ev, app.lang) {
                    return;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .children(
                open.dates
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(index, choice)| {
                        let label = period.value(choice, self.lang);
                        p.menu_item(("calendar-period-option", index), label.clone())
                            .role(Role::ListBoxOption)
                            .aria_selected(choice == date)
                            .tab_stop(false)
                            .when(index == open.active, |d| {
                                d.track_focus(
                                    self.calendar
                                        .period_picker
                                        .focused
                                        .get_or_init(|| cx.focus_handle()),
                                )
                                .bg(p.menu_hover())
                            })
                            .h(px(32.))
                            .flex_none()
                            .justify_start()
                            .px(px(8.))
                            .rounded(px(7.))
                            .map(|option| {
                                rows.row(option, move |option| {
                                    option
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(label.clone()),
                                        )
                                        .when(choice == date, |d| {
                                            d.child(
                                                icon(include_bytes!("../../art/Check.svg"), 13.)
                                                    .text_color(p.ink),
                                            )
                                        })
                                })
                            })
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.calendar.picker = Some(choice);
                                app.close_calendar_overlay(win, cx);
                            }))
                    }),
            );
        let picker = &self.calendar.period_picker;
        crate::picker::Panel::new(list)
            .exit_rows(rows)
            .frame(self.appearance.observe(period.id(), div()))
            .limit(px(240.))
            .track(&picker.scroll, &picker.indicator, p.ink)
    }

    pub(super) fn period_dismiss_area(&self, cx: &Context<Self>) -> Deferred {
        // Keep the outside hitbox active through mouse-up so the dismissing
        // click cannot also activate a day or toolbar button beneath it.
        deferred(
            anchored().position(Point::default()).child(
                div()
                    .id("calendar-period-dismiss")
                    .w(self.profile.size.width)
                    .h(self.profile.size.height)
                    .occlude()
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.close_calendar_overlay(win, cx);
                    })),
            ),
        )
        .with_priority(1)
    }
}
