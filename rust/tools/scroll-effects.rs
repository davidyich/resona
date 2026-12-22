// Compiled into the pinned GPUI core on Windows and macOS. The renderer
// takes the snapshot after painting each container and before its children.
// Restoring only the edge strips keeps nested glass, shadows and the window's
// native material continuous. See ui/scroll-edges.css for the source curves.
use crate::{
    Bounds, ElementId, FocusId, Overflow, Pixels, Point, Window, black, fill, linear_color_stop,
    linear_gradient, px,
};
use std::{cell::RefCell, rc::Rc};

// Keep transitions local to the painted control. No global timer, view
// invalidation after settling, or interpolation of native blur markers.
#[derive(Clone, Copy, PartialEq)]
struct Paint {
    fill: crate::Rgba,
    text: crate::Rgba,
    opacity: f32,
}

pub(crate) struct Transition {
    from: Paint,
    target: Paint,
    started: std::time::Instant,
}

fn mix(a: crate::Rgba, b: crate::Rgba, t: f32) -> crate::Rgba {
    let alpha = a.a * (1. - t) + b.a * t;
    if alpha == 0. {
        return b;
    }
    let u = b.a * t / alpha;
    crate::Rgba {
        r: a.r + (b.r - a.r) * u,
        g: a.g + (b.g - a.g) * u,
        b: a.b + (b.b - a.b) * u,
        a: alpha,
    }
}

impl Transition {
    fn sample(&self, now: std::time::Instant) -> Paint {
        let elapsed = now.duration_since(self.started).as_secs_f32();
        if elapsed >= 0.160 || self.from == self.target {
            return self.target;
        }
        let t = 1. - (1. - elapsed / 0.160).powi(3);
        Paint {
            fill: mix(self.from.fill, self.target.fill, t),
            // Labels are shaped with the destination ink during layout.
            // Paint their SVGs with the same ink even on the first frame.
            text: self.target.text,
            opacity: self.from.opacity + (self.target.opacity - self.from.opacity) * t,
        }
    }
}

pub(crate) fn transition(state: &mut Option<Box<Transition>>, style: &mut crate::Style,
                         window: &mut Window, enabled: bool) {
    if !enabled {
        *state = None;
        return;
    }
    let fill = match &style.background {
        Some(crate::Fill::Color(background)) => {
            let Some(color) = background.as_solid() else {
                *state = None;
                return;
            };
            color
        }
        None => crate::transparent_black(),
    };
    let next = Paint {
        fill: fill.to_rgb(),
        text: style.text.color.unwrap_or_else(|| window.text_style().color).to_rgb(),
        opacity: style.opacity.unwrap_or(1.),
    };
    let Some(anim) = state else {
        *state = Some(Box::new(Transition { from: next, target: next, started: std::time::Instant::now() }));
        return;
    };
    if anim.from == next && anim.target == next {
        return;
    }
    let now = std::time::Instant::now();
    let mut current = anim.sample(now);
    if anim.target != next {
        // GPUI shapes label runs before drawing the control. When a disabled
        // action becomes primary (or the reverse), its glyphs already use the
        // new ink. Start the new ink and fill together, then ease in the pair.
        // Interpolating through grey makes the label disappear in both themes.
        let tone = |c: crate::Rgba| c.r * 0.213 + c.g * 0.715 + c.b * 0.072;
        if (tone(anim.target.text) - tone(next.text)).abs() > 0.55
            && anim.target.fill != next.fill && anim.target.fill.a > 0. && next.fill.a > 0.
        {
            current = Paint { opacity: next.opacity * 0.82, ..next };
        }
        anim.from = current;
        anim.target = next;
        anim.started = now;
    }
    current.text = next.text;
    if current == next {
        anim.from = next;
        return;
    }
    style.background = Some(current.fill.into());
    style.opacity = Some(current.opacity);
    window.request_animation_frame();
}

// GPUI's tab order includes clipped children of a scrollable Div. Retain
// their actual prepaint bounds, so keyboard navigation reveals the new
// target before its first focused frame. Pointer focus never moves a pane.
type Offset = Rc<RefCell<Point<Pixels>>>;

