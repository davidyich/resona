//! Clip the measured contents while the additional fields change height.
//! Hidden fields are unmounted once the transition ends. Their values stay in Form.
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Default)]
pub(super) struct Disclosure {
    transition: Cell<Option<(Instant, f32)>>,
    height: Rc<Cell<Pixels>>,
}

impl Disclosure {
    pub(super) fn change(&self, was_open: bool) {
        let now = Instant::now();
        self.transition.set(Some((now, self.sample(was_open, now))));
    }

    fn sample(&self, open: bool, now: Instant) -> f32 {
        let goal = if open { 1. } else { 0. };
        let Some((start, from)) = self.transition.get() else {
            return goal;
        };
        let duration = (goal - from).abs() * 0.19;
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        if elapsed >= duration || resona_platform::preferences::current().reduce_motion {
            self.transition.set(None);
            return goal;
        }
        from + (goal - from) * crate::motion::easing(elapsed / duration, 0.22, 0.8, 0.26)
    }

    pub(super) fn frame(&self, open: bool) -> Option<f32> {
        let progress = self.sample(open, Instant::now());
        (open || progress > 0.).then_some(progress)
    }

    pub(super) fn body(&self, contents: Div, progress: f32, closing: bool) -> Div {
        let measured = self.height.clone();
        let height = measured.get();
        let moving = progress < 1. || closing;
        div()
            .flex()
            .flex_none()
            .flex_col()
            .relative()
            .min_w_0()
            .when(moving, |d| {
                d.h(height * progress).overflow_hidden().opacity(progress)
            })
            .on_children_prepainted(move |children, win, _| {
                if let Some(first) = children.first() {
                    measured.set(first.size.height);
                }
                if moving {
                    win.request_animation_frame();
                }
            })
            .child(contents.flex_none())
            .when(closing, |d| d.child(div().absolute().inset_0().occlude()))
    }
}
