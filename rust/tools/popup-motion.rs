//! Compiled into the pinned GPUI scene on both platforms. Keep layout, text
//! shaping and the popup's scroll extent constant. Only project the final
//! paint commands and their hit regions. A closing popup has no input tree.
use super::{PaintOperation, Primitive, Scene, TransformationMatrix};
use crate::{
    Bounds, ElementId, GlobalElementId, Pixels, Point, ScaledPixels, Size, SpringConfig,
    SpringState, Window, point, size,
};
use std::{ops::Range, time::Instant};

const OPEN: SpringConfig = SpringConfig::new(1369., 74., 1.);
const CLOSE: SpringConfig = SpringConfig::new(2116., 92., 1.);
const EPSILON: f32 = 0.006;

#[derive(Default)]
pub(crate) struct Popups {
    layers: Vec<Layer>,
    pub(crate) now: Option<Instant>,
    viewport: Option<(Size<Pixels>, f32)>,
}

#[derive(Clone)]
struct Layer {
    key: ElementId,
    id: GlobalElementId,
    spring: SpringState,
    opened: Instant,
    updated: Instant,
    visible: bool,
    seen: bool,
    origin: Point<Pixels>,
    size: Size<Pixels>,
    shrink: f32,
    reduced: fn() -> bool,
    range: Range<usize>,
}

impl Layer {
    fn step(&mut self, now: Instant, visible: bool) {
        let config = if self.visible { OPEN } else { CLOSE };
        let dt = now.saturating_duration_since(self.updated).as_secs_f32();
        self.updated = now;
        self.spring = config.step(self.spring, if self.visible { 1. } else { 0. }, dt);
        if visible && !self.visible {
            self.opened = now;
        }
        self.visible = visible;
        let target = if visible { 1. } else { 0. };
        if (self.reduced)() || config.is_settled(self.spring, target, EPSILON) {
            self.spring = SpringState {
                position: target,
                velocity: 0.,
            };
        }
    }

    fn amount(&self) -> f32 {
        self.spring.position.clamp(0., 1.)
    }

    fn scale(&self) -> f32 {
        1. - self.shrink * (1. - self.amount())
    }

    fn project(&self, mut b: Bounds<Pixels>) -> Bounds<Pixels> {
        b.origin = self.origin + (b.origin - self.origin) * self.scale();
        b.size = b.size.map(|v| v * self.scale());
        b
    }
}

impl Window {
    /// Predict this frame for an OS blur region before laying out its matching menu.
    pub fn resona_popup_progress(&self, key: ElementId, visible: bool) -> f32 {
        if let Some(layer) = self.resona_popups.layers.iter().find(|l| l.key == key) {
            let mut next = layer.clone();
            next.step(self.resona_popups.now.unwrap_or_else(Instant::now), visible);
            next.amount()
        } else if visible {
            0.1
        } else {
            0.
        }
    }

    pub(crate) fn resona_popup_layout(
        &mut self,
        key: ElementId,
        pivot: Point<f32>,
        shrink: f32,
        reduced: fn() -> bool,
        bounds: Bounds<Pixels>,
        first_hit: usize,
    ) -> usize {
        let viewport = (self.viewport_size(), self.scale_factor());
        let id = self.with_global_id(key.clone(), |id, _| id.clone());
        let layers = &mut self.resona_popups;
        if layers.viewport != Some(viewport) {
            // Previously cached atlas tiles are invalid across a DPI change.
            layers.viewport = Some(viewport);
            layers.layers.retain(|layer| layer.visible);
        }
        let now = layers.now.unwrap_or_else(Instant::now);
        let origin =
            bounds.origin + point(bounds.size.width * pivot.x, bounds.size.height * pivot.y);
        let index = layers
            .layers
            .iter()
            .position(|layer| layer.id == id)
            .unwrap_or_else(|| {
                layers.layers.push(Layer {
                    key,
                    id,
                    spring: SpringState {
                        position: 0.10,
                        velocity: 0.,
                    },
                    opened: now,
                    updated: now,
                    visible: true,
                    seen: false,
                    origin,
                    size: bounds.size,
                    shrink,
                    reduced,
                    range: 0..0,
                });
                layers.layers.len() - 1
            });
        let layer = &mut layers.layers[index];
        layer.origin = origin;
        layer.size = bounds.size;
        layer.shrink = shrink;
        layer.step(now, true);
        if layer.scale() != 1. {
            for hit in &mut self.next_frame.hitboxes[first_hit..] {
                hit.bounds = layer.project(hit.bounds);
                hit.content_mask.bounds = layer.project(hit.content_mask.bounds);
            }
        }
        index
    }

