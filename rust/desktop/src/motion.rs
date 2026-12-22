use crate::Page;
use gpui::{Animation, AnimationExt, AnyElement, Hsla, Window, canvas, fill, prelude::*, px};
use std::time::{Duration, Instant};

// Detached recorders and the dictation HUD normally never take focus.
// Keep their short transitions and library hover states on the same cadence.
// GPUI still suppresses idle paints and applies the OS power and thermal caps.
pub(crate) const INACTIVE_FRAME_INTERVAL: Option<Duration> = Some(Duration::from_micros(16_667));
pub(crate) const RECORDER_TRANSITION: Duration = Duration::from_millis(180);

pub(crate) fn recorder_easing(elapsed: Duration) -> f32 {
    easing(
        elapsed.as_secs_f32() / RECORDER_TRANSITION.as_secs_f32(),
        0.22,
        0.8,
        0.26,
    )
}

/// An anchored menu already covers live text. Keep its material and hit
/// targets in place from frame one and reveal only the options.
pub(crate) fn reveal_option(
    id: impl Into<gpui::ElementId>,
    option: impl IntoElement + Styled + 'static,
) -> AnyElement {
    if resona_platform::preferences::current().reduce_motion {
        return option.into_any_element();
    }
    option
        .with_animation(id, Animation::new(Duration::from_millis(140)), |el, t| {
            el.opacity(0.65 + 0.35 * easing(t, 0.22, 0.8, 0.26))
        })
        .into_any_element()
}

/// One silhouette drives GPUI, the native hit region and the blur mask. Keep
/// the host window still while the visible surface changes inside it.
#[derive(Default)]
pub(crate) struct SurfaceMotion(Option<Resize>);

#[derive(Clone, Copy)]
pub(crate) enum Transition {
    Recorder,
    Dictation,
}

struct Resize {
    from: [f64; 3],
    to: [f64; 3],
    start: Instant,
}

impl SurfaceMotion {
    pub fn frame(&mut self, island: &mut resona_platform::Island, kind: Transition) -> f32 {
        self.sample(
            island,
            kind,
            Instant::now(),
            resona_platform::preferences::current().reduce_motion,
        )
    }

    pub fn changing_height(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.from[1] != s.to[1])
    }

    fn sample(
        &mut self,
        island: &mut resona_platform::Island,
        kind: Transition,
        now: Instant,
        reduce: bool,
    ) -> f32 {
        let target = [island.width, island.height, island.radius];
        let state = self.0.get_or_insert(Resize {
            from: target,
            to: target,
            start: now,
        });
        if reduce {
            state.from = target;
            state.to = target;
            return 1.;
        }
        let elapsed = now.duration_since(state.start);
        let t = if state.from == state.to {
            1.
        } else {
            match kind {
                Transition::Recorder => recorder_easing(elapsed),
                Transition::Dictation => easing(elapsed.as_secs_f32() / 0.220, 0.2, 0.8, 0.2),
            }
        };
        let current =
            std::array::from_fn(|i| state.from[i] + (state.to[i] - state.from[i]) * f64::from(t));
        let changed = state.to != target;
        if changed {
            *state = Resize {
                from: current,
                to: target,
                start: now,
            };
        } else if t == 1. {
            state.from = target;
            return 1.;
        }
        // Even widths keep the two edges equidistant from the pixel-aligned centre.
        island.width = (current[0] * 0.5).round() * 2.;
        island.height = current[1].round();
        island.radius = current[2];
        if changed { 0. } else { t }
    }
}

// A critically damped GPUI spring keeps the reversal continuous without bounce.
pub(crate) const POPUP_SPRING: gpui::SpringConfig = gpui::SpringConfig::new(1024., 64., 1.);
pub(crate) const POPUP_EPSILON: f32 = 0.015;

/// No scrim covers the text underneath an anchored card. Move the
/// complete surface, so it remains opaque including the first frame.
pub(crate) fn enter_anchored(
    id: impl Into<gpui::ElementId>,
    panel: impl IntoElement + Styled + 'static,
    travel: f32,
) -> AnyElement {
    if resona_platform::preferences::current().reduce_motion {
        return panel.into_any_element();
    }
    panel
        .with_spring(
            id,
            gpui::SpringAnimation::new(POPUP_SPRING)
                .to(1_f32)
                .from(0_f32)
                .with_epsilon(POPUP_EPSILON),
            move |el, t| el.relative().top(px(travel * (1. - t))),
        )
        .into_any_element()
}