fn entry_page(name: &str) -> bool {
    // The main detail ID ends with its tab index. Recording dialogs also
    // use entry-* IDs, but their scrollports own both edges.
    name.starts_with("entry-")
        && name
            .rsplit_once('-')
            .is_some_and(|(_, tab)| tab.parse::<usize>().is_ok())
}

struct Pane {
    parent: Option<usize>,
    bounds: Bounds<Pixels>,
    position: Offset,
    previous: Point<Pixels>,
    max: Point<Pixels>,
    top: Pixels,
}

#[derive(Default)]
pub(crate) struct FocusRegions {
    panes: Vec<Pane>,
    current: Option<usize>,
    stops: Vec<(FocusId, usize, Bounds<Pixels>)>,
    hint_owner: Option<FocusId>,
    pub(crate) hint_epoch: u64,
}

impl Window {
    // Keep an explicit target so Esc can dismiss the hint without blurring
    // the control or starting a new timer on the very next frame.
    pub(crate) fn resona_hint_target(&self, id: Option<FocusId>) -> bool {
        id.is_some()
            && self.last_input_was_keyboard()
            && self.focus == id
            && self.resona_focus.hint_owner == id
    }

    pub(crate) fn resona_cancel_hint(&mut self) {
        let state = &mut self.resona_focus;
        state.hint_owner = None;
        state.hint_epoch = state.hint_epoch.wrapping_add(1);
        if self.tooltip_bounds.is_some() {
            self.refresh();
        }
    }
}

impl FocusRegions {
    pub(crate) fn reset(&mut self) {
        self.panes.clear();
        self.stops.clear();
        self.current = None;
    }

    pub(crate) fn record(&mut self, id: FocusId, rect: Bounds<Pixels>) {
        if let Some(parent) = self.current {
            self.stops.push((id, parent, rect));
        }
    }

    pub(crate) fn enter(
        &mut self,
        id: Option<&ElementId>,
        bounds: Bounds<Pixels>,
        position: Option<&Offset>,
        mut max: Point<Pixels>,
        horizontal: bool,
        vertical: bool,
    ) -> Option<usize> {
        let parent = self.current;
        if !horizontal {
            max.x = px(0.);
        }
        if !vertical {
            max.y = px(0.);
        }
        if let Some(position) = position
            && (max.x > px(0.) || max.y > px(0.))
        {
            let top = match id {
                Some(ElementId::Name(n)) if n.starts_with("settings-") => px(48.),
                Some(ElementId::Name(n)) if entry_page(n) => px(38.),
                _ => px(16.),
            };
            self.current = Some(self.panes.len());
            self.panes.push(Pane {
                parent,
                bounds,
                top,
                max,
                previous: *position.borrow(),
                position: position.clone(),
            });
        }
        parent
    }

    pub(crate) fn exit(&mut self, parent: Option<usize>) {
        self.current = parent;
    }

    pub(crate) fn reveal(&mut self, id: FocusId) {
        self.hint_owner = Some(id);
        let Some(&(_, mut index, mut rect)) = self.stops.iter().find(|stop| stop.0 == id) else {
            return;
        };
        loop {
            let pane = &self.panes[index];
            let Ok(mut pos) = pane.position.try_borrow_mut() else {
                return;
            };
            let axis = |start: Pixels, length: Pixels, frame: Pixels, pad: Pixels| {
                let space = frame - length;
                let end_pad = px(16.).min(space * 0.5).max(px(0.));
                let low = pad.min(space - end_pad).max(px(0.));
                start.clamp(low, (space - end_pad).max(low)) - start
            };
            let start = rect.origin - pane.bounds.origin;
            if pane.max.x > px(0.) {
                let dx = axis(start.x, rect.size.width, pane.bounds.size.width, px(16.));
                pos.x = (pane.previous.x + dx).clamp(-pane.max.x, px(0.));
            }
            if pane.max.y > px(0.) {
                let dy = axis(start.y, rect.size.height, pane.bounds.size.height, pane.top);
                pos.y = (pane.previous.y + dy).clamp(-pane.max.y, px(0.));
            }
            let Some(parent) = pane.parent else { break };
            rect.origin += *pos - pane.previous;
            rect = rect.intersect(&pane.bounds);
            index = parent;
        }
    }
}

