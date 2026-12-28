use crate::style::{Palette, icon};
use gpui::{prelude::*, *};

pub(crate) fn control(
    p: Palette,
    id: impl Into<ElementId>,
    label: String,
    selected: bool,
    enabled: bool,
) -> Stateful<Div> {
    p.control(id, label)
        .role(Role::CheckBox)
        .aria_toggled(selected.into())
        .justify_start()
        .gap(px(8.))
        .flex_none()
        .h(px(32.))
        .px(px(8.))
        .when(selected, |row| row.bg(p.active))
        .when(enabled, |row| {
            row.hover(|style| style.bg(p.menu_hover()))
                .focus_visible(|style| style.bg(p.menu_hover()).text_color(p.ink))
        })
        .when(!enabled, |row| {
            row.cursor_default().tab_stop(false).text_color(p.muted)
        })
}

pub(crate) fn face(
    p: Palette,
    row: Stateful<Div>,
    label: String,
    glyph: Svg,
    selected: bool,
) -> Stateful<Div> {
    let check = div().w(px(14.)).flex_none().when(selected, |slot| {
        slot.child(icon(include_bytes!("../../art/Check.svg"), 14.).text_color(p.ink))
    });
    row.child(glyph)
        .child(div().min_w_0().flex_1().truncate().child(label))
        .child(check)
}
