use crate::Resona;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc, time::Instant};

pub(crate) const GUTTER: Pixels = px(10.);
const MIN_THUMB: f32 = 28.;

pub(crate) enum MainScroll {
    Document(Option<ScrollHandle>),
    Virtual(Option<ListState>),
    Embedded(ScrollHandle),
    None,
}

#[derive(Clone)]
enum Target {
    Content(ScrollHandle),
    List(ListState),
}

impl Target {
    fn metrics(&self) -> (Bounds<Pixels>, Pixels, Pixels) {
        match self {
            Self::Content(s) => (s.bounds(), -s.offset().y, s.max_offset().y),
            Self::List(s) => (
                s.viewport_bounds(),
                -s.scroll_px_offset_for_scrollbar().y,
                s.max_offset_for_scrollbar().y,
            ),
        }
    }

    fn geometry(&self, layer: Bounds<Pixels>, at_window_edge: bool) -> Option<Track> {
        let (viewport, scrolled, max) = self.metrics();
        if max <= px(0.) || viewport.is_empty() {
            return None;
        }
        let right = if at_window_edge {
            layer.right()
        } else {
            viewport.right()
        };
        let width = GUTTER.min(viewport.size.width);
        let mut track = Bounds::new(
            point(right - width, viewport.top()),
            size(width, viewport.size.height),
        )
        .intersect(&layer);
        if track.is_empty() {
            return None;
        }
        // Keep inset thumbs clear of the rounded ends of floating panels.
        if !at_window_edge {
            let inset = px(8.).min(track.size.height * 0.125);
            track.origin.y += inset;
            track.size.height -= inset * 2.;
        }
        let height = track.size.height;
        let visible = viewport.size.height;
        let maximum_thumb = height - px(4.).min(height * 0.25);
        let length = (height * (visible / (visible + max)))
            .clamp(px(MIN_THUMB).min(maximum_thumb), maximum_thumb);
        let travel = height - length;
        let y = track.top() + travel * (scrolled / max).clamp(0., 1.);
        let thumb = Bounds::new(point(track.left(), y), size(track.size.width, length));
        Some(Track {
            track,
            thumb,
            max,
            travel,
            scrolled,
            visible,
        })
    }

    fn set(&self, y: Pixels, max: Pixels) {
        let y = y.clamp(px(0.), max);
        match self {
            Self::Content(s) => s.set_offset(point(s.offset().x, -y)),
            Self::List(s) if y >= max => s.scroll_to_end(),
            Self::List(s) => s.set_offset_from_scrollbar(point(px(0.), -y)),
        }
    }

