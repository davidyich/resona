//! The picker edits a local draft. Apply and Clear are the only writes to the task form.
use super::Form;
use crate::{
    Resona,
    calendar::{day_offset, month, weekday},
    editor::{Editor, EditorEvent},
    picker::Panel,
    scrollbar::Scrollbar,
    settings::ACTION_HEIGHT,
    style::{Language, Palette, icon, tabular_numbers},
};
use gpui::{prelude::*, *};
use jiff::{
    Span, Timestamp,
    civil::{Date, DateTime, Time, date, time},
    tz::{AmbiguousOffset, TimeZone},
};
use std::cell::OnceCell;

pub(super) const TRIGGER_WIDTH: f32 = 184.;
const PANEL_WIDTH: f32 = 252.;
const WEEKS: usize = 6;
const FIRST_WEEK_ROW: usize = 2; // The month header and weekday labels precede the grid.
const TIME_ROW: usize = FIRST_WEEK_ROW + WEEKS;
const ACTIONS_ROW: usize = TIME_ROW + 1;

#[derive(Default)]
pub(super) struct Schedule {
    trigger: OnceCell<FocusHandle>,
    draft: Option<Draft>,
}

impl Schedule {
    pub(super) fn dismiss(&mut self) {
        self.draft = None;
    }
}

struct Draft {
    starting: Option<DateTime>,
    selected: Date,
    cursor: Date,
    input: Entity<Editor>,
    previous: FocusHandle,
    next: FocusHandle,
    day: FocusHandle,
    clear: FocusHandle,
    cancel: FocusHandle,
    apply: FocusHandle,
    scroll: ScrollHandle,
    scrollbar: Scrollbar,
    show_error: bool,
}

impl Draft {
    fn reveal_day(&self) {
        let first = self.cursor.first_of_month();
        let slot =
            (first.weekday().to_monday_zero_offset() as usize) + (self.cursor.day() as usize - 1);
        self.scroll.scroll_to_item(FIRST_WEEK_ROW + slot / 7);
    }

    fn candidate(&self, cx: &App, tz: &TimeZone) -> Result<Candidate, Problem> {
        let clock = parse_time(self.input.read(cx).value()).ok_or(Problem::Time)?;
        if self.starting.is_some_and(|start| {
            start.date() == self.selected
                && (start.hour(), start.minute()) == (clock.hour(), clock.minute())
        }) {
            // Keep the original value at the form boundary so its stored timestamp
            // keeps both its precision and its occurrence in a repeated local hour.
            return Ok(Candidate::Unchanged);
        }
        let start = self.selected.to_datetime(clock);
        let local = tz.to_ambiguous_timestamp(start);
        let repeated = match local.offset() {
            AmbiguousOffset::Gap { .. } => return Err(Problem::Gap),
            AmbiguousOffset::Fold { .. } => true,
            AmbiguousOffset::Unambiguous { .. } => false,
        };
        // The form resolves civil time with Jiff's compatible policy: the first
        // occurrence of a fold. Check timestamp range here as well.
        local.compatible().map_err(|_| Problem::Range)?;
        Ok(Candidate::Changed { start, repeated })
    }
}

enum Candidate {
    Unchanged,
    Changed { start: DateTime, repeated: bool },
}

enum Problem {
    Time,
    Gap,
    Range,
}

impl Problem {
    fn message(self, l: Language) -> &'static str {
        match self {
            Self::Time => l.t(
                "Введите время в формате ЧЧ:ММ.",
                "Enter a time in HH:MM format.",
            ),
            Self::Gap => l.t(
                "Это время пропущено при переводе часов. Выберите другое.",
                "The clocks skip this time. Choose another time.",
            ),
            Self::Range => l.t(
                "Выберите другую дату или время.",
                "Choose another date or time.",
            ),
        }
    }
}

