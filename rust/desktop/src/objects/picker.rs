use crate::{Resona, provider::type_options, style::icon};
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

pub(crate) struct Picker {
    trigger: FocusHandle,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    choices: Vec<FocusHandle>,
    scroll: ScrollHandle,
    indicator: crate::scrollbar::Scrollbar,
    modal: bool,
}

pub(crate) struct OptionRow {
    pub key: String,
    pub label: String,
    pub glyph: Option<OptionIcon>,
    pub selected: bool,
}

pub(crate) struct OptionIcon {
    data: &'static [u8],
    color: Hsla,
    side: f32,
}

impl OptionIcon {
    pub fn new((data, color): (&'static [u8], Hsla), side: f32) -> Self {
        Self { data, color, side }
    }

    fn view(&self) -> Svg {
        icon(self.data, self.side).text_color(self.color)
    }
}

pub(crate) struct Menu {
    pub id: &'static str,
    pub label: &'static str,
    pub height: Pixels,
    pub multiple: bool,
    pub rows: Vec<OptionRow>,
}

impl Picker {
    pub fn new(cx: &App) -> Self {
        Self {
            trigger: cx.focus_handle(),
            bounds: Default::default(),
            choices: Vec::new(),
            scroll: ScrollHandle::new(),
            indicator: Default::default(),
            modal: false,
        }
    }

    /// Dismiss the picker before an outside click can activate its parent dialog.
    pub(crate) fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    pub(crate) fn trigger(&self) -> &FocusHandle {
        &self.trigger
    }

    pub fn is_open(&self) -> bool {
        !self.choices.is_empty()
    }

    pub fn dismiss(&mut self) {
        self.choices.clear();
    }

    fn close(&mut self, win: &mut Window, cx: &mut App) {
        self.dismiss();
        self.trigger.focus(win, cx);
    }

    /// A browser key must never visit a different page under an open menu.
    pub(crate) fn handle_navigation(
        &mut self,
        forward: bool,
        win: &mut Window,
        cx: &mut Context<Resona>,
    ) -> bool {
        if !self.is_open() {
            return false;
        }
        if !forward {
            self.close(win, cx);
            cx.notify();
        }
        true
    }

    fn focus_choice(&self, index: usize, win: &mut Window, cx: &mut App) {
        if let Some(choice) = self.choices.get(index) {
            choice.focus(win, cx);
            self.scroll.scroll_to_item(index);
        }
    }