    fn dragging(&self, start: bool) {
        if let Self::List(list) = self {
            if start {
                list.scrollbar_drag_started()
            } else {
                list.scrollbar_drag_ended()
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Track {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    max: Pixels,
    travel: Pixels,
    scrolled: Pixels,
    visible: Pixels,
}

#[derive(Clone, Copy)]
struct Grab {
    inset: Pixels,
    last_y: Pixels,
}

impl Grab {
    fn move_to(&mut self, y: Pixels, track: Track, target: &Target) {
        if y != self.last_y {
            self.last_y = y;
            let progress = (y - self.inset - track.track.top()) / track.travel;
            target.set(track.max * progress, track.max);
        }
    }
}

#[derive(Clone, Copy)]
struct Hover {
    from: f32,
    to: f32,
    started: Instant,
}

impl Hover {
    fn value(self, now: Instant) -> (f32, bool) {
        let elapsed = now.duration_since(self.started).as_secs_f32() / 0.160;
        if self.from == self.to || elapsed >= 1. {
            return (self.to, false);
        }
        let t = crate::motion::easing(elapsed, 0.22, 0.8, 0.26);
        (self.from + (self.to - self.from) * t, true)
    }
}

#[derive(Default)]
pub struct Scrollbar {
    id: String,
    handle: ScrollHandle,
    target: Option<Target>,
    grab: Rc<Cell<Option<Grab>>>,
    hover: Rc<Cell<Option<Hover>>>,
    #[cfg(all(test, any(windows, feature = "gpu-probe")))]
    painted: Rc<Cell<Option<Track>>>,
}

impl Scrollbar {
    pub(crate) fn content_handle(&self) -> Option<ScrollHandle> {
        match self.target.as_ref()? {
            Target::Content(handle) => Some(handle.clone()),
            Target::List(_) => None,
        }
    }

    pub fn jump(&self, key: &str) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        let (viewport, scrolled, max) = target.metrics();
        if max <= px(0.) || viewport.is_empty() {
            return false;
        }
        let page = (viewport.size.height - px(64.)).max(px(24.));
        let y = match key {
            "home" => px(0.),
            "end" => max,
            "pageup" => scrolled - page,
            "pagedown" => scrolled + page,
            _ => return false,
        };
        target.set(y, max);
        true
    }

    fn cancel_drag(&self) {
        if self.grab.take().is_some()
            && let Some(target) = &self.target
        {
            target.dragging(false);
        }
    }

    #[cfg(all(test, any(windows, feature = "gpu-probe")))]
    pub(crate) fn painted_geometry(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>)> {
        self.painted.get().map(|state| (state.track, state.thumb))
    }

    pub(crate) fn for_content(&self, handle: &ScrollHandle, ink: Hsla) -> impl IntoElement + use<> {
        self.layer(Some(Target::Content(handle.clone())), ink, false, false)
    }

    /// Constrain the frame with the caller's layout and keep the scrollbar
    /// outside the viewport's content mask so the edge fades only affect content.
    pub(crate) fn wrap(
        &self,
        frame: Div,
        viewport: Stateful<Div>,
        handle: &ScrollHandle,
        ink: Hsla,
    ) -> Div {
        frame
            .flex()
            .flex_col()
            .min_h_0()
            .child(viewport.min_h_0().overflow_y_scroll().track_scroll(handle))
            .child(self.for_content(handle, ink))
    }

    pub(crate) fn main_layer(
        &self,
        ink: Hsla,
        top: Pixels,
        bottom: Pixels,
        embedded: bool,
    ) -> impl IntoElement + use<> {
        self.layer(self.target.clone(), ink, true, embedded)
            .top(top)
            .bottom(bottom)
    }

    fn layer(
        &self,
        target: Option<Target>,
        ink: Hsla,
        at_window_edge: bool,
        wheel_in_gutter: bool,
    ) -> impl IntoElement + Styled + use<> {
        let grab = self.grab.clone();
        let prepaint_grab = grab.clone();
        let hover = self.hover.clone();
        #[cfg(all(test, any(windows, feature = "gpu-probe")))]
        let painted = self.painted.clone();
        canvas(
            move |bounds, win, _| {
                #[cfg(all(test, any(windows, feature = "gpu-probe")))]
                painted.set(None);
                let target = target.as_ref()?;
                let Some(track) =
                    target.geometry(bounds.intersect(&win.content_mask().bounds), at_window_edge)
                else {
                    if prepaint_grab.take().is_some() {
                        target.dragging(false);
                    }
                    return None;
                };
                #[cfg(all(test, any(windows, feature = "gpu-probe")))]
                painted.set(Some(track));
                let hit = win.insert_hitbox(track.track, HitboxBehavior::BlockMouseExceptScroll);
                Some((target.clone(), track, hit))
            },
            move |_, state, win, _| {
                let Some((target, track, hit)) = state else {
                    return;
                };
                let over = hit.is_hovered(win) && track.thumb.contains(&win.mouse_position());
                let goal = if over || grab.get().is_some() { 1. } else { 0. };
                let now = Instant::now();
                let mut transition = hover.get().unwrap_or(Hover {
                    from: 0.,
                    to: 0.,
                    started: now,
                });
                if resona_platform::preferences::current().reduce_motion {
                    transition.from = goal;
                    transition.to = goal;
                } else if transition.to != goal {
                    transition = Hover {
                        from: transition.value(now).0,
                        to: goal,
                        started: now,
                    };
                }
                hover.set(Some(transition));
                let (progress, running) = transition.value(now);
                if running {
                    win.request_animation_frame();
                }
                let color = ink.opacity(0.34 + 0.18 * progress);
                let mut thumb = track.thumb;
                let x = px(3.).min(thumb.size.width * 0.3);
                let y = px(3.).min(thumb.size.height * 0.25);
                thumb.origin += point(x, y);
                thumb.size.width -= x * 2.;
                thumb.size.height -= y * 2.;
                let radius = (thumb.size.width.min(thumb.size.height) * 0.5).min(px(2.));
                win.paint_quad(fill(thumb, color).corner_radii(radius));
                win.set_cursor_style(CursorStyle::Arrow, &hit);
                if wheel_in_gutter {
                    let hit = hit.clone();
                    let target = target.clone();
                    let line_height = win.line_height();
                    // The calendar and task scrollers have their own side insets.
                    win.on_mouse_event(move |event: &ScrollEvent, phase, win, cx| {
                        if phase.bubble() && hit.should_handle_scroll(win) {
                            let dy = event.delta.pixel_delta(line_height).y;
                            if dy != px(0.) {
                                let (_, scrolled, max) = target.metrics();
                                target.set(scrolled - dy, max);
                                cx.stop_propagation();
                                win.refresh();
                            }
                        }
                    });
                }
                let drag = grab.clone();
                let start = target.clone();
                let thumb_hit = hit.clone();
                win.on_mouse_event(move |event: &MouseDownEvent, phase, win, cx| {
                    if !phase.bubble() || event.button != MouseButton::Left || !hit.is_hovered(win)
                    {
                        return;
                    }
                    let y = event.position.y;
                    if track.thumb.contains(&event.position) {
                        drag.set(Some(Grab {
                            inset: y - track.thumb.top(),
                            last_y: y,
                        }));
                        start.dragging(true);
                    } else {
                        let amount = if y < track.thumb.top() {
                            -track.visible
                        } else {
                            track.visible
                        };
                        start.set(track.scrolled + amount, track.max);
                    }
                    win.prevent_default();
                    cx.stop_propagation();
                    win.refresh();
                });
                let drag = grab.clone();
                let moved = target.clone();
                win.on_mouse_event(move |event: &MouseMoveEvent, phase, win, cx| {
                    if !phase.capture() {
                        return;
                    }
                    if let Some(mut grab) = drag.get() {
                        if event.pressed_button == Some(MouseButton::Left) {
                            grab.move_to(event.position.y, track, &moved);
                            drag.set(Some(grab));
                            cx.stop_propagation();
                        } else {
                            drag.set(None);
                            moved.dragging(false);
                        }
                        win.refresh();
                    } else if over
                        != (thumb_hit.is_hovered(win) && track.thumb.contains(&event.position))
                    {
                        win.refresh();
                    }
                });
                let drag = grab.clone();
                win.on_mouse_event(move |event: &MouseUpEvent, phase, win, cx| {
                    if phase.capture()
                        && event.button == MouseButton::Left
                        && let Some(mut grab) = drag.take()
                    {
                        // Windows can coalesce the last move before button-up.
                        // Commit the release position before unfreezing list metrics.
                        grab.move_to(event.position.y, track, &target);
                        target.dragging(false);
                        win.refresh();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

/// A vertical scrollport with state retained under a unique element key. Use
/// `Scrollbar::wrap` when the caller owns the handle for focus or navigation.
pub(crate) fn vertical(
    id: impl Into<ElementId>,
    frame: Div,
    viewport: Stateful<Div>,
    ink: Hsla,
) -> impl IntoElement {
    VerticalScroll {
        id: id.into(),
        frame,
        viewport,
        ink,
    }
}

#[derive(IntoElement)]
struct VerticalScroll {
    id: ElementId,
    frame: Div,
    viewport: Stateful<Div>,
    ink: Hsla,
}

impl RenderOnce for VerticalScroll {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        #[cfg(test)]
        let sidebar = self.id == ElementId::from("sidebar-scroll");
        let state = win.use_keyed_state(self.id, cx, |_, _| Scrollbar::default());
        let bar = state.read(cx);
        let frame = bar.wrap(self.frame, self.viewport, &bar.handle, self.ink);
        // GPUI 0.3 stores children of tracked viewports on the scroll handle
        // instead of passing them to the viewport's prepaint listener.
        #[cfg(test)]
        if sidebar && let Some(root) = win.root::<Resona>().flatten() {
            let record = root.read(cx).appearance.bounds_recorder("sidebar-pages");
            let handle = bar.handle.clone();
            return frame.on_children_prepainted(move |_, _, _| {
                let rows = (0..handle.children_count())
                    .filter_map(|i| handle.bounds_for_item(i))
                    .collect::<Vec<_>>();
                record(&rows);
            });
        }
        frame
    }
}

impl Resona {
    pub(crate) fn main_scroll(&mut self, id: &str, source: MainScroll) -> Option<ScrollHandle> {
        if self.scrollbar.id != id {
            self.scrollbar.cancel_drag();
            self.scrollbar = Scrollbar {
                id: id.to_owned(),
                ..Default::default()
            };
        }
        let (target, handle) = match source {
            MainScroll::Document(handle) => {
                let handle = handle.unwrap_or_else(|| self.scrollbar.handle.clone());
                (Some(Target::Content(handle.clone())), Some(handle))
            }
            MainScroll::Virtual(list) => (list.map(Target::List), None),
            MainScroll::Embedded(handle) => (Some(Target::Content(handle)), None),
            MainScroll::None => (None, None),
        };
        if target.is_none()
            || matches!(&target, Some(Target::List(list)) if !list.is_scrollbar_dragging())
        {
            self.scrollbar.cancel_drag();
        }
        self.scrollbar.target = target;
        handle
    }
}
