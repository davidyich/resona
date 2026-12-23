//! Task rows move to another parent when the status changes. Keep the
//! transition with the task rather than with its temporary column or index.
use super::{Resona, TaskId, board::active_color, done_color};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

const DURATION: Duration = Duration::from_millis(210);
const CUSTOM: [&str; 6] = ["purple", "orange", "teal", "pink", "amber", "blue"];

#[derive(Clone, Copy, PartialEq)]
struct Mark {
    tone: Rgba,
    dash: f32,
    dot: f32,
    check: f32,
    radius: f32,
}

impl Mark {
    fn new(id: &str, tone: Hsla) -> Self {
        let (dash, dot, check) = match id {
            "todo" => (0., 0., 0.),
            "active" => (1., 0., 0.),
            "done" => (0., 0., 1.),
            _ => (0., 1., 0.),
        };
        Self {
            tone: tone.into(),
            dash,
            dot,
            check,
            radius: 10.,
        }
    }

    fn interpolate(self, to: Self, time: f32) -> Self {
        if time >= 1. {
            return to;
        }
        let t = crate::motion::easing(time, 0.22, 0.8, 0.26);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let (a, b) = (self.tone, to.tone);
        Self {
            tone: Rgba {
                r: mix(a.r, b.r),
                g: mix(a.g, b.g),
                b: mix(a.b, b.b),
                a: mix(a.a, b.a),
            },
            dash: mix(self.dash, to.dash),
            dot: mix(self.dot, to.dot),
            check: mix(self.check, to.check),
            radius: (mix(self.radius, to.radius) - 0.85 * (std::f32::consts::PI * time).sin())
                .max(9.),
        }
    }

    fn paint(self, bounds: Bounds<Pixels>, paper: Hsla, win: &mut Window, cx: &mut App) {
        let center = bounds.center();
        let rect = |w: f32, h: f32| {
            Bounds::new(center - point(px(w / 2.), px(h / 2.)), size(px(w), px(h)))
        };
        let tone = Hsla::from(self.tone);
        let side = self.radius * 2.;
        win.paint_quad(
            fill(rect(side, side), tone.opacity(self.check))
                .corner_radii(px(self.radius))
                .border_widths(px(1.))
                .border_color(tone),
        );
        if self.dash > 0. {
            win.paint_quad(
                fill(rect(10. * self.dash, 2.), tone.opacity(self.dash)).corner_radii(px(1.)),
            );
        }
        if self.dot > 0. {
            let d = 8. * self.dot;
            win.paint_quad(fill(rect(d, d), tone.opacity(self.dot)).corner_radii(px(d / 2.)));
        }
        if self.check > 0. {
            let d = 10. + 6. * self.check;
            crate::style::with_icon_svg(include_bytes!("../../art/Check.svg"), |data| {
                let _ = win.paint_svg(
                    rect(d, d),
                    "task-complete".into(),
                    Some(data),
                    Default::default(),
                    paper.opacity(self.check),
                    cx,
                );
            });
        }
    }
}

pub(super) struct Change {
    key: TaskId,
    start: Instant,
    from: Mark,
    to: Mark,
}
impl Change {
    fn matches(&self, id: &TaskId) -> bool {
        self.key.entry == id.entry && self.key.topic == id.topic
    }
    fn sample(&self, now: Instant) -> Mark {
        self.from.interpolate(
            self.to,
            now.duration_since(self.start).as_secs_f32() / DURATION.as_secs_f32(),
        )
    }
}

impl Resona {
    pub(super) fn stage_tone(&self, id: &str) -> Hsla {
        match id {
            "todo" => self.palette.muted,
            "active" => active_color(self.palette),
            "done" => done_color(self.palette),
            _ => {
                let custom = self.profile.library.settings()["taskStatuses"].as_array();
                let (index, color) = custom
                    .and_then(|items| items.iter().enumerate().find(|(_, s)| s["id"] == id))
                    .map(|(i, s)| (i, s["color"].as_str()))
                    .unwrap_or_default();
                self.object_color(color.unwrap_or(CUSTOM[index % CUSTOM.len()]))
            }
        }
    }

    pub(super) fn animate_task_status(&mut self, key: &TaskId, from: &str, to: &str) {
        if from == to || resona_platform::preferences::current().reduce_motion {
            return;
        }
        let now = Instant::now();
        let mut initial = Mark::new(from, self.stage_tone(from));
        let target = Mark::new(to, self.stage_tone(to));
        self.tasks.changes.retain(|change| {
            if change.matches(key) {
                initial = change.sample(now);
                false
            } else {
                now.duration_since(change.start) < DURATION
            }
        });
        self.tasks.changes.push(Change {
            key: key.clone(),
            start: now,
            from: initial,
            to: target,
        });
    }

    pub(super) fn status_mark(
        &self,
        key: &TaskId,
        id: &str,
        enabled: bool,
    ) -> impl IntoElement + use<> {
        let p = self.palette;
        let target = Mark::new(
            id,
            if enabled {
                self.stage_tone(id)
            } else {
                p.muted
            },
        );
        let now = Instant::now();
        let change = self
            .tasks
            .changes
            .iter()
            .find(|c| c.matches(key) && c.to == target && now.duration_since(c.start) < DURATION)
            .filter(|_| enabled && !resona_platform::preferences::current().reduce_motion);
        // Sample once for both the painted glyph and the animated hover rim.
        // Moving the task to another parent must not restart its transition.
        let value = change.map_or(target, |change| change.sample(now));
        let moving = change.is_some();
        div()
            .relative()
            .flex_none()
            .size(px(20.))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, win, cx| {
                        if moving {
                            win.request_animation_frame();
                        }
                        value.paint(bounds, p.bg, win, cx);
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when(enabled, |mark| {
                mark.child(crate::style::animate_control(
                    div()
                        .id("status-hover")
                        .absolute()
                        .inset(px(10. - value.radius))
                        .rounded_full()
                        .border(px(1.))
                        .border_color(p.accent)
                        .bg(p.accent.opacity(0.12))
                        .opacity(0.)
                        .group_hover("checkbox", |s| s.opacity(1.)),
                ))
            })
    }
}