    pub fn render(
        &self,
        trigger: Stateful<Div>,
        menu: Menu,
        app: &Resona,
        cx: &Context<Resona>,
        state: impl Fn(&mut Resona) -> Option<&mut Self> + Copy + 'static,
        choose: impl Fn(&mut Resona, &str, &mut Window, &mut Context<Resona>) + Copy + 'static,
    ) -> Div {
        let Menu {
            id,
            label,
            height,
            multiple,
            rows,
        } = menu;
        let p = app.palette;
        let open = self.is_open();
        let count = rows.len();
        let selected = rows.iter().position(|row| row.selected).unwrap_or(0);
        let show = move |picker: &mut Self, index, win: &mut Window, cx: &mut App| {
            picker.choices = (0..count).map(|_| cx.focus_handle()).collect();
            picker.scroll.set_offset(Point::default());
            picker.focus_choice(index, win, cx);
        };
        let hitbox = self.bounds.clone();
        let mut picker = div()
            .relative()
            .min_w_0()
            .h(height)
            .on_children_prepainted(move |children, _, _| {
                if let Some(bounds) = children.first() {
                    hitbox.set(*bounds);
                }
            })
            .child(
                trigger
                    .aria_expanded(open)
                    .track_focus(&self.trigger)
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if let Some(picker) = state(app) {
                            if picker.is_open() {
                                picker.close(win, cx);
                            } else {
                                show(picker, selected, win, cx);
                            }
                            cx.notify();
                        }
                    }))
                    .on_key_down(cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                        let index = match ev.keystroke.key.as_str() {
                            "up" => count.saturating_sub(1),
                            "down" => 0,
                            _ => return,
                        };
                        if let Some(picker) = state(app) {
                            show(picker, index, win, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    })),
            );
        if !open {
            return picker;
        }

        let bounds = self.bounds.clone();
        let mut exit = crate::picker::ExitRows::default();
        let options = div()
            .id(id)
            .role(if multiple { Role::Group } else { Role::ListBox })
            .aria_label(label)
            .occlude()
            .flex()
            .flex_col()
            .w(px(236.))
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(13.))
            .bg(p.popup_surface(28.))
            .shadow(p.floating_shadow())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(move |app, ev: &MouseDownEvent, win, cx| {
                if !bounds.get().contains(&ev.position)
                    && let Some(picker) = state(app)
                    && picker.is_open()
                {
                    if picker.modal {
                        if ev.button != MouseButton::Left {
                            return;
                        }
                        picker.close(win, cx);
                        cx.stop_propagation();
                    } else {
                        picker.dismiss();
                    }
                    cx.notify();
                }
            }))
            .children(rows.into_iter().zip(&self.choices).enumerate().map(
                |(index, (row, focus))| {
                    let OptionRow {
                        key,
                        label,
                        glyph,
                        selected,
                    } = row;
                    let id = ("picker-option", index);
                    let option = match glyph {
                        Some(glyph) if multiple => {
                            let option =
                                type_options::control(p, id, label.clone(), selected, true);
                            exit.row(option, move |row| {
                                type_options::face(p, row, label.clone(), glyph.view(), selected)
                            })
                        }
                        glyph => {
                            let option = if multiple {
                                p.checkbox(id, label.clone(), selected.into(), true)
                                    .hover(|s| s.bg(p.menu_hover()))
                                    .focus_visible(|s| s.bg(p.menu_hover()).text_color(p.ink))
                            } else {
                                p.menu_item(id, label.clone())
                                    .role(Role::ListBoxOption)
                                    .aria_selected(selected)
                            };
                            option
                                .flex_none()
                                .h(px(32.))
                                .px(px(8.))
                                .justify_start()
                                .when(selected, |d| d.bg(p.active))
                                .map(|option| {
                                    exit.row(option, move |option| {
                                        option
                                            .children(glyph.as_ref().map(OptionIcon::view))
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .flex_1()
                                                    .truncate()
                                                    .child(label.clone()),
                                            )
                                            .when(!multiple && selected, |d| {
                                                d.child(
                                                    icon(
                                                        include_bytes!("../../art/Check.svg"),
                                                        14.,
                                                    )
                                                    .text_color(p.ink),
                                                )
                                            })
                                    })
                                })
                        }
                    };
                    option
                        .track_focus(focus)
                        .tab_stop(false)
                        .on_click(cx.listener(move |app, _, win, cx| {
                            let Some(picker) = state(app) else { return };
                            if multiple {
                                picker.focus_choice(index, win, cx);
                            } else {
                                picker.close(win, cx);
                            }
                            choose(app, &key, win, cx);
                            cx.notify();
                        }))
                        .on_key_down(cx.listener(move |app, ev: &KeyDownEvent, win, cx| {
                            let Some(picker) = state(app) else { return };
                            match ev.keystroke.key.as_str() {
                                "escape" => picker.close(win, cx),
                                "tab" => {
                                    picker.close(win, cx);
                                    if ev.keystroke.modifiers.shift {
                                        win.focus_prev(cx);
                                    } else {
                                        win.focus_next(cx);
                                    }
                                }
                                "home" => picker.focus_choice(0, win, cx),
                                "end" => picker.focus_choice(count - 1, win, cx),
                                "up" => picker.focus_choice((index + count - 1) % count, win, cx),
                                "down" => picker.focus_choice((index + 1) % count, win, cx),
                                _ => return,
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                },
            ));
        picker = picker.child(
            crate::picker::Panel::new(options)
                .exit_rows(exit)
                .frame(app.appearance.observe(id, div()))
                .align_right()
                .limit(px(252.))
                .track(&self.scroll, &self.indicator, p.ink),
        );
        picker
    }
}
