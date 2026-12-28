use super::*;

struct Action {
    label: String,
    glyph: &'static [u8],
    run: Command,
}

enum Command {
    Open(String),
    Create(bool),
}
impl Command {
    fn perform(&self, app: &mut Resona, win: &mut Window, cx: &mut Context<Resona>) {
        app.calendar.summary_menu = false;
        app.calendar
            .summary_focus
            .get()
            .unwrap_or(&app.focus)
            .focus(win, cx);
        match self {
            Command::Open(id) => app.calendar_open(id, cx),
            Command::Create(ai) => app.summarize_day(*ai, cx),
        }
        cx.notify();
    }
}

impl Resona {
    pub(in crate::calendar) fn summary_button(
        &self,
        entries: &[&Entry],
        tz: &TimeZone,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let p = self.palette;
        let l = self.lang;
        let day = self.calendar.day;
        let key = day.to_string();
        let range = midnight(tz, day)..midnight(tz, day_offset(day, 1));
        let prefs = self.profile.library.settings();
        let summaries = entries
            .iter()
            .copied()
            .filter(|e| {
                e.kind == "note"
                    && included(e)
                    && e.extra.get("dayKey").and_then(Value::as_str) == Some(&key)
            })
            .collect::<Vec<_>>();
        let regenerate = summaries.iter().any(|e| {
            !e.extra
                .get("digestKey")
                .and_then(Value::as_str)
                .is_some_and(|k| k.starts_with("weekly/"))
        });
        let available = entries.iter().any(|e| {
            meeting(e, &range)
                && e.status != "importing"
                && e.extra
                    .get("dayKey")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                && (!e.notes.trim().is_empty()
                    || e.segments.iter().any(|s| !s.text.trim().is_empty())
                    || e.objects.iter().any(|o| visible(prefs, o)))
        });
        if summaries.is_empty() && !available {
            return None;
        }

        let open = l.t("Открыть выжимку", "Open summary");
        let mut actions = summaries
            .iter()
            .enumerate()
            .map(|(index, e)| Action {
                label: if summaries.len() == 1 {
                    open.to_owned()
                } else {
                    format!("{}. {}", index + 1, e.title)
                },
                glyph: include_bytes!("../../../art/FileText.svg"),
                run: Command::Open(e.id.clone()),
            })
            .collect::<Vec<_>>();
        if available
            && !self.calendar.summary_busy()
            && !self.archive.busy()
            && !self.storage.busy()
            && !self.schedule.busy()
        {
            actions.push(Action {
                label: if regenerate {
                    l.t("Обновить выжимку локально", "Regenerate summary locally")
                } else {
                    l.t("Создать выжимку локально", "Create summary locally")
                }
                .into(),
                glyph: if regenerate {
                    include_bytes!("../RefreshCw.svg")
                } else {
                    include_bytes!("../FilePlus2.svg")
                },
                run: Command::Create(false),
            });
            if has_key(prefs) {
                let name = super::super::schedules::provider_name(provider(prefs));
                let prefix = if regenerate {
                    l.t("Обновить выжимку с", "Regenerate summary with")
                } else {
                    l.t("Создать выжимку с", "Create summary with")
                };
                actions.push(Action {
                    label: format!("{prefix} {name}"),
                    glyph: include_bytes!("../../../art/Sparkles.svg"),
                    run: Command::Create(true),
                });
            }
        }
        let menu = actions.len() > 1;
        let shown = menu && self.calendar.summary_menu;
        let label = if !summaries.is_empty() {
            if menu {
                l.t("Выжимки", "Summaries")
            } else {
                open
            }
        } else if self.calendar.pending_day == Some(day) {
            l.t("Готовим выжимку…", "Creating summary…")
        } else {
            l.t("Создать выжимку", "Create summary")
        };
        let mut trigger = p
            .button("summary-day", label)
            .track_focus(
                self.calendar
                    .summary_focus
                    .get_or_init(|| cx.focus_handle()),
            )
            .size(px(36.))
            .tooltip(crate::appearance::hint(label, p))
            .when(
                summaries.is_empty() && self.calendar.pending_day == Some(day),
                |d| d.child(crate::style::spinner(p.muted)),
            )
            .when(
                !summaries.is_empty() || self.calendar.pending_day != Some(day),
                |d| d.child(icon(include_bytes!("../ClipboardList.svg"), 17.)),
            );
        if menu {
            trigger = trigger
                .aria_expanded(shown)
                .when(shown, |d| d.bg(p.active))
                .on_click(cx.listener(move |app, _, win, cx| {
                    app.calendar.summary_menu = !shown;
                    app.calendar.summary_scroll.set_offset(Point::default());
                    app.calendar.picker = None;
                    if let Some(focus) = app.calendar.summary_focus.get() {
                        focus.focus(win, cx);
                    }
                    cx.notify();
                }));
        } else if let Some(action) = actions.pop() {
            trigger = trigger
                .on_click(cx.listener(move |app, _, win, cx| action.run.perform(app, win, cx)));
        } else {
            trigger = trigger.opacity(0.45).cursor_default().tab_stop(false);
        }
        let anchor = self.calendar.summary_anchor.clone();
        let mut button = div()
            .flex_none()
            .relative()
            .size(px(36.))
            .on_children_prepainted(move |children, _, _| anchor.set(children.first().copied()))
            .child(trigger);
        if shown {
            let mut rows = crate::picker::ExitRows::default();
            let popup = div()
                .id("calendar-summary-actions")
                .role(Role::Menu)
                .aria_label(label)
                .w(px(316.))
                .flex()
                .flex_col()
                .p(px(5.))
                .gap(px(2.))
                .bg(p.card)
                .occlude()
                .shadow(p.floating_shadow())
                .rounded(px(12.))
                .on_mouse_down_out(cx.listener(|app, ev: &MouseDownEvent, _, cx| {
                    if !app
                        .calendar
                        .summary_anchor
                        .get()
                        .is_some_and(|bounds| bounds.contains(&ev.position))
                    {
                        app.calendar.summary_menu = false;
                        cx.notify();
                    }
                }))
                .children(actions.into_iter().enumerate().map(|(i, a)| {
                    let Action { label, glyph, run } = a;
                    let option = p
                        .menu_item(("summary-action", i), label.clone())
                        .role(Role::MenuItem)
                        .flex_none()
                        .h(px(34.))
                        .w_full()
                        .justify_start()
                        .px(px(10.));
                    rows.row(option, move |option| {
                        option
                            .child(icon(glyph, 15.))
                            .child(div().truncate().child(label.clone()))
                    })
                    .on_click(cx.listener(move |app, _, win, cx| run.perform(app, win, cx)))
                }));
            button = button.child(
                crate::picker::Panel::new(popup)
                    .exit_rows(rows)
                    .align_right()
                    .limit(px(260.))
                    .track(
                        &self.calendar.summary_scroll,
                        &self.calendar.summary_indicator,
                        p.ink,
                    ),
            );
        }
        Some(
            self.appearance
                .observe("summary-trigger", div().flex_none().child(button)),
        )
    }
}