// Only dialogs have a separate scrim to protect the underlying text.
// Anchored menus keep their material intact while the options fade.
impl crate::style::Palette {
    pub(crate) fn enter(
        self,
        id: &'static str,
        panel: impl IntoElement + Styled + 'static,
        millis: u64,
    ) -> AnyElement {
        if resona_platform::preferences::current().reduce_motion {
            return panel.into_any_element();
        }
        let speed = 200. / millis.max(1) as f32;
        let spring = gpui::SpringConfig::new(1024. * speed * speed, 64. * speed, 1.);
        panel
            .with_spring(
                id,
                gpui::SpringAnimation::new(spring)
                    .to(1_f32)
                    .from(0_f32)
                    .with_epsilon(POPUP_EPSILON),
                |el, progress| {
                    el.relative()
                        .top(px(12. * (1. - progress)))
                        .opacity((progress * 1.4).min(1.))
                },
            )
            .into_any_element()
    }
}

#[derive(Default)]
pub struct Motion {
    location: Option<(Page, Option<String>)>,
    revealed: Option<Instant>,
    transition: Option<(Instant, f32)>,
    expanded: bool,
    sidebar: Option<(bool, Slide)>,
    sidebar_fraction: f32,
    pub openness: f32,
    pub opacity: f32,
}

// Positions are in segment widths, so changing the layout or DPI during
// a transition keeps the thumb inside the control.
struct Slide {
    count: usize,
    start: Instant,
    from: f32,
    to: f32,
}

impl Slide {
    fn new(count: usize, index: usize, now: Instant) -> Self {
        Self {
            count,
            start: now,
            from: index as f32,
            to: index as f32,
        }
    }

    fn sample(&mut self, count: usize, index: usize, now: Instant, reduce: bool) -> f32 {
        self.sample_for(count, index, now, reduce, 0.180)
    }

    fn sample_for(
        &mut self,
        count: usize,
        index: usize,
        now: Instant,
        reduce: bool,
        seconds: f32,
    ) -> f32 {
        let target = index as f32;
        if reduce || self.count != count {
            *self = Self::new(count, index, now);
            return target;
        }
        let distance = self.to - self.from;
        let duration = seconds * distance.abs().min(1.);
        let elapsed = now.duration_since(self.start).as_secs_f32();
        let current = if elapsed >= duration {
            self.from = self.to;
            self.to
        } else {
            self.from + distance * easing(elapsed / duration, 0.22, 0.8, 0.26)
        };
        if self.to != target {
            self.from = current;
            self.to = target;
            self.start = now;
        }
        current
    }
}

pub(crate) fn segment_thumb(
    id: &'static str,
    count: usize,
    index: usize,
    radius: f32,
    color: Hsla,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |mut area, _, win, _| {
            if count == 0 || area.is_empty() {
                return;
            }
            let now = Instant::now();
            let position = win.with_global_id(id.into(), |key, win| {
                win.with_element_state(key, |state: Option<Slide>, win| {
                    let mut slide = state.unwrap_or_else(|| Slide::new(count, index, now));
                    let reduce = resona_platform::preferences::current().reduce_motion;
                    let x = slide.sample(count, index, now, reduce);
                    if x != slide.to {
                        win.request_animation_frame();
                    }
                    (x, slide)
                })
            });
            area.size.width /= count as f32;
            area.origin.x += area.size.width * position;
            let radius = px(radius).min(area.size.height / 2.);
            win.paint_quad(fill(area, color).corner_radii(radius));
        },
    )
    .absolute()
    .inset(px(3.))
}

