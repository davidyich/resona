use crate::{
    Resona,
    style::{Language, icon},
};
use gpui::{prelude::*, *};
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Filter {
    Status,
    Tag,
    Project,
}

type Choice = (String, String);

struct Menu {
    kind: Filter,
    focus: Vec<FocusHandle>,
    scroll: ScrollHandle,
    indicator: crate::scrollbar::Scrollbar,
    search: Option<(Instant, String)>,
}

#[derive(Default)]
pub(super) struct Filters {
    selected: [String; 3],
    triggers: [OnceCell<FocusHandle>; 3],
    menu: Option<Menu>,
}

impl Filter {
    fn labels(self, l: Language) -> (&'static str, &'static str) {
        match self {
            Self::Status => (
                l.t("Статус задачи", "Task status"),
                l.t("Все статусы", "All statuses"),
            ),
            Self::Tag => (l.t("Тег", "Tag"), l.t("Все теги", "All tags")),
            Self::Project => (l.t("Проект", "Project"), l.t("Все проекты", "All projects")),
        }
    }

    fn glyph(self) -> &'static [u8] {
        match self {
            Self::Status => include_bytes!("../../art/ListTodo.svg"),
            Self::Tag => include_bytes!("Hash.svg"),
            Self::Project => include_bytes!("../../art/Folder.svg"),
        }
    }
}

impl Filters {
    pub(super) fn selected(&self, kind: Filter, choices: &[Choice]) -> usize {
        let value = &self.selected[kind as usize];
        choices
            .iter()
            .position(|(id, _)| id == value)
            .map_or(0, |i| i + 1)
    }