fn parse_time(input: &str) -> Option<Time> {
    let input = input.trim();
    let (hours, minutes) = match input.split_once(':') {
        Some(parts) => parts,
        None if matches!(input.len(), 3 | 4) => input.split_at_checked(input.len() - 2)?,
        None => return None,
    };
    if !(1..=2).contains(&hours.len())
        || minutes.len() != 2
        || !hours
            .bytes()
            .chain(minutes.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Time::new(hours.parse().ok()?, minutes.parse().ok()?, 0, 0).ok()
}

fn move_day(day: Date, key: &str, shift: bool) -> Option<Date> {
    let weekday = i32::from(day.weekday().to_monday_zero_offset());
    let span = match key {
        "left" => Span::new().days(-1),
        "right" => Span::new().days(1),
        "up" => Span::new().days(-7),
        "down" => Span::new().days(7),
        "home" => Span::new().days(-weekday),
        "end" => Span::new().days(6 - weekday),
        "pageup" => Span::new().months(if shift { -12 } else { -1 }),
        "pagedown" => Span::new().months(if shift { 12 } else { 1 }),
        _ => return None,
    };
    day.checked_add(span).ok()
}

fn date_label(day: Date, l: Language) -> String {
    let name = month(day, l, false);
    match l {
        Language::Ru => format!("{} {name} {}", day.day(), day.year()),
        Language::En => format!("{name} {}, {}", day.day(), day.year()),
    }
}

impl Resona {
    fn open_task_schedule(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.tasks.editor.as_mut().filter(|form| !form.remove) else {
            return;
        };
        if form.when.draft.is_some() {
            self.close_task_schedule(win, cx);
            return;
        }
        form.picker = None;
        let l = self.lang;
        let starting = form
            .schedule
            .read(cx)
            .value()
            .trim()
            .parse::<DateTime>()
            .ok();
        let selected = starting.map_or_else(
            || Timestamp::now().to_zoned(TimeZone::system()).date(),
            DateTime::date,
        );
        let clock = starting.map_or(time(9, 0, 0, 0), DateTime::time);
        let input = cx.new(|cx| {
            Editor::new(
                clock.strftime("%H:%M").to_string(),
                l.t("ЧЧ:ММ", "HH:MM").into(),
                false,
                cx,
            )
            .label(l.t("Время начала", "Start time"))
            .clock()
        });
        cx.subscribe_in(&input, win, |app, input, event, win, cx| {
            let Some(draft) = app
                .tasks
                .editor
                .as_mut()
                .and_then(|form| form.when.draft.as_mut())
                .filter(|draft| draft.input == *input)
            else {
                return;
            };
            match event {
                EditorEvent::Submit => app.apply_task_schedule(false, win, cx),
                EditorEvent::Escape => {
                    app.close_task_schedule(win, cx);
                }
                EditorEvent::Change => {
                    draft.show_error = false;
                    cx.notify();
                }
            }
        })
        .detach();
        let draft = Draft {
            starting,
            selected,
            cursor: selected,
            input,
            previous: cx.focus_handle(),
            next: cx.focus_handle(),
            day: cx.focus_handle(),
            clear: cx.focus_handle(),
            cancel: cx.focus_handle(),
            apply: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            scrollbar: Scrollbar::default(),
            show_error: false,
        };
        draft.day.focus(win, cx);
        draft.reveal_day();
        form.when.draft = Some(draft);
        cx.notify();
    }

    pub(super) fn close_task_schedule(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(form) = self.tasks.editor.as_mut() else {
            return false;
        };
        if form.when.draft.take().is_none() {
            return false;
        }
        if let Some(trigger) = form.when.trigger.get() {
            trigger.focus(win, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn task_schedule_tab(
        &mut self,
        reverse: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(draft) = self
            .tasks
            .editor
            .as_ref()
            .and_then(|form| form.when.draft.as_ref())
        else {
            return false;
        };
        let clock = draft.input.focus_handle(cx);
        let stops = [
            (&draft.previous, 0),
            (&draft.next, 0),
            (&draft.day, FIRST_WEEK_ROW),
            (&clock, TIME_ROW),
            (&draft.clear, ACTIONS_ROW),
            (&draft.cancel, ACTIONS_ROW),
            (&draft.apply, ACTIONS_ROW),
        ];
        let next = match stops.iter().position(|(focus, _)| focus.is_focused(win)) {
            Some(i) if reverse => (i + stops.len() - 1) % stops.len(),
            Some(i) => (i + 1) % stops.len(),
            None => 2,
        };
        let (focus, row) = stops[next];
        focus.focus(win, cx);
        if focus == &draft.day {
            draft.reveal_day();
        } else {
            draft.scroll.scroll_to_item(row);
        }
        if focus == &clock {
            draft
                .input
                .update(cx, |input, cx| input.select_all_text(win, cx));
        }
        cx.notify();
        true
    }

    fn browse_task_schedule(
        &mut self,
        key: &str,
        shift: bool,
        keep_header: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(draft) = self
            .tasks
            .editor
            .as_mut()
            .and_then(|form| form.when.draft.as_mut())
        else {
            return false;
        };
        let Some(day) = move_day(draft.cursor, key, shift) else {
            return false;
        };
        draft.cursor = day;
        if keep_header {
            draft.scroll.scroll_to_item(0);
        } else {
            draft.reveal_day();
        }
        cx.notify();
        true
    }

    fn choose_task_schedule(&mut self, day: Date, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(draft) = self
            .tasks
            .editor
            .as_mut()
            .and_then(|form| form.when.draft.as_mut())
        {
            draft.selected = day;
            draft.cursor = day;
            draft.show_error = false;
            draft.day.focus(win, cx);
            draft.reveal_day();
            cx.notify();
        }
    }

    fn apply_task_schedule(&mut self, clear: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.tasks.editor.as_mut() else {
            return;
        };
        let Some(draft) = form.when.draft.as_mut() else {
            return;
        };
        let value = if clear {
            Some(String::new())
        } else {
            match draft.candidate(cx, &TimeZone::system()) {
                Ok(Candidate::Unchanged) => None,
                Ok(Candidate::Changed { start, .. }) => {
                    Some(start.strftime("%Y-%m-%d %H:%M").to_string())
                }
                Err(_) => {
                    draft.show_error = true;
                    draft.input.focus_handle(cx).focus(win, cx);
                    draft
                        .input
                        .update(cx, |input, cx| input.select_all_text(win, cx));
                    draft.scroll.scroll_to_item(TIME_ROW);
                    cx.notify();
                    return;
                }
            }
        };
        if let Some(value) = value {
            form.schedule
                .update(cx, |input, cx| input.set_value(value, cx));
            form.error = None;
        }
        self.close_task_schedule(win, cx);
    }

    pub(super) fn task_schedule(&self, form: &Form, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let label = l.t("Дата и время начала", "Start date and time");
        let value = form.schedule.read(cx).value();
        let date = value.trim().parse::<DateTime>().ok();
        let text = date.map_or_else(
            || l.t("Дата и время", "Date and time").to_owned(),
            |start| {
                format!(
                    "{} · {}",
                    start.strftime(l.t("%d.%m.%Y", "%m/%d/%Y")),
                    start.strftime("%H:%M")
                )
            },
        );
        let accessible = date.map_or_else(
            || text.clone(),
            |start| {
                format!(
                    "{}, {}",
                    date_label(start.date(), l),
                    start.strftime("%H:%M")
                )
            },
        );
        let open = form.when.draft.as_ref();
        let focus = form
            .when
            .trigger
            .get_or_init(|| cx.focus_handle().tab_index(0).tab_stop(true));
        let trigger = self
            .setting_field(
                p.control("task-schedule", label)
                    .track_focus(focus)
                    .aria_value(accessible)
                    .aria_expanded(open.is_some())
                    .text_size(px(12.))
                    .w_full()
                    .min_w_0()
                    .h_full()
                    .px(px(10.))
                    .justify_between()
                    .gap(px(6.))
                    .child(
                        icon(include_bytes!("../../../art/CalendarDays.svg"), 14.)
                            .flex_none()
                            .text_color(p.muted),
                    )
                    .child(div().min_w_0().flex_1().truncate().child(text))
                    .child(
                        icon(include_bytes!("../../../art/ChevronDown.svg"), 14.)
                            .flex_none()
                            .text_color(p.muted),
                    ),
            )
            .hover(|style| style.bg(p.field_hover()))
            .when(open.is_some(), |el| el.bg(p.field_hover()))
            .on_click(cx.listener(|app, _, win, cx| app.open_task_schedule(win, cx)))
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                if event.keystroke.modifiers.modified()
                    || !matches!(event.keystroke.key.as_str(), "up" | "down")
                {
                    return;
                }
                app.open_task_schedule(win, cx);
                win.prevent_default();
                cx.stop_propagation();
            }));
        let trigger = trigger.when_some(open, |trigger, draft| {
            let scroll = draft.scroll.clone();
            trigger.on_mouse_down_out(cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                if !scroll.bounds().contains(&event.position)
                    && let Some(form) = &mut app.tasks.editor
                {
                    form.when.dismiss();
                    cx.notify();
                }
            }))
        });
        let field = self.appearance.observe(
            "task-schedule",
            div()
                .relative()
                .flex_none()
                .min_w_0()
                .w(px(TRIGGER_WIDTH))
                .max_w_full()
                .h(px(ACTION_HEIGHT))
                .child(trigger),
        );
        let Some(draft) = open else { return field };
        let tz = TimeZone::system();
        let notice = match draft.candidate(cx, &tz) {
            Err(problem) if draft.show_error => Some((problem.message(l), true)),
            Ok(Candidate::Changed { repeated: true, .. }) => Some((
                l.t(
                    "Часы покажут это время дважды. Будет выбрано более раннее.",
                    "The clocks show this time twice. The earlier occurrence will be used.",
                ),
                false,
            )),
            _ => None,
        };
        let face = PanelFace {
            l,
            p,
            today: Timestamp::now().to_zoned(tz).date(),
            selected: draft.selected,
            cursor: draft.cursor,
            time: draft.input.read(cx).value().into(),
            notice,
            clock_field_style: self
                .setting_field(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .w(px(100.))
                        .h(px(ACTION_HEIGHT))
                        .px(px(9.))
                        .rounded(px(9.)),
                )
                .style()
                .clone(),
        };
        let panel = div()
            .id("task-schedule-popup")
            .role(Role::Dialog)
            .aria_label(label)
            .occlude()
            .w(px(PANEL_WIDTH))
            .p(px(4.))
            .rounded(px(13.))
            .bg(p.popup_surface(28.))
            .shadow(p.floating_shadow())
            .flex()
            .flex_col()
            .gap(px(4.))
            .on_key_down(cx.listener(|app, event: &KeyDownEvent, win, cx| {
                if event.keystroke.key == "escape" && app.close_task_schedule(win, cx) {
                    win.prevent_default();
                    cx.stop_propagation();
                }
            }));
        field.child(
            Panel::new(face.render(panel, Some((draft, cx))))
                .track(&draft.scroll, &draft.scrollbar, p.ink)
                .exit_content(move |view| face.render(view, None)),
        )
    }
}

