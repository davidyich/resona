use super::{DETAIL_CONTROL_HEIGHT, DICTATION_CONTROL_HEIGHT, State, Transport, time};
use gpui::{prelude::*, *};

fn pointer_target(area: Bounds<Pixels>, x: Pixels, duration: f64, step: f64) -> Option<f64> {
    if area.size.width <= px(0.) {
        return None;
    }
    let ratio = ((x - area.origin.x) / area.size.width).clamp(0., 1.);
    if ratio == 1. {
        return Some(duration);
    }
    let target = (f64::from(ratio) * duration / step).round() * step;
    Some(target.min(duration))
}

impl Transport {
    pub(super) fn seek_to(&self, target: f64, cx: &mut Context<Self>) {
        self.scrub.set(None);
        self.player.seek(target);
        cx.notify();
    }

    fn step(&self) -> f64 {
        if self.dictation { 100. } else { 1. }
    }

    pub(super) fn slider(&self, state: &State, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let height = if self.dictation {
            DICTATION_CONTROL_HEIGHT
        } else {
            DETAIL_CONTROL_HEIGHT
        };
        let duration = state.duration;
        let progress = (state.position / duration) as f32;
        let step = self.step();
        let area = self.slider.clone();
        let scrub = self.scrub.clone();
        let view = cx.weak_entity();
        let increment = view.clone();
        let decrement = view.clone();
        div()
            .id("playback")
            .role(Role::Slider)
            .aria_label(l.t("Позиция воспроизведения", "Playback position"))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(duration)
            .aria_numeric_value(state.position)
            .aria_numeric_value_step(step)
            .aria_value(format!(
                "{}{}{}",
                time(state.position),
                l.t(" из ", " of "),
                time(duration)
            ))
            .tab_index(0)
            .cursor_pointer()
            .flex_1()
            .min_w(px(if self.dictation { 80. } else { 44. }))
            .h(px(height))
            .relative()
            .rounded(px(8.))
            .focus_visible(|s| s.bg(p.accent.opacity(0.13)))
            .on_a11y_action(AccessibleAction::Increment, move |_, _, cx| {
                let _ = increment.update(cx, |app, cx| {
                    app.seek_to(app.player.state().position + step, cx);
                });
            })
            .on_a11y_action(AccessibleAction::Decrement, move |_, _, cx| {
                let _ = decrement.update(cx, |app, cx| {
                    app.seek_to(app.player.state().position - step, cx);
                });
            })
            .child(
                div()
                    .absolute()
                    .top(px((height - 4.) / 2.))
                    .left(px(11.))
                    .right(px(11.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(p.ink.opacity(0.14))
                    .child(
                        canvas(
                            move |bounds, _, _| area.set(bounds),
                            move |bounds, _, win, _| {
                                let drag = scrub.clone();
                                let view = view.clone();
                                let preview_view = view.clone();
                                win.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                    if !phase.capture() || drag.get().is_none() {
                                        return;
                                    }
                                    let target = (e.pressed_button == Some(MouseButton::Left))
                                        .then(|| {
                                            pointer_target(bounds, e.position.x, duration, step)
                                        })
                                        .flatten();
                                    if drag.replace(target) != target {
                                        let _ = preview_view.update(cx, |_, cx| cx.notify());
                                    }
                                });
                                let drag = scrub.clone();
                                win.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                                    if phase.capture()
                                        && e.button == MouseButton::Left
                                        && drag.take().is_some()
                                    {
                                        // The release can arrive without a final move event.
                                        let _ = view.update(cx, |app, cx| {
                                            if let Some(target) =
                                                pointer_target(bounds, e.position.x, duration, step)
                                            {
                                                app.seek_to(target, cx);
                                            } else {
                                                cx.notify();
                                            }
                                        });
                                        cx.stop_propagation();
                                    }
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        div()
                            .w(relative(progress))
                            .h_full()
                            .rounded_full()
                            .bg(p.accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(-5.5))
                            .left(relative(progress))
                            .ml(px(-11.))
                            .w(px(22.))
                            .h(px(15.))
                            .rounded_full()
                            .shadow_md()
                            .bg(linear_gradient(
                                172.,
                                linear_color_stop(rgb(0xffffff), 0.05),
                                linear_color_stop(rgb(0xebeef0), 0.7),
                            )),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    // Keep playback running while scrubbing across the end.
                    app.scrub.set(pointer_target(
                        app.slider.get(),
                        e.position.x,
                        duration,
                        step,
                    ));
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(move |app, e: &KeyDownEvent, _, cx| {
                let key = &e.keystroke;
                if key.modifiers.modified() {
                    return;
                }
                let state = app.player.state();
                let target = match key.key.as_str() {
                    "home" => 0.,
                    "end" => state.duration,
                    "left" | "down" => state.position - step,
                    "right" | "up" => state.position + step,
                    "pageup" => state.position + state.duration / 10.,
                    "pagedown" => state.position - state.duration / 10.,
                    "escape" if app.scrub.take().is_some() => {
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    _ => return,
                };
                app.seek_to(target, cx);
                cx.stop_propagation();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::pointer_target;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn pointer_scrub_reaches_both_edges_of_a_partial_dictation_step() {
        let track = Bounds::new(point(px(10.), px(0.)), size(px(100.), px(4.)));
        assert_eq!(pointer_target(track, px(-10.), 1040., 100.), Some(0.));
        assert_eq!(pointer_target(track, px(60.), 1040., 100.), Some(500.));
        assert_eq!(pointer_target(track, px(110.), 1040., 100.), Some(1040.));
        assert_eq!(pointer_target(track, px(120.), 1040., 100.), Some(1040.));
        assert_eq!(
            pointer_target(Bounds::default(), px(50.), 1040., 100.),
            None
        );
    }
}