    pub(super) fn value<'a>(&self, kind: Filter, choices: &'a [Choice]) -> &'a str {
        self.selected(kind, choices)
            .checked_sub(1)
            .map(|i| choices[i].0.as_str())
            .unwrap_or_default()
    }

    pub(super) fn trigger(&self, kind: Filter, cx: &App) -> &FocusHandle {
        self.triggers[kind as usize].get_or_init(|| cx.focus_handle().tab_stop(true))
    }

    fn open(&mut self, kind: Filter, count: usize, active: usize, win: &mut Window, cx: &mut App) {
        let menu = Menu {
            kind,
            focus: (0..count)
                .map(|_| cx.focus_handle().tab_stop(false))
                .collect(),
            scroll: ScrollHandle::new(),
            indicator: Default::default(),
            search: None,
        };
        menu.focus(active, win, cx);
        self.menu = Some(menu);
    }

    pub(super) fn dismiss(&mut self) {
        self.menu = None;
    }

    pub(super) fn close(&mut self, win: &mut Window, cx: &mut Context<Resona>) -> bool {
        let Some(menu) = self.menu.take() else {
            return false;
        };
        self.trigger(menu.kind, cx).focus(win, cx);
        cx.notify();
        true
    }

    fn choose(&mut self, kind: Filter, key: &str, win: &mut Window, cx: &mut Context<Resona>) {
        self.selected[kind as usize] = key.to_owned();
        self.close(win, cx);
    }

    fn key(
        &mut self,
        kind: Filter,
        choices: &[Choice],
        selected: usize,
        ev: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Resona>,
    ) {
        let key = &ev.keystroke;
        if key.modifiers.alt || key.modifiers.control || key.modifiers.platform {
            return;
        }
        let open = self.menu.as_ref().is_some_and(|menu| menu.kind == kind);
        if !open {
            if matches!(
                key.key.as_str(),
                "up" | "down" | "home" | "end" | "enter" | "space"
            ) {
                self.open(kind, choices.len(), selected, win, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if key.key.chars().count() != 1 {
                return;
            }
            self.open(kind, choices.len(), selected, win, cx);
        }
        let menu = self.menu.as_mut().unwrap();
        let count = menu.focus.len().min(choices.len());
        let active = menu.focus[..count]
            .iter()
            .position(|focus| focus.is_focused(win))
            .unwrap_or(selected.min(count - 1));
        match key.key.as_str() {
            "enter" | "space" => self.choose(kind, &choices[active].0, win, cx),
            "escape" => {
                self.close(win, cx);
            }
            "tab" => {
                self.close(win, cx);
                if key.modifiers.shift {
                    win.focus_prev(cx);
                } else {
                    win.focus_next(cx);
                }
            }
            "up" => menu.focus(active.saturating_sub(1), win, cx),
            "down" => menu.focus((active + 1).min(count - 1), win, cx),
            "home" => menu.focus(0, win, cx),
            "end" => menu.focus(count - 1, win, cx),
            character if character.chars().count() == 1 => {
                let now = Instant::now();
                let character = character.to_lowercase();
                let mut text = menu
                    .search
                    .take()
                    .filter(|(time, _)| now.duration_since(*time) < Duration::from_millis(550))
                    .map(|(_, text)| text)
                    .unwrap_or_default();
                text.push_str(&character);
                let query = if text.chars().all(|c| character.starts_with(c)) {
                    &character
                } else {
                    &text
                };
                if let Some(i) = choices[..count]
                    .iter()
                    .position(|(_, label)| label.to_lowercase().starts_with(query))
                {
                    menu.focus(i, win, cx);
                }
                menu.search = Some((now, text));
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Menu {
    fn focus(&self, index: usize, win: &mut Window, cx: &mut App) {
        self.focus[index].focus(win, cx);
        self.scroll.scroll_to_item(index);
    }
}

impl Resona {
    pub(super) fn task_filter(
        &self,
        kind: Filter,
        options: Vec<Choice>,
        compact: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let filters = &self.tasks.filters;
        let (label, reset) = kind.labels(self.lang);
        let selected = filters.selected(kind, &options);
        let choices = Rc::<[Choice]>::from(
            std::iter::once((String::new(), reset.to_owned()))
                .chain(options)
                .collect::<Vec<_>>(),
        );
        let menu = filters.menu.as_ref().filter(|menu| menu.kind == kind);
        let show = menu.is_some();
        let name = choices[selected].1.clone();
        let count = choices.len();
        let handler = |choices: Rc<[Choice]>| {
            cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                app.tasks.filters.key(kind, &choices, selected, ev, win, cx);
            })
        };
        let button = p
            .button(label, label)
            .role(Role::ComboBox)
            .aria_expanded(show)
            .aria_value(name.clone())
            .track_focus(filters.trigger(kind, cx))
            .w_full()
            .h(px(34.))
            .px(px(7.))
            .gap(px(4.))
            .min_w_0()
            .bg(p.panel)
            .when(compact, |d| {
                d.child(icon(kind.glyph(), 16.).flex_none())
                    .when(selected != 0, |d| {
                        d.bg(p.accent.opacity(0.13)).text_color(p.accent)
                    })
                    .when(!show, |d| {
                        d.tooltip(crate::appearance::hint(format!("{label} · {name}"), p))
                    })
            })
            .when(!compact, |d| {
                d.justify_between()
                    .child(div().min_w_0().truncate().child(name))
            })
            .child(
                icon(
                    include_bytes!("../../art/ChevronDown.svg"),
                    if compact { 10. } else { 14. },
                )
                .flex_none(),
            )
            .on_key_down(handler(choices.clone()))
            .on_click(cx.listener(move |app, _, win, cx| {
                if show {
                    app.tasks.filters.close(win, cx);
                } else {
                    app.tasks.filters.open(kind, count, selected, win, cx);
                    cx.notify();
                }
            }));
        let mut wrapper = div()
            .relative()
            .when(compact, |d| d.flex_none().w(px(46.)))
            .when(!compact, |d| {
                d.flex_1()
                    .min_w_0()
                    .max_w(px(if self.main_width() <= px(650.) {
                        180.
                    } else {
                        144.
                    }))
            })
            .child(button);
        if let Some(menu) = menu {
            let mut rows = crate::picker::ExitRows::default();
            let anchor = Rc::new(Cell::new(None::<Bounds<Pixels>>));
            let bounds = anchor.clone();
            wrapper = wrapper.on_children_prepainted(move |children, _, _| {
                anchor.set(children.first().copied())
            });
            let popup = div()
                .id(reset)
                .role(Role::ListBox)
                .aria_label(label)
                .flex()
                .flex_col()
                .w(px(208.))
                .rounded(px(13.))
                .shadow(p.floating_shadow())
                .bg(p.popup_surface(28.))
                .text_color(p.ink)
                .occlude()
                .p(px(4.))
                .on_mouse_down_out(cx.listener(move |app, ev: &MouseDownEvent, win, cx| {
                    if !bounds
                        .get()
                        .is_some_and(|bounds| bounds.contains(&ev.position))
                    {
                        app.tasks.filters.close(win, cx);
                    }
                }))
                .children(choices.iter().zip(&menu.focus).enumerate().map(
                    |(i, ((key, name), focus))| {
                        let key = key.clone();
                        let name = name.clone();
                        p.button(("filter-choice", i), name.clone())
                            .role(Role::ListBoxOption)
                            .aria_selected(i == selected)
                            .track_focus(focus)
                            .tab_stop(false)
                            .flex_none()
                            .px(px(10.))
                            .h(px(32.))
                            .text_color(p.ink)
                            .when(i == selected, |d| d.bg(p.active))
                            .justify_start()
                            .map(|option| {
                                rows.row(option, move |option| {
                                    option
                                        .child(
                                            div().min_w_0().flex_1().truncate().child(name.clone()),
                                        )
                                        .when(i == selected, |d| {
                                            d.child(icon(
                                                include_bytes!("../../art/Check.svg"),
                                                14.,
                                            ))
                                        })
                                })
                            })
                            .on_key_down(handler(choices.clone()))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.tasks.filters.choose(kind, &key, win, cx);
                            }))
                    },
                ));
            wrapper = wrapper.child(
                crate::picker::Panel::new(popup)
                    .exit_rows(rows)
                    .track(&menu.scroll, &menu.indicator, p.ink)
                    .limit(px(245.)),
            );
        }
        wrapper
    }
}