type Live<'a> = Option<(&'a Draft, &'a Context<'a, Resona>)>;

// Render the same face on exit without the live panel's editor, roles, or handlers.
struct PanelFace {
    l: Language,
    p: Palette,
    today: Date,
    selected: Date,
    cursor: Date,
    time: SharedString,
    notice: Option<(&'static str, bool)>,
    clock_field_style: StyleRefinement,
}

impl PanelFace {
    fn render(&self, panel: Stateful<Div>, live: Live<'_>) -> Stateful<Div> {
        let first = self.cursor.first_of_month();
        let leading = i32::from(first.weekday().to_monday_zero_offset());
        panel
            .child(self.header(live))
            .child(div().flex().flex_none().children((0..7).map(|day| {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .text_size(px(11.))
                    .text_color(self.p.muted)
                    .child(weekday(day_offset(date(2024, 1, 1), day), self.l))
            })))
            .children((0..WEEKS).map(|week| {
                div().flex().flex_none().children((0..7).map(|col| {
                    let slot = week * 7 + col;
                    let day = first
                        .checked_add(Span::new().days(slot as i32 - leading))
                        .ok();
                    self.day(slot, day, live)
                }))
            }))
            .child(self.clock(live))
            .child(self.actions(live))
    }

    fn header(&self, live: Live<'_>) -> Div {
        let button = |next| {
            let (id, label, glyph, key) = if next {
                (
                    "task-schedule-next",
                    self.l.t("Следующий месяц", "Next month"),
                    include_bytes!("../../../art/ChevronRight.svg").as_slice(),
                    "pagedown",
                )
            } else {
                (
                    "task-schedule-previous",
                    self.l.t("Предыдущий месяц", "Previous month"),
                    include_bytes!("../../../art/ChevronLeft.svg").as_slice(),
                    "pageup",
                )
            };
            let button = self.p.button(id, label).size(px(ACTION_HEIGHT)).flex_none();
            decorative_on_exit(button, live)
                .child(icon(glyph, 16.))
                .when_some(live, |button, (draft, cx)| {
                    button
                        .track_focus(if next { &draft.next } else { &draft.previous })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.browse_task_schedule(key, false, true, cx);
                        }))
                })
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(button(false))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!(
                        "{} {}",
                        month(self.cursor, self.l, true),
                        self.cursor.year()
                    )),
            )
            .child(button(true))
    }

    fn day(&self, slot: usize, day: Option<Date>, live: Live<'_>) -> Stateful<Div> {
        let id = ("task-schedule-day", slot);
        let Some(day) = day else {
            return div().id(id).flex_1().min_w_0().h(px(30.));
        };
        let p = self.p;
        let active = day == self.cursor;
        let selected = day == self.selected;
        let today = day == self.today;
        let label = date_label(day, self.l);
        let button = if selected {
            p.control(id, label)
                .bg(p.accent.opacity(0.20))
                .hover(|s| s.bg(p.accent.opacity(0.28)))
        } else {
            p.button(id, label)
        };
        let button = button
            .flex_1()
            .min_w_0()
            .h(px(30.))
            .font_features(tabular_numbers())
            .when(day.month() != self.cursor.month(), |b| {
                b.text_color(p.muted)
            })
            .when(today, |b| b.font_weight(FontWeight::SEMIBOLD).underline())
            .when(selected, |b| b.text_color(p.ink))
            .focus_visible(|s| {
                s.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), p.accent)
                        .spread_radius(px(0.5))
                        .inset(),
                ])
            });
        decorative_on_exit(button, live)
            .child(day.day().to_string())
            .when_some(live, |button, (draft, cx)| {
                button
                    .aria_toggled(selected.into())
                    .when(today, |b| b.aria_description(self.l.t("Сегодня", "Today")))
                    .when(!active, |b| b.tab_stop(false))
                    .when(active, |b| {
                        b.track_focus(&draft.day).on_key_down(cx.listener(
                            |app, event: &KeyDownEvent, win, cx| {
                                let key = &event.keystroke;
                                let mods = key.modifiers;
                                if mods.alt || mods.control || mods.platform {
                                    return;
                                }
                                if app.browse_task_schedule(&key.key, mods.shift, false, cx) {
                                    win.prevent_default();
                                    cx.stop_propagation();
                                }
                            },
                        ))
                    })
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.choose_task_schedule(day, win, cx);
                    }))
            })
    }

    fn clock(&self, live: Live<'_>) -> Div {
        let mut field = div();
        *field.style() = self.clock_field_style.clone();
        let field =
            field
                .font_features(tabular_numbers())
                .child(div().flex_1().min_w_0().h_full().map(|field| match live {
                    Some((draft, _)) => field.child(draft.input.clone()),
                    None => field.flex().items_center().child(self.time.clone()),
                }));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .pl(px(8.))
                    .child(self.l.t("Время", "Time"))
                    .child(field),
            )
            .when_some(self.notice, |row, (notice, error)| {
                row.child(
                    div()
                        .id("task-schedule-notice")
                        .when(error && live.is_some(), |d| d.role(Role::Alert))
                        .px(px(8.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .child(notice),
                )
            })
    }

    fn actions(&self, live: Live<'_>) -> Div {
        let p = self.p;
        let clear = self.l.t("Очистить", "Clear");
        let cancel = self.l.t("Отмена", "Cancel");
        let apply = self.l.t("Применить", "Apply");
        div()
            .flex()
            .flex_none()
            .gap(px(4.))
            .child(
                decorative_on_exit(p.button("task-schedule-clear", clear), live)
                    .h(px(ACTION_HEIGHT))
                    .px(px(8.))
                    .child(clear)
                    .when_some(live, |b, (draft, cx)| {
                        b.track_focus(&draft.clear).on_click(
                            cx.listener(|app, _, win, cx| app.apply_task_schedule(true, win, cx)),
                        )
                    }),
            )
            .child(
                decorative_on_exit(p.button("task-schedule-cancel", cancel), live)
                    .h(px(ACTION_HEIGHT))
                    .ml_auto()
                    .px(px(8.))
                    .child(cancel)
                    .when_some(live, |b, (draft, cx)| {
                        b.track_focus(&draft.cancel)
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.close_task_schedule(win, cx);
                            }))
                    }),
            )
            .child(
                decorative_on_exit(
                    p.primary(p.control("task-schedule-apply", apply), true),
                    live,
                )
                .h(px(ACTION_HEIGHT))
                .px(px(8.))
                .child(apply)
                .when_some(live, |b, (draft, cx)| {
                    b.track_focus(&draft.apply).on_click(
                        cx.listener(|app, _, win, cx| app.apply_task_schedule(false, win, cx)),
                    )
                }),
            )
    }
}

fn decorative_on_exit(mut button: Stateful<Div>, live: Live<'_>) -> Stateful<Div> {
    if live.is_some() {
        button
    } else {
        let mut face = div().id(Element::id(&button).expect("schedule button has an ID"));
        *face.style() = button.style().clone();
        face
    }
}

#[cfg(test)]
mod tests {
    use super::{date, move_day, parse_time, time};
    #[test]
    fn accepts_compact_times_and_handles_shorter_months() {
        for value in ["930", "0930", "09:30", "9:30"] {
            assert_eq!(parse_time(value), Some(time(9, 30, 0, 0)));
        }
        for value in ["", "24:00", "12:64", "9:5", "а07"] {
            assert!(parse_time(value).is_none());
        }
        assert_eq!(
            move_day(date(2024, 1, 31), "pagedown", false),
            Some(date(2024, 2, 29))
        );
        assert_eq!(
            move_day(date(2024, 2, 29), "pagedown", true),
            Some(date(2025, 2, 28))
        );
    }
}