// CSS cubic-bezier(0.22, 0.8, 0.26, 1). Invert x before evaluating y.
pub(crate) fn easing(time: f32, x1: f32, y1: f32, x2: f32) -> f32 {
    if time <= 0. || time >= 1. {
        return time.clamp(0., 1.);
    }
    let point = |u: f32, a: f32, b: f32| 3. * u * (1. - u) * ((1. - u) * a + u * b) + u * u * u;
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let mid = (lo + hi) * 0.5;
        if point(mid, x1, x2) < time {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    point((lo + hi) * 0.5, y1, 1.)
}

impl Motion {
    // The drawer overlays the page. A docked sidebar shares the available
    // width with it. Never transfer an unfinished slide across the breakpoint.
    pub fn sidebar_frame(&mut self, narrow: bool, shown: bool, win: &mut Window) -> f32 {
        let now = Instant::now();
        let index = usize::from(shown);
        let (drawer, slide) = self
            .sidebar
            .get_or_insert_with(|| (narrow, Slide::new(2, index, now)));
        let instant = *drawer != narrow || resona_platform::preferences::current().reduce_motion;
        *drawer = narrow;
        self.sidebar_fraction =
            slide.sample_for(2, index, now, instant, if narrow { 0.170 } else { 0.245 });
        if self.sidebar_fraction != slide.to {
            win.request_animation_frame();
        }
        self.sidebar_fraction
    }

    pub fn docked_fraction(&self, collapsed: bool) -> f32 {
        match self.sidebar {
            Some((false, _)) => self.sidebar_fraction,
            _ if collapsed => 0.,
            _ => 1.,
        }
    }

    fn search(&mut self, now: Instant, expanded: bool, instant: bool) {
        if instant {
            self.expanded = expanded;
            self.transition = None;
            self.openness = if expanded { 1. } else { 0. };
            return;
        }
        // Sample the active curve before reversing, even if an input arrived between frames.
        if let Some((start, from)) = self.transition {
            let target: f32 = if self.expanded { 1. } else { 0. };
            let duration = 0.210 * (target - from).abs();
            let elapsed = now.duration_since(start).as_secs_f32();
            if elapsed >= duration {
                self.openness = target;
                self.transition = None;
            } else {
                self.openness =
                    from + (target - from) * easing(elapsed / duration, 0.22, 0.8, 0.26);
            }
        }
        if self.expanded != expanded {
            self.expanded = expanded;
            let target = if expanded { 1. } else { 0. };
            self.transition = (self.openness != target).then_some((now, self.openness));
        }
    }

    // Start the reveal on navigation, not on the next display refresh. At
    // low refresh rates an all-transparent first frame costs a full interval.
    pub fn navigation_changed(&mut self, page: Page, id: Option<&str>) {
        if self.location.is_some() {
            self.track(page, id, Instant::now());
        }
    }

    fn track(&mut self, page: Page, id: Option<&str>, now: Instant) {
        let first = self.location.is_none();
        if self
            .location
            .as_ref()
            .is_none_or(|(p, i)| (*p, i.as_deref()) != (page, id))
        {
            // 0.2.5 keys the reveal by section or entry. Filtering within
            // the library leaves its toolbar and content layer opaque.
            self.location = Some((page, id.map(str::to_owned)));
            self.revealed = (!first).then_some(now);
        }
    }

    pub fn frame(&mut self, page: Page, id: Option<&str>, expanded: bool, win: &mut Window) {
        let now = Instant::now();
        let reduce = resona_platform::preferences::current().reduce_motion;
        let first = self.location.is_none();
        self.track(page, id, now);
        self.search(now, expanded, first || reduce);
        if first || reduce {
            self.revealed = None;
        }
        self.opacity = 1.;
        if let Some(start) = self.revealed {
            let time = now.duration_since(start).as_secs_f32() / 0.120;
            self.opacity = easing(time, 0., 0., 0.58);
            if time >= 1. {
                self.revealed = None;
            }
        }
        if self.transition.is_some() || self.revealed.is_some() {
            win.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing_a_surface_preserves_its_current_contour() {
        let start = Instant::now();
        let mut motion = SurfaceMotion::default();
        let mut sample = |ms, large, reduce| {
            let mut island = resona_platform::Island {
                left: 0.,
                top: 0.,
                opacity: 1.,
                width: if large { 344. } else { 204. },
                height: if large { 304. } else { 58. },
                radius: if large { 22. } else { 29. },
            };
            let t = motion.sample(
                &mut island,
                Transition::Recorder,
                start + Duration::from_millis(ms),
                reduce,
            );
            (island, t)
        };
        let idle = sample(0, false, false);
        assert_eq!(sample(10, true, false).0, idle.0);
        let mid = sample(60, true, false);
        assert!(mid.0.height > 58. && mid.0.height < 304.);
        assert_eq!(sample(60, false, false).0, mid.0);
        let folding = sample(80, false, false).0;
        assert!(folding.height < mid.0.height);
        assert_eq!(sample(80, true, false).0, folding);
        assert!(sample(89, true, false).0.height > folding.height);
        assert_eq!(sample(90, false, true), idle);
        assert_eq!(sample(95, false, false), idle);
    }

    #[test]
    fn switching_segments_retargets_in_flight_and_respects_reduced_motion() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut slide = Slide::new(4, 0, start);
        assert_eq!(slide.sample(4, 3, start, false), 0.);
        let mid = slide.sample(4, 3, at(32), false);
        assert!(mid > 0. && mid < 3.);
        assert_eq!(slide.sample(4, 0, at(32), false), mid);
        assert!(slide.sample(4, 0, at(64), false) < mid);
        assert_eq!(slide.sample(4, 0, at(212), false), 0.);
        assert_eq!(slide.sample(4, 2, at(220), true), 2.);
        assert_eq!(slide.sample(1, 0, at(221), false), 0.);
    }

    #[test]
    fn reversing_search_between_frames_keeps_position_and_finishes_early() {
        let at = Instant::now();
        let mut opening = Motion::default();
        let mut reversing = Motion::default();
        let turn = at + Duration::from_millis(32);
        opening.search(at, true, false);
        opening.search(turn, true, false);
        reversing.search(at, true, false);
        reversing.search(turn, false, false);
        assert_eq!(opening.openness, reversing.openness);
        let mut last = reversing.openness;
        assert!((0. ..1.).contains(&last));
        for ms in 1..160 {
            reversing.search(turn + Duration::from_millis(ms), false, false);
            assert!((0. ..=last).contains(&reversing.openness));
            last = reversing.openness;
        }
        assert_eq!(last, 0.);
        assert!(reversing.transition.is_none());
        opening.search(turn, true, true);
        assert_eq!(opening.openness, 1.);
        assert!(opening.transition.is_none());
    }
}
