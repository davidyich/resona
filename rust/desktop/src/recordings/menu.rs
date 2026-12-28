use super::*;
use jiff::civil::Date;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    Calendar,
    Copy,
}

impl Action {
    fn info(self, l: Language) -> (&'static str, &'static [u8]) {
        match self {
            Self::Open => (
                l.t("Открыть запись", "Open recording"),
                include_bytes!("../../art/ArrowUpRight.svg"),
            ),
            Self::Calendar => (
                l.t("Показать в календаре", "Show in calendar"),
                include_bytes!("../../art/CalendarPlus.svg"),
            ),
            Self::Copy => (
                l.t("Копировать текст", "Copy text"),
                include_bytes!("../../art/Copy.svg"),
            ),
        }
    }
}

pub(super) struct Menu {
    id: String,
    position: Point<Pixels>,
    previous: Option<FocusHandle>,
    actions: Vec<(Action, FocusHandle)>,
}

fn date(entry: &Entry) -> Option<Date> {
    entry
        .extra
        .get("dayKey")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            Timestamp::from_millisecond(entry.created_at)
                .ok()
                .map(|stamp| stamp.to_zoned(TimeZone::system()).date())
        })
}

fn available(entry: &Entry, calendar: bool) -> Vec<Action> {
    let mut actions = vec![Action::Open];
    if calendar
        && (entry.kind == "meeting" || Filter::kind(entry) == Filter::Summary)
        && date(entry).is_some()
    {
        actions.push(Action::Calendar)
    }
    if !entry.notes.is_empty() || !entry.segments.is_empty() {
        actions.push(Action::Copy)
    }
    actions
}

fn text(entry: &Entry) -> String {
    if !entry.notes.is_empty() {
        return entry.notes.clone();
    }
    entry
        .segments
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Resona {
    fn show_row_menu(
        &mut self,
        id: String,
        position: Point<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lib = &self.profile.library;
        let Some(entry) = lib.get(&id) else { return };
        let menu = Menu {
            id,
            position,
            previous: win.focused(cx),
            actions: available(entry, lib.settings()["showCalendar"] == true)
                .into_iter()
                .map(|a| (a, cx.focus_handle()))
                .collect(),
        };
        menu.actions[0].1.focus(win, cx);
        self.catalog.menu = Some(menu);
        cx.notify();
    }

    pub fn close_row_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.catalog.menu.take() else {
            return false;
        };
        menu.previous
            .unwrap_or_else(|| self.focus.clone())
            .focus(win, cx);
        cx.notify();
        true
    }

    fn perform_row_action(&mut self, action: Action, win: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.catalog.menu.take() else {
            return;
        };
        self.focus.focus(win, cx);
        cx.notify();
        let lib = &self.profile.library;
        let Some(entry) = lib.get(&menu.id) else {
            return;
        };
        if !available(entry, lib.settings()["showCalendar"] == true).contains(&action) {
            return;
        }
        match action {
            Action::Open => {
                self.tab = self.initial_tab(entry);
                self.current = Some(menu.id);
            }
            Action::Calendar => {
                if let Some(day) = date(entry) {
                    self.show_day(day, cx)
                }
            }
            Action::Copy => {
                cx.write_to_clipboard(ClipboardItem::new_string(text(entry)));
                self.notify_user(self.lang.t("Текст скопирован", "Text copied"), cx);
            }
        }
    }

    pub(super) fn row_actions(&self, e: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let id = e.id.clone();
        let visible =
            self.main_width() < px(620.) || self.catalog.menu.as_ref().is_some_and(|m| m.id == id);
        let label = self.lang.t("Действия с записью", "Recording actions");
        let p = self.palette;
        p.button(SharedString::from(format!("recording-actions-{id}")), label)
            .size(px(32.))
            .ml_auto()
            .flex_none()
            .when(self.catalog.menu.is_none(), |el| {
                el.tooltip(crate::appearance::hint(label, p))
            })
            .when(!visible, |el| {
                el.opacity(0.)
                    .group_hover("recording", |s| s.opacity(1.))
                    .focus(|s| s.opacity(1.))
            })
            .child(icon(include_bytes!("../../art/Ellipsis.svg"), 16.).text_color(p.muted))
            .on_click(cx.listener(move |app, ev: &ClickEvent, win, cx| {
                app.show_row_menu(id.clone(), ev.position(), win, cx)
            }))
    }

    pub fn row_menu(&self, cx: &Context<Self>) -> Option<Div> {
        let menu = self.catalog.menu.as_ref()?;
        let p = self.palette;
        let l = self.lang;
        let panel = crate::picker::option_list()
            .id("recording-menu")
            .map(|d| crate::motion::popup(d, "recording-menu-motion", 0., 0., 0.05))
            .role(Role::Menu)
            .aria_label(l.t("Действия с записью", "Recording actions"))
            .w(px(224.))
            .rounded(px(14.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .p(px(5.))
            .occlude()
            .on_mouse_down_out(cx.listener(|app, _, win, cx| {
                app.close_row_menu(win, cx);
            }))
            .on_key_down(cx.listener(|app, ev: &KeyDownEvent, win, cx| {
                let Some(menu) = app.catalog.menu.as_ref() else {
                    return;
                };
                let n = menu.actions.len();
                let index = menu
                    .actions
                    .iter()
                    .position(|(_, f)| f.is_focused(win))
                    .unwrap_or_default();
                let next = match ev.keystroke.key.as_str() {
                    "up" => (index + n - 1) % n,
                    "down" => (index + 1) % n,
                    "tab" if ev.keystroke.modifiers.shift => (index + n - 1) % n,
                    "tab" => (index + 1) % n,
                    "home" => 0,
                    "end" => n - 1,
                    _ => return,
                };
                menu.actions[next].1.focus(win, cx);
                cx.stop_propagation();
                cx.notify();
            }))
            .children(menu.actions.iter().enumerate().map(|(i, (action, focus))| {
                let action = *action;
                let (title, glyph) = action.info(l);
                p.menu_item(("recording-action", i), title)
                    .role(Role::MenuItem)
                    .track_focus(focus)
                    .w_full()
                    .h(px(34.))
                    .px(px(10.))
                    .justify_start()
                    .child(icon(glyph, 16.).text_color(p.muted))
                    .child(title)
                    .on_click(
                        cx.listener(move |app, _, win, cx| app.perform_row_action(action, win, cx)),
                    )
            }));
        Some(
            div().absolute().inset_0().child(
                anchored()
                    .anchor(Anchor::TopRight)
                    .position(menu.position)
                    .offset(point(px(12.), px(16.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            ),
        )
    }
}
