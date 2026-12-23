use super::Editor;
use crate::style::Palette;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, Pixels, Point, Role, Window, canvas, div, fill, point,
    prelude::*, px, size,
};
use std::time::Instant;

impl Editor {
    fn task_viewport(&self, layout: &super::Layout, win: &Window, cx: &App) -> Bounds<Pixels> {
        let visible = layout.viewport_bounds();
        let Some((scroll, top, bottom)) = self
            .document_scroll
            .as_ref()
            .and_then(|scroll| scroll(win, cx))
        else {
            return visible;
        };
        let mut viewport = scroll.bounds();
        viewport.origin.y += top;
        viewport.size.height -= top + bottom;
        visible.intersect(&viewport)
    }

    pub(super) fn task_hit(&self, position: Point<Pixels>, win: &Window, cx: &App) -> bool {
        self.layout.as_ref().is_some_and(|layout| {
            let viewport = self.task_viewport(layout, win, cx);
            viewport.contains(&position)
                && layout
                    .task_controls(viewport)
                    .any(|(_, bounds)| bounds.contains(&position))
        })
    }

    pub(super) fn task_button_focused(&self, win: &Window) -> bool {
        self.task_focus.values().any(|focus| focus.is_focused(win))
    }

    pub(super) fn toggle_task(&mut self, id: usize, win: &Window, cx: &mut Context<Self>) {
        if self.doc.marked.is_some() {
            return;
        }
        if let Some(patch) = self.doc.source.as_ref().and_then(|md| md.toggle_task(id)) {
            self.doc.patch(patch, None);
            // The marker is hidden and one byte wide in either state.
            // Keep the control mounted so its focus and animation survive.
            self.task_changed(win, cx);
            self.reveal = false;
        }
    }

    pub(super) fn task_changed(&mut self, win: &Window, cx: &mut Context<Self>) {
        let layout = self.layout.take();
        self.changed(win, cx);
        self.layout = layout;
    }

    pub(super) fn task_controls(
        &mut self,
        layout: &super::Layout,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let lang = self.markdown_lang?;
        if !layout.has_tasks() {
            self.task_focus.clear();
            return None;
        }
        let md = self.doc.source.as_ref()?;
        let viewport = self.task_viewport(layout, win, cx);
        let (left, _, vertical) = self.markdown_insets();
        let origin = layout.viewport_bounds().origin - point(left, vertical);
        let p = layout.task_palette();
        let mut previous = std::mem::take(&mut self.task_focus);
        let mut overlay = div()
            .absolute()
            .left(viewport.left() - origin.x)
            .top(viewport.top() - origin.y)
            .w(viewport.size.width)
            .h(viewport.size.height)
            .overflow_hidden();
        for (task, bounds) in layout.task_controls(viewport) {
            let id = task.id;
            let label = self.doc.text[task.body.clone()].trim();
            let label = if label.is_empty() {
                lang.t("Задача без названия", "Untitled task").to_owned()
            } else {
                label.to_owned()
            };
            let checked = md.task_checked(id).unwrap_or(task.checked);
            let focus = previous
                .remove(&id)
                .unwrap_or_else(|| cx.focus_handle().tab_index(0).tab_stop(true));
            self.task_focus.insert(id, focus.clone());
            overlay = overlay.child(
                p.control(("markdown-task", id), label)
                    .track_focus(&focus)
                    .role(Role::CheckBox)
                    .aria_toggled(checked.into())
                    .absolute()
                    .left(bounds.left() - viewport.left())
                    .top(bounds.top() - viewport.top())
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .rounded(px(5.))
                    .justify_start()
                    .hover(|style| style.bg(p.active))
                    .active(|style| style.bg(p.accent.opacity(0.18)))
                    .child(task_face(p, checked))
                    .on_key_down(cx.listener(|editor, event: &gpui::KeyDownEvent, win, cx| {
                        if event.keystroke.key == "escape" {
                            editor.focus.focus(win, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |editor, event: &ClickEvent, win, cx| {
                        editor.toggle_task(id, win, cx);
                        if !matches!(event, ClickEvent::Keyboard(_)) {
                            editor.focus.focus(win, cx);
                        }
                        cx.stop_propagation();
                    })),
            );
        }
        Some(overlay)
    }
}

struct ToggleFade {
    from: f32,
    to: f32,
    start: Instant,
}

pub(crate) fn task_face(p: Palette, checked: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, win, cx| {
            let target = if checked { 1. } else { 0. };
            let now = Instant::now();
            let reduce = resona_platform::preferences::current().reduce_motion;
            let amount = win.with_global_id("task-face".into(), |key, win| {
                win.with_element_state(key, |state: Option<ToggleFade>, win| {
                    let mut fade = state.unwrap_or(ToggleFade {
                        from: target,
                        to: target,
                        start: now,
                    });
                    let elapsed = now.duration_since(fade.start).as_secs_f32();
                    let t = crate::motion::easing(elapsed / 0.14, 0.22, 0.8, 0.26);
                    let value = if reduce {
                        target
                    } else if t == 1. {
                        fade.to
                    } else {
                        fade.from + (fade.to - fade.from) * t
                    };
                    if fade.to != target {
                        fade = ToggleFade {
                            from: value,
                            to: target,
                            start: now,
                        };
                    }
                    if value != target {
                        win.request_animation_frame();
                    }
                    (value, fade)
                })
            });
            let radius = px(4.);
            win.paint_quad(
                fill(bounds, p.active)
                    .corner_radii(radius)
                    .border_widths(px(1.))
                    .border_color(p.muted.opacity(0.82 * (1. - amount))),
            );
            if amount > 0. {
                let alpha = if p.glass { 0.88 } else { 1. };
                win.paint_quad(fill(bounds, p.accent.opacity(amount * alpha)).corner_radii(radius));
                let glyph = Bounds::new(
                    bounds.origin + point(px(1.), px(1.)),
                    size(px(12.), px(12.)),
                );
                crate::style::with_icon_svg(include_bytes!("../../art/Check.svg"), |data| {
                    let _ = win.paint_svg(
                        glyph,
                        "resona-markdown-check".into(),
                        Some(data),
                        Default::default(),
                        p.bg.opacity(amount),
                        cx,
                    );
                });
            }
        },
    )
    .flex_none()
    .size(px(14.))
}