#[derive(Default)]
pub(crate) struct Edges {
    bands: [Option<(Bounds<Pixels>, u32)>; 4],
}

fn marker(win: &mut Window, rect: Bounds<Pixels>, effect: u32) {
    let ink = black().opacity(0.001);
    let flag = linear_gradient(
        1024. + effect as f32,
        linear_color_stop(ink, 0.),
        linear_color_stop(ink, 1.),
    );
    win.paint_quad(fill(rect, flag));
}

impl Edges {
    fn push(&mut self, win: &mut Window, bounds: Bounds<Pixels>, code: u32, length: Pixels) {
        if length < px(0.5) || bounds.is_empty() || win.element_opacity() == 0. {
            return;
        }
        let mut band = bounds;
        if matches!(code, 204 | 205) {
            band.size.width = length.min(bounds.size.width * 0.5);
            if code == 205 {
                band.origin.x = bounds.right() - band.size.width;
            }
        } else {
            let limit = if code == 207 {
                (bounds.size.height - px(16.)).max(px(0.))
            } else {
                bounds.size.height * 0.5
            };
            band.size.height = length.min(limit);
            if code == 203 || code == 207 {
                band.origin.y = bounds.bottom() - band.size.height;
            }
        }
        if band.size.width < px(0.5) || band.size.height < px(0.5) {
            return;
        }
        if let Some(slot) = self.bands.iter_mut().find(|b| b.is_none()) {
            marker(win, band, 201);
            *slot = Some((band, code));
        }
    }

    pub(crate) fn library(
        win: &mut Window,
        bounds: Bounds<Pixels>,
        offset: Pixels,
        max: Pixels,
    ) -> Self {
        let mut edges = Self::default();
        // The library, transcripts and search results use the progressive
        // dock effect for their bottom edge.
        edges.push(win, bounds, 206, offset.min(max).min(px(48.)));
        edges
    }

    pub(crate) fn begin(
        win: &mut Window,
        bounds: Bounds<Pixels>,
        id: Option<&ElementId>,
        offset: Point<Pixels>,
        (max, bottom_padding): (Point<Pixels>, Pixels),
        overflow: Point<Overflow>,
    ) -> Self {
        let name: &str = match id {
            Some(ElementId::Name(n)) => n.as_ref(),
            _ => "",
        };
        let mut edges = Self::default();
        if overflow.y == Overflow::Scroll && max.y > px(0.) {
            let (top, depth, bottom, rest) =
                if name.starts_with("settings-") && name != "settings-tabs" {
                    (
                        208,
                        (win.viewport_size().height * 0.08).clamp(px(48.), px(64.)),
                        203,
                        // The save actions overlap the last 29px of the scrollport.
                        // Keep the text above them readable as it fades out.
                        if bottom_padding > px(0.) { px(40.) } else { px(14.) },
                    )
                } else if entry_page(name) {
                    (206, px(48.), 203, px(0.))
                } else if name.starts_with("dock-page-") {
                    // The dock already applies the entire lower mask.
                    (202, px(14.), 203, px(0.))
                } else if name == "calendar-scroll" {
                    (206, px(16.), 207, bottom_padding.max(px(28.)))
                } else {
                    let depth = if name == "chat-mentions" {
                        px(22.)
                    } else {
                        px(14.)
                    };
                    (202, depth, 203, depth)
                };
            edges.push(win, bounds, top, offset.y.min(depth));
            edges.push(win, bounds, bottom, (max.y - offset.y).min(rest));
        }
        if overflow.x == Overflow::Scroll && max.x > px(0.) {
            edges.push(win, bounds, 204, offset.x.min(px(14.)));
            edges.push(win, bounds, 205, (max.x - offset.x).min(px(14.)));
        }
        edges
    }

    pub(crate) fn finish(self, win: &mut Window) {
        for (bounds, code) in self.bands.into_iter().rev().flatten() {
            marker(win, bounds, code);
        }
    }
}
