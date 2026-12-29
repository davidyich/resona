use super::*;
use crate::picker::Intent;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Microphone,
    Dictation,
    Meeting,
}

pub(super) fn picker_anchor(trigger: Stateful<Div>) -> (Div, Rc<Cell<Bounds<Pixels>>>) {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let trigger_wrapper = div().child(trigger).on_children_prepainted({
        let bounds = bounds.clone();
        move |children, _, _| bounds.set(children[0])
    });
    (trigger_wrapper, bounds)
}

impl Resona {
    pub(super) fn heading(&self, label: &'static str) -> Div {
        div()
            .text_size(px(20.))
            .line_height(px(26.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(label)
    }

    pub(super) fn paragraph(&self, text: &'static str) -> Div {
        div()
            .text_color(self.palette.muted)
            .text_size(px(14.))
            .line_height(px(22.))
            .child(text)
    }

    pub(super) fn setup_surface(&self) -> Div {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(14.))
            .bg(self.palette.ink.opacity(0.05))
    }

    pub(super) fn action(
        &self,
        label: impl Into<SharedString>,
        primary: bool,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.action_in_window(label, primary, enabled, cx, move |app, _, cx| f(app, cx))
    }

    pub(super) fn action_in_window(
        &self,
        label: impl Into<SharedString>,
        primary: bool,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let p = self.palette;
        let label = label.into();
        let button = p
            .control(label.clone(), label.clone())
            .h(px(36.))
            .flex_none()
            .px(px(12.))
            .font_weight(FontWeight::MEDIUM);
        let button = if primary {
            p.primary(button, enabled)
        } else {
            p.secondary_action(button, enabled)
        };
        button
            .when(enabled, |d| {
                d.on_click(cx.listener(move |app, _, win, cx| {
                    app.focus.focus(win, cx);
                    f(app, win, cx)
                }))
            })
            .child(label)
    }

    pub(super) fn advance_button(&self, last: bool, cx: &Context<Self>) -> Stateful<Div> {
        let text = if last {
            self.lang.t("Готово", "Done")
        } else {
            self.lang.t("Дальше", "Next")
        };
        self.action(text, true, !self.guide.pending(), cx, Self::advance_guide)
    }

    pub(super) fn actions(&self) -> Div {
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .justify_end()
    }

    pub(super) fn show_setup_picker(
        &mut self,
        menu: Menu,
        active: usize,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.guide.menu != Some(menu) {
            self.guide.picker_cursor.scroll = ScrollHandle::new();
        }
        self.guide.menu = Some(menu);
        self.guide.picker_cursor.index = active;
        self.guide.picker_cursor.scroll.scroll_to_item(active);
        self.guide.picker_focus[menu as usize]
            .get_or_init(|| cx.focus_handle())
            .focus(win, cx);
        cx.notify();
    }

    fn choose_setup_option(
        &mut self,
        menu: Menu,
        id: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.guide.close_picker();
        if let Some(focus) = self.guide.picker_focus[menu as usize].get() {
            focus.focus(win, cx);
        }
        if menu == Menu::Microphone {
            self.choose_microphone(id, cx);
        } else {
            self.guide.plan.pick(menu, id.parse().ok());
        }
        cx.notify();
    }

    fn setup_picker_key(
        &mut self,
        menu: Menu,
        items: &[(String, String)],
        selected: Option<usize>,
        ev: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.guide.menu == Some(menu);
        let last = items.len() - 1;
        let selected = selected.unwrap_or(match ev.keystroke.key.as_str() {
            "up" | "end" => last,
            _ => 0,
        });
        let labels: Vec<_> = items.iter().map(|(_, label)| label.as_str()).collect();
        let cursor = &mut self.guide.picker_cursor;
        cursor.index = cursor.index.min(last);
        match cursor.key(ev, &labels, selected, open) {
            Intent::Preview => {
                let active = cursor.index;
                self.show_setup_picker(menu, active, win, cx);
            }
            Intent::Choose(index) => self.choose_setup_option(menu, &items[index].0, win, cx),
            Intent::Close => {
                self.guide.close_picker();
                cx.notify();
            }
            Intent::Tab => {
                self.guide.close_picker();
                if ev.keystroke.modifiers.shift {
                    win.focus_prev(cx);
                } else {
                    win.focus_next(cx);
                }
                cx.notify();
            }
            Intent::Ignore => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn setup_picker(
        &self,
        menu: Menu,
        items: Vec<(String, String)>,
        selected: &str,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.lang;
        let p = self.palette;
        let title = match menu {
            Menu::Microphone => l.t("Микрофон", "Microphone"),
            Menu::Meeting => l.t("Модель встреч", "Meeting model"),
            Menu::Dictation => l.t("Модель диктовки", "Dictation model"),
        };
        let selected = items.iter().position(|(id, _)| id == selected);
        let current = selected
            .map(|index| items[index].1.clone())
            .unwrap_or_else(|| {
                l.t("Устройство недоступно", "Device unavailable")
                    .to_owned()
            });
        let disabled = items.is_empty()
            || self.guide.pending()
            || (menu == Menu::Microphone && self.access_disabled());
        let shown = !disabled && self.guide.menu == Some(menu);
        let settings = self.phase == Phase::Library && menu == Menu::Microphone;
        let focus = self.guide.picker_focus[menu as usize].get_or_init(|| cx.focus_handle());
        let items: Rc<[_]> = items.into();
        let button = p
            .control(title, title)
            .track_focus(&focus.clone().tab_index(0).tab_stop(!disabled))
            .role(Role::ComboBox)
            .aria_value(current.clone())
            .h(px(if settings { 34. } else { 36. }))
            .w_full()
            .min_w_0()
            .px(px(10.))
            .justify_between()
            .map(|control| {
                if settings {
                    self.setting_field(control)
                } else {
                    control.bg(p.secondary)
                }
            })
            .aria_expanded(shown)
            .when(shown, |d| d.bg(p.field_hover()))
            .when(disabled, |d| d.opacity(0.5).cursor_default())
            .when(!disabled, |d| {
                d.hover(|s| s.bg(p.field_hover()))
                    .on_key_down(cx.listener({
                        let items = items.clone();
                        move |app, ev, win, cx| {
                            app.setup_picker_key(menu, &items, selected, ev, win, cx);
                        }
                    }))
                    .on_click(cx.listener(move |app, event: &ClickEvent, win, cx| {
                        if matches!(event, ClickEvent::Keyboard(_)) {
                            return;
                        }
                        if app.guide.menu == Some(menu) {
                            app.guide.close_picker();
                            cx.notify();
                        } else {
                            app.show_setup_picker(menu, selected.unwrap_or(0), win, cx);
                        }
                    }))
            })
            .child(div().flex_1().min_w_0().truncate().child(current))
            .child(icon(include_bytes!("../../art/ChevronDown.svg"), 14.).flex_none());
        let (trigger_wrapper, trigger_bounds) = picker_anchor(button);
        let trigger_wrapper = trigger_wrapper.flex().w_full().flex_1().min_w_0();
        if !shown {
            return trigger_wrapper;
        }

        let active = self.guide.picker_cursor.index.min(items.len() - 1);
        let mut rows = crate::picker::ExitRows::default();
        let options = crate::picker::option_list()
            .w(px(match menu {
                Menu::Microphone => 320.,
                Menu::Meeting => 248.,
                Menu::Dictation => 362.,
            }))
            .p(px(4.))
            .bg(p.card)
            .occlude()
            .shadow(p.floating_shadow())
            .rounded(px(13.))
            .capture_any_mouse_down(|ev, win, _| {
                if ev.button == MouseButton::Left {
                    win.prevent_default();
                }
            })
            .on_mouse_down_out(cx.listener(move |app, ev: &MouseDownEvent, _, cx| {
                if !trigger_bounds.get().contains(&ev.position) && app.guide.menu == Some(menu) {
                    app.guide.close_picker();
                    cx.notify();
                }
            }))
            .children(
                items
                    .iter()
                    .cloned()
                    .enumerate()
                    .map(|(index, (id, name))| {
                        p.menu_item(("setup-option", index), name.clone())
                            .role(Role::ListBoxOption)
                            .tab_stop(false)
                            .flex_none()
                            .w_full()
                            .min_w_0()
                            .aria_selected(Some(index) == selected)
                            .px(px(8.))
                            .justify_between()
                            .when(index == active, |d| {
                                d.aria_active_descendant().bg(p.menu_hover())
                            })
                            .map(|option| {
                                if menu == Menu::Dictation
                                    && let Ok(model) = id.parse()
                                {
                                    return self.model_picker_row(
                                        &mut rows,
                                        option,
                                        model,
                                        Kind::Dictation,
                                        self.profile.library.settings(),
                                        Some(index) == selected,
                                    );
                                }
                                rows.row(option.h(px(32.)), move |option| {
                                    option
                                        .child(
                                            div().flex_1().min_w_0().truncate().child(name.clone()),
                                        )
                                        .when(Some(index) == selected, |d| {
                                            d.child(
                                                icon(include_bytes!("../../art/Check.svg"), 15.)
                                                    .flex_none(),
                                            )
                                        })
                                })
                            })
                            .on_mouse_move(cx.listener(move |app, _, _, cx| {
                                if app.guide.menu == Some(menu)
                                    && app.guide.picker_cursor.index != index
                                {
                                    app.guide.picker_cursor.index = index;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.choose_setup_option(menu, &id, win, cx);
                            }))
                    }),
            )
            .id("guide-options")
            .role(Role::ListBox)
            .aria_label(title);
        trigger_wrapper.relative().child(
            self.guide
                .picker_cursor
                .panel(options, p.ink)
                .exit_rows(rows),
        )
    }

    pub(super) fn guide(&self, goal: Goal, size: Size<Pixels>, cx: &Context<Self>) -> Div {
        let (steps, index) = self.steps(goal);
        let active = steps[index];
        let l = self.lang;
        let p = self.palette;
        let compact = size.height <= px(530.);
        let gap = if size.height < px(540.) { 10. } else { 14. };
        let title = match goal {
            Goal::Dictation => l.t("Настройка диктовки", "Set up dictation"),
            Goal::Meeting => l.t("Звук встреч", "Meeting audio"),
            _ => l.t("Настроить по шагам", "Step-by-step setup"),
        };
        let count = l
            .t("· Шаг {current} из {total}", "· Step {current} of {total}")
            .replace("{current}", &(index + 1).to_string())
            .replace("{total}", &steps.len().to_string());
        let can_go_back = !self.guide.pending() && !self.is_dictating();
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .flex_none()
            .h(px(32.))
            .mx(px(-6.))
            .text_color(p.muted)
            .text_size(px(13.))
            .line_height(px(20.))
            .when(index > 0 || self.guide.welcome, |d| {
                d.child(
                    p.button("setup-back", l.t("Назад", "Back"))
                        .size(px(32.))
                        .child(icon(include_bytes!("../../art/ArrowLeft.svg"), 17.))
                        .when(can_go_back, |d| {
                            d.on_click(cx.listener(|app, _, win, cx| {
                                app.focus.focus(win, cx);
                                app.back_guide(cx)
                            }))
                        })
                        .when(!can_go_back, |d| d.opacity(0.5).tab_stop(false)),
                )
            })
            .child(l.t("Настроить по шагам", "Step-by-step setup"))
            .child(div().opacity(0.8).child(count))
            .child(div().flex_1())
            .child(
                p.button("setup-close", l.t("Закрыть", "Close"))
                    .size(px(32.))
                    .child(icon(include_bytes!("../../art/X.svg"), 17.))
                    .on_click(cx.listener(|app, _, win, cx| {
                        app.focus.focus(win, cx);
                        app.dismiss_guide(cx)
                    })),
            );
        let body = div().w_full().min_w_0().flex().flex_col().gap(px(gap));
        let (body, footer) = match active {
            Step::Model | Step::MeetingModel => (
                self.model_step(body, active == Step::MeetingModel, cx),
                None,
            ),
            Step::Trial => {
                let (body, actions) = self.trial_step(body, cx);
                (
                    body,
                    Some(self.appearance.observe("guide-trial-actions", actions)),
                )
            }
            Step::Keys => (self.keys_step(body, cx), None),
            #[cfg(target_os = "macos")]
            Step::MicAccess => (
                self.mac_permission_step(
                    body,
                    access::Field::Mic,
                    matches!(goal, Goal::Access | Goal::Meeting),
                    cx,
                ),
                None,
            ),
            step => (
                self.audio_step(body, step, goal, index + 1 == steps.len(), cx),
                None,
            ),
        };
        div()
            .w((size.width - px(32.)).min(px(516.)))
            .max_h(size.height - px(if compact { 68. } else { 90. }))
            .flex()
            .flex_col()
            .gap(px(if compact { 10. } else { 16. }))
            .px(px(if compact { 20. } else { 24. }))
            .pt(px(if compact { 14. } else { 20. }))
            .pb(px(if compact { 18. } else { 24. }))
            .rounded(px(22.))
            .bg(p.card)
            .shadow(p.floating_shadow())
            .child(header)
            .child(crate::scrollbar::vertical(
                ("guide-scroll", index),
                div().ml(px(-6.)).mr(-crate::scrollbar::GUTTER),
                div()
                    .id(("guide-body", index))
                    .role(Role::Region)
                    .aria_label(title)
                    .pl(px(6.))
                    .pr(crate::scrollbar::GUTTER)
                    .child(body),
                p.ink,
            ))
            .children(footer)
    }
}
