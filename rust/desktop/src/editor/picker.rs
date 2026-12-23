use super::{
    Editor, EditorEvent,
    recording::{MAX_NOTES, Mark},
    references::Popup,
};
use crate::{
    markdown::Patch,
    style::{Palette, icon},
};
use gpui::{prelude::*, *};
use std::ops::Range;

impl Editor {
    #[cfg(all(test, windows))]
    pub(crate) fn reference_search_field(&self) -> Option<gpui::Entity<Editor>> {
        self.reference_popup.as_ref().map(|m| m.field.clone())
    }

    #[cfg(all(test, windows))]
    pub(crate) fn reference_bounds(&self) -> Option<Bounds<Pixels>> {
        self.reference_popup.as_ref()?.bounds.get()
    }

    fn reference_trigger(&self) -> Option<Range<usize>> {
        let end = self.mention_caret()?;
        let text = &self.doc.text[..end];
        let start = text.rfind('@')?;
        let before = text[..start].chars().next_back();
        if (before.is_some_and(|c| !c.is_whitespace() && !matches!(c, '(' | '\u{fffc}'))
            && !self
                .doc
                .source
                .as_ref()
                .is_some_and(|s| s.starts_cell(start)))
            || text[start + 1..].contains(['[', ']', '(', ')', '\n', '\r', '\u{fffc}'])
            || self
                .doc
                .source
                .as_ref()
                .is_some_and(|s| !s.allows_reference(start..end))
            || self.doc.live.as_deref().is_some_and(|marks| {
                marks
                    .iter()
                    .any(|m| m.range.start < end && m.range.end > start)
            })
        {
            return None;
        }
        Some(start..end)
    }

    fn begin_reference(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.reference_dismissed || self.reference_open() || !self.focus.is_focused(win) {
            return;
        }
        let Some(refs) = &self.refs else { return };
        let Some(range) = self.reference_trigger() else {
            return;
        };
        let query = self.doc.text[range.start + 1..range.end].to_owned();
        let label = refs
            .lang
            .t("Найти запись или объект", "Find a recording or object");
        let matches = refs.find(&query);
        let field = cx.new(|cx| {
            let mut field = Editor::new(query.clone(), label.into(), false, cx);
            field.reference_search = true;
            field
        });
        let subscription = cx.subscribe(&field, |_, _, event, cx| {
            if *event == EditorEvent::Change {
                cx.notify();
            }
        });
        field.focus_handle(cx).focus(win, cx);
        self.reference_popup = Some(Popup {
            owner: win.window_handle().window_id(),
            #[cfg(all(test, windows))]
            bounds: Default::default(),
            field,
            query,
            range,
            active: 0,
            matches,
            scroll: Default::default(),
            scrollbar: Default::default(),
            _subscription: subscription,
        });
    }

    fn sync_query(&mut self, cx: &App) {
        let (Some(menu), Some(refs)) = (&mut self.reference_popup, &self.refs) else {
            return;
        };
        let value = menu.field.read(cx).value();
        if value != menu.query {
            menu.query = value.to_owned();
            menu.matches = refs.find(value);
            menu.active = 0;
            menu.scroll.set_offset(Point::default());
        }
    }