    pub(crate) fn resona_popup_painted(&mut self, index: usize, start: usize) {
        let layers = &mut self.resona_popups.layers;
        let mut end = self.next_frame.scene.len();
        // The scrim owns only the prefix before its separately animated
        // dialog. Replaying the whole subtree here would duplicate the card
        // or suppress its scale on exit.
        if layers[index].shrink == 0. {
            for child in layers
                .iter()
                .filter(|child| child.seen && child.range.start >= start)
            {
                end = end.min(child.range.start);
            }
        }
        let state = &mut layers[index];
        state.range = start..end;
        state.seen = true;
    }

    pub(crate) fn resona_finish_popups(&mut self) {
        if self.resona_popups.layers.is_empty() {
            return;
        }
        let viewport = (self.viewport_size(), self.scale_factor());
        let now = self.resona_popups.now.unwrap_or_else(Instant::now);
        let valid = self.resona_popups.viewport == Some(viewport);
        let prev = &self.rendered_frame.scene;
        let scene = &mut self.next_frame.scene;
        let live_end = scene.len();
        let layers = &mut self.resona_popups.layers;
        // A disappearing parent already includes any non-deferred children.
        // Replay only painting, never focus handles, hitboxes or callbacks.
        let mut closed: Vec<Range<usize>> = Vec::new();
        layers.retain_mut(|layer| {
            if std::mem::take(&mut layer.seen) {
                return true;
            }
            layer.step(now, false);
            let range = layer.range.clone();
            if !valid
                || layer.amount() == 0.
                || range.is_empty()
                || range.end > prev.len()
                || closed
                    .iter()
                    .any(|outer| outer.start <= range.start && outer.end >= range.end)
            {
                return false;
            }
            closed.push(range.clone());
            let start = scene.len();
            scene.replay(range, prev);
            layer.range = start..scene.len();
            true
        });
        layers.sort_by_key(|layer| (layer.range.start, std::cmp::Reverse(layer.range.end)));
        if layers
            .iter()
            .any(|layer| !layer.visible || layer.amount() < 1.)
        {
            scene.project_popups(layers, viewport.1, live_end);
            self.on_next_frame(|win, _| win.refresh());
        }
    }
}

impl Scene {
    fn project_popups(&mut self, layers: &[Layer], dpi: f32, live_end: usize) {
        // Keep retiring surfaces behind the menus which replaced them, but
        // above their parent. Cache indices stay in original paint order.
        let mut raw = std::mem::take(self);
        let mut segments: Vec<Range<usize>> = Vec::new();
        let mut cursor = 0;
        for exit in layers.iter().filter(|l| !l.visible) {
            let at = layers
                .iter()
                .find(|l| l.visible && l.opened > exit.opened)
                .map_or(live_end, |l| l.range.start)
                .max(cursor);
            segments.push(cursor..at);
            segments.push(exit.range.clone());
            cursor = at;
        }
        segments.push(cursor..live_end);
        let poses: Vec<_> = layers
            .iter()
            .map(|l| (&l.range, Pose::new(l, dpi)))
            .collect();
        for range in segments {
            for index in range {
                if let PaintOperation::Primitive(primitive) = &raw.paint_operations[index]
                    && let Some((_, pose)) = poses.iter().rev().find(|(r, _)| r.contains(&index))
                    && (pose.factor != 1. || pose.opacity != 1.)
                {
                    let mut primitive = primitive.clone();
                    pose.apply(&mut primitive);
                    self.insert_primitive(primitive);
                } else {
                    self.replay(index..index + 1, &raw);
                }
            }
        }
        // View cache ranges and exit frames always address the unscaled
        // originals, including after a reversal partway through an opening.
        self.paint_operations = std::mem::take(&mut raw.paint_operations);
    }
}