    pub(super) fn reference_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.restore_window_layout(win);
        self.sync_query(cx);
        let Some(menu) = &mut self.reference_popup else {
            return;
        };
        if menu.owner != win.window_handle().window_id() {
            return;
        }
        if menu.field.read(cx).doc.marked.is_some() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.dismiss_reference(cx);
                self.focus.focus(win, cx);
            }
            "up" | "down" => {
                let count = menu.matches.len().max(1);
                let step = if event.keystroke.key == "up" {
                    count - 1
                } else {
                    1
                };
                menu.active = (menu.active + step) % count;
                if menu.active == 0 {
                    menu.scroll.set_offset(Point::default());
                } else {
                    menu.scroll.scroll_to_item(menu.active);
                }
                cx.notify();
            }
            "enter" => {
                let i = menu.active;
                self.choose_reference(i, win, cx);
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }

    fn choose_reference(&mut self, index: usize, win: &mut Window, cx: &mut Context<Self>) {
        let (Some(menu), Some(refs)) = (&self.reference_popup, &self.refs) else {
            return;
        };
        let Some(item) = menu.matches.get(index).and_then(|i| refs.items.get(*i)) else {
            return;
        };
        let span = menu.range.clone();
        if self.reference_trigger() != Some(span.clone()) {
            self.dismiss_reference(cx);
            return;
        }
        let title = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
        let (patch, mark) = if let Some(md) = &self.doc.source {
            (md.insert_reference(span, &title, &item.href), None)
        } else {
            let inserted = format!("@{title} ");
            let kept = self.doc.text[..span.start].encode_utf16().count()
                + self.doc.text[span.end..].encode_utf16().count();
            if kept + inserted.encode_utf16().count() > MAX_NOTES {
                return;
            }
            let mark = Mark {
                range: span.start..span.start + inserted.len() - 1,
                href: item.href.as_str().into(),
            };
            (
                Patch {
                    bytes: span,
                    inserted,
                },
                Some(mark),
            )
        };
        let end = patch.bytes.start + patch.inserted.len();
        self.doc.apply_patch(patch, Some(end), mark);
        self.reference_popup = None;
        self.changed(win, cx);
        self.focus.focus(win, cx);
    }

    pub(super) fn reference_panel(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.layout.as_ref()?;
        self.begin_reference(win, cx);
        self.sync_query(cx);
        let menu = self.reference_popup.as_ref()?;
        if menu.owner != win.window_handle().window_id() {
            return None;
        }
        if !menu.field.focus_handle(cx).is_focused(win) {
            self.reference_popup = None;
            self.reference_dismissed = true;
            return None;
        }
        let refs = self.refs.as_ref()?;
        let p = refs
            .palette
            .unwrap_or_else(|| Palette::new(win.text_style().color.l > 0.5));
        let label = refs
            .lang
            .t("Найти запись или объект", "Find a recording or object");
        let caret = self.layout.as_ref()?.caret(menu.range.end);
        let area = win.viewport_size();
        let compact = self.doc.live.is_some() && area.width <= px(450.);
        let inset = px(if compact { 18. } else { 8. });
        let width = px(340.).min((area.width - inset * 2.).max(px(1.)));
        let items_height = px(if menu.matches.is_empty() {
            36.
        } else {
            menu.matches.len() as f32 * 52. - 4.
        });
        let max_height = if compact {
            area.height - px(96.)
        } else {
            (area.height - px(76.)).min(px(276.))
        };
        let list_height = items_height.min(max_height.max(px(1.)));
        let height = list_height + px(54.);
        let below = caret.bottom() + px(6.);
        let y = if below + height <= area.height - inset {
            below
        } else {
            (caret.top() - height - px(6.)).max(inset)
        };
        let mut list = div()
            .id("reference-options")
            .role(Role::ListBox)
            .aria_label(label)
            .flex()
            .flex_col()
            .gap(px(4.))
            .h(list_height)
            .when(items_height > list_height, |list| {
                list.pr(crate::scrollbar::GUTTER)
            });
        if menu.matches.is_empty() {
            list = list.child(
                div()
                    .p(px(8.))
                    .text_color(p.muted)
                    .child(refs.lang.t("Ничего не найдено", "No results")),
            );
        }
        for (i, &id) in menu.matches.iter().enumerate() {
            let Some(item) = refs.items.get(id) else {
                continue;
            };
            let current = menu.active == i;
            list = list.child(
                p.control(
                    ("reference-choice", i),
                    format!("{} · {}", item.title, item.detail),
                )
                .role(Role::ListBoxOption)
                .aria_selected(current)
                .tab_stop(false)
                .when(current, |el| {
                    el.aria_active_descendant().bg(p.accent.opacity(0.14))
                })
                .when(!current, |el| el.hover(|s| s.bg(p.active)))
                .w_full()
                .h(px(48.))
                .flex_none()
                .px(px(10.))
                .gap(px(10.))
                .rounded(px(8.))
                .justify_start()
                .child(icon(item.glyph, 14.).text_color(p.accent).flex_none())
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(18.))
                                .child(item.title.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .line_height(px(15.))
                                .text_color(p.muted)
                                .child(item.detail.clone()),
                        ),
                )
                .on_mouse_down(MouseButton::Left, |_, win, cx| {
                    win.prevent_default();
                    cx.stop_propagation()
                })
                .on_click(
                    cx.listener(move |editor, _, win, cx| editor.choose_reference(i, win, cx)),
                ),
            );
        }
        let panel = div()
            .id("ref-menu")
            .map(|d| crate::motion::popup(d, "ref-menu-motion", 0., 0., 0.05))
            .occlude()
            .bg(p.card)
            .shadow(p.floating_shadow())
            .rounded(px(12.))
            .flex()
            .flex_col()
            .p(px(6.))
            .gap(px(6.))
            .w(width)
            .h(height)
            .text_color(p.ink)
            .text_size(px(14.))
            .line_height(px(20.))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| editor.dismiss_reference(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(36.))
                    .flex_none()
                    .gap(px(8.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .bg(p.active)
                    .child(
                        icon(include_bytes!("../../art/Search.svg"), 16.)
                            .text_color(p.accent)
                            .flex_none(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(36.))
                            .child(menu.field.clone()),
                    ),
            )
            .child(
                menu.scrollbar
                    .wrap(div().relative().h(list_height), list, &menu.scroll, p.ink),
            );
        #[cfg(all(test, windows))]
        let panel = {
            let bounds = menu.bounds.clone();
            panel.child(
                canvas(move |rect, _, _| bounds.set(Some(rect)), |_, _, _, _| {})
                    .absolute()
                    .inset_0()
                    .size_full(),
            )
        };
        Some(
            deferred(
                anchored()
                    .position(point(caret.left(), y))
                    .snap_to_window_with_margin(inset)
                    .child(panel),
            )
            .with_priority(5)
            .into_any_element(),
        )
    }
}