struct Pose {
    factor: f32,
    offset: Point<ScaledPixels>,
    opacity: f32,
    face: Size<ScaledPixels>,
    shade: bool,
}
impl Pose {
    fn new(layer: &Layer, dpi: f32) -> Self {
        let t = layer.amount();
        let factor = layer.scale();
        Self {
            factor,
            offset: layer.origin.scale(dpi) * (1. - factor),
            opacity: 1. - (1. - t).powi(2),
            face: layer.size.scale(dpi * factor),
            shade: layer.shrink == 0.,
        }
    }
    fn rect(&self, b: &mut Bounds<ScaledPixels>) {
        b.origin = b.origin * self.factor + self.offset;
        b.size = b.size.map(|v| v * self.factor);
    }
    fn apply(&self, primitive: &mut Primitive) {
        let s = self.factor;
        let alpha = self.opacity;
        let transform = TransformationMatrix::unit()
            .translate(self.offset)
            .scale(size(s, s));
        let length = |v: &ScaledPixels| *v * s;
        match primitive {
            Primitive::Quad(q) => {
                self.rect(&mut q.bounds);
                self.rect(&mut q.content_mask.bounds);
                q.corner_radii = q.corner_radii.map(length);
                q.border_widths = q.border_widths.map(length);
                let effect = q.background.resona_effect();
                // Do not alter marker parameters or diminish a live backdrop.
                if effect == 0 || matches!(effect, 8 | 14 | 28) {
                    // A translucent copy of a solid menu would reveal sharp
                    // text underneath. Fade its ink over a solid face, and
                    // retain the blur at full strength on glass.
                    let opaque_face = q.bounds.size.width >= self.face.width * 0.95
                        && q.bounds.size.height >= self.face.height * 0.95
                        && q.background.as_solid().is_some_and(|c| c.a >= 0.99);
                    let coverage = (alpha * 8.).min(1.);
                    let opacity = if opaque_face && !self.shade {
                        coverage
                    } else {
                        alpha
                    };
                    q.background = q.background.opacity(opacity);
                    if matches!(effect, 8 | 14 | 28) {
                        q.background.colors[0].percentage =
                            (q.background.colors[0].percentage + 1.) * coverage - 1.;
                    }
                    q.border_color = q.border_color.opacity(alpha);
                }
            }
            Primitive::Shadow(sh) => {
                self.rect(&mut sh.bounds);
                self.rect(&mut sh.element_bounds);
                self.rect(&mut sh.shape_bounds);
                self.rect(&mut sh.content_mask.bounds);
                sh.blur_radius *= s;
                sh.corner_radii = sh.corner_radii.map(length);
                sh.shape_corner_radii = sh.shape_corner_radii.map(length);
                sh.color = sh.color.opacity(alpha);
            }
            Primitive::MonochromeSprite(g) => {
                self.rect(&mut g.content_mask.bounds);
                g.transformation = transform.compose(g.transformation);
                g.color = g.color.opacity(alpha);
            }
            Primitive::SubpixelSprite(g) => {
                self.rect(&mut g.content_mask.bounds);
                g.transformation = transform.compose(g.transformation);
                g.color = g.color.opacity(alpha);
            }
            Primitive::PolychromeSprite(g) => {
                self.rect(&mut g.content_mask.bounds);
                self.rect(&mut g.bounds);
                g.corner_radii = g.corner_radii.map(length);
                g.opacity *= alpha;
            }
            Primitive::Underline(u) => {
                self.rect(&mut u.content_mask.bounds);
                self.rect(&mut u.bounds);
                u.thickness *= s;
                u.color = u.color.opacity(alpha);
            }
            Primitive::Path(path) => {
                self.rect(&mut path.bounds);
                self.rect(&mut path.paint.bounds);
                self.rect(&mut path.paint.content_mask.bounds);
                path.paint.color = path.paint.color.opacity(alpha);
                let offset = point(self.offset.x.0, self.offset.y.0);
                let tiles = std::rc::Rc::make_mut(&mut path.tiles);
                self.rect(&mut tiles.bounds);
                for tile in &mut tiles.tiles {
                    for p in [
                        &mut tile.top_left,
                        &mut tile.bottom_right,
                        &mut tile.reference,
                        &mut tile.curves_top_left,
                        &mut tile.curves_bottom_right,
                    ] {
                        *p = *p * s + offset;
                    }
                }
                for c in &mut tiles.curves {
                    c.p0 = c.p0 * s + offset;
                    c.p1 = c.p1 * s + offset;
                    c.a = c.a * s;
                    c.b = c.b * s;
                }
            }
            Primitive::Surface(_) | Primitive::NativeView(_) => {}
        }
    }
}
