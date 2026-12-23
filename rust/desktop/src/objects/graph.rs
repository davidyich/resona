use super::{
    Dialog, Language, Resona, TypeFilter, cache, icon, icons,
    layout::{Camera, FitArea, Layout, Pos},
    object_controls_bottom, string, type_label,
};
use crate::appearance::Picker;
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::{cell::Cell, collections::HashMap, path::Path, rc::Rc, time::Instant};

#[cfg(all(test, windows))]
mod render_test;

#[cfg(test)]
mod gesture_test;
mod links;

#[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
mod pixels;
#[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
pub(super) use pixels::check_grid;

const FILE: &str = "resona.graph-options.v1.json";
const TOP_OVERLAP: f32 = 52.;
const TOP_FADE_TAIL: f32 = 12.;
pub(super) const CARD_WIDTH: f32 = 156.;
pub(super) const CARD_HEIGHT: f32 = 72.;
pub(super) const LINK_HANDLE_SIZE: f32 = 22.;

// Keep the camera coordinates intact. The visual transition extends behind
// the toolbar, while the interaction area starts below its last row.
struct ViewportClip {
    content: AnyElement,
    hit_top: Pixels,
    paint_top: Pixels,
    #[cfg(feature = "dock-filter")]
    fade_end: Pixels,
}

impl Element for ViewportClip {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        win: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.content.request_layout(win, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        mut bounds: Bounds<Pixels>,
        _: &mut (),
        win: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hidden = self.hit_top.min(bounds.size.height);
        bounds.origin.y += hidden;
        bounds.size.height =
            (bounds.size.height - hidden - px(crate::workspace::STATUS_HEIGHT)).max(px(0.));
        let mask = ContentMask { bounds };
        win.with_content_mask(Some(mask), |win| self.content.prepaint(win, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        mut bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut Self::PrepaintState,
        win: &mut Window,
        cx: &mut App,
    ) {
        let hidden = self.paint_top.min(bounds.size.height);
        bounds.origin.y += hidden;
        bounds.size.height =
            (bounds.size.height - hidden - px(crate::workspace::STATUS_HEIGHT)).max(px(0.));
        win.with_content_mask(Some(ContentMask { bounds }), |win| {
            #[cfg(feature = "dock-filter")]
            let band = Bounds {
                origin: bounds.origin,
                size: size(
                    bounds.size.width,
                    (self.fade_end - self.paint_top).clamp(px(0.), bounds.size.height * 0.5),
                ),
            };
            // Snapshot the background (including the grid) and blend the
            // complete graph back into it, preserving the surface alpha.
            #[cfg(feature = "dock-filter")]
            let marker = |win: &mut Window, band: Bounds<Pixels>, code| {
                if !band.is_empty() {
                    win.paint_quad(fill(
                        band,
                        crate::style::backdrop(code, black().opacity(0.001)),
                    ));
                }
            };
            #[cfg(feature = "dock-filter")]
            let bottom_band = Bounds {
                origin: point(bounds.left(), bounds.bottom() - band.size.height),
                size: band.size,
            };
            #[cfg(feature = "dock-filter")]
            {
                marker(win, band, 201.);
                marker(win, bottom_band, 201.);
            }
            self.content.paint(win, cx);
            #[cfg(feature = "dock-filter")]
            {
                marker(win, band, 206.);
                marker(win, bottom_band, 207.);
            }
        });
    }
}

// The grid is a single canvas. Fade the boundary rows without painting an
// overlay over the native material or applying the scroll filter to the dock.
fn grid_opacity(y: f32, height: f32, clearance: f32) -> f32 {
    let remaining = height - y;
    if y < 20. {
        0.15 * y / 20.
    } else if y < 54. {
        0.15 + 0.65 * (y - 20.) / 34.
    } else if y < 78. {
        0.8 + 0.2 * (y - 54.) / 24.
    } else if remaining < clearance {
        0.75 * remaining / clearance
    } else if remaining < clearance + 18. {
        0.75 + 0.25 * (remaining - clearance) / 18.
    } else {
        1.
    }
}

pub(super) fn paint_grid(
    area: Bounds<Pixels>,
    clearance: f32,
    alpha: f32,
    ink: Hsla,
    win: &mut Window,
) {
    let height = f32::from(area.size.height);
    let columns = (f32::from(area.size.width) / 20.) as i32;
    let dpi = win.scale_factor();
    let side = px((1.4 * dpi).round().max(1.) / dpi);
    // The static screen-space pattern needs no path tessellation. Keep every
    // dot at least one device pixel when the viewport lands between pixels.
    win.paint_layer(|win| {
        for j in 0..(height / 20.) as i32 {
            let y = j as f32 * 20. + 10.;
            let color = ink.opacity(0.24 * alpha * grid_opacity(y, height, clearance));
            for i in 0..columns {
                let center = area.origin + point(px(i as f32 * 20. + 10.), px(y));
                let dot = Bounds::centered_at(center, size(side, side));
                win.paint_quad(fill(dot, color).corner_radii(side * 0.5));
            }
        }
    });
}

struct GridFade {
    from: f32,
    to: f32,
    started: Instant,
}

impl GridFade {
    fn sample(&self, now: Instant) -> (f32, bool) {
        let progress = now.duration_since(self.started).as_secs_f32() / 0.18;
        if progress >= 1. {
            return (self.to, false);
        }
        let eased = 1. - (1. - progress).powi(3);
        (self.from + (self.to - self.from) * eased, true)
    }
}

#[::core::prelude::v1::test]
fn graph_grid_changes_direction_from_its_current_opacity() {
    use std::time::Duration;

    let start = Instant::now();
    let mut graph = Graph::default();
    graph.fade_grid(false, true, start);
    let Some(entering) = &graph.grid_fade else {
        panic!("missing grid transition");
    };
    assert_eq!(entering.sample(start), (0., true));
    let halfway = start + Duration::from_millis(90);
    let (middle, _) = entering.sample(halfway);
    assert!(0. < middle && middle < 1.);
    graph.fade_grid(true, false, halfway);
    let exiting = graph.grid_fade.unwrap();
    if resona_platform::preferences::current().reduce_motion {
        assert_eq!(exiting.sample(halfway), (1., true));
    } else {
        assert_eq!(exiting.sample(halfway), (middle, true));
    }
    assert_eq!(
        exiting.sample(halfway + Duration::from_millis(180)),
        (0., false)
    );
}

#[derive(Clone, Copy)]
pub(super) struct Options {
    pub physics: bool,
    pub grid: bool,
    pub labels: bool,
    pub distance: f64,
    pub repulsion: f64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            physics: true,
            grid: true,
            labels: true,
            distance: 230.,
            repulsion: 650.,
        }
    }
}
impl Options {
    fn load(profile: &Path) -> Self {
        let mut options = Self::default();
        if let Some(v) = std::fs::read(profile.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            options.grid = v["grid"].as_bool().unwrap_or(true);
            options.labels = v["labels"].as_bool().unwrap_or(true);
            options.physics = v["physics"].as_bool().unwrap_or(true);
            if let Some(n) = v["distance"]
                .as_f64()
                .filter(|n| [190., 230., 330.].contains(n))
            {
                options.distance = n
            }
            if let Some(n) = v["repulsion"]
                .as_f64()
                .filter(|n| [200., 650., 1800.].contains(n))
            {
                options.repulsion = n
            }
        }
        options
    }
    fn save(self, profile: &Path) -> anyhow::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(profile)?;
        serde_json::to_writer(
            &mut tmp,
            &json!({"physics":self.physics,"grid":self.grid,"labels":self.labels,"distance":self.distance,"repulsion":self.repulsion}),
        )?;
        tmp.persist(profile.join(FILE))?;
        Ok(())
    }
}

struct Drag {
    start: Point<Pixels>,
    from: Pos,
    index: Option<usize>,
    button: MouseButton,
    on_edge: bool,
    moved: bool,
}
struct LinkDrag {
    start: Pos,
    tip: Option<Pos>,
}
impl LinkDrag {
    fn moved(&self, point: Pos) -> bool {
        (point.x - self.start.x).hypot(point.y - self.start.y) >= 5.
    }
}

#[derive(Clone)]
pub(super) struct Placement {
    pub id: String,
    point: Pos,
}

enum DropTarget {
    Card(usize),
    Space,
    Blocked,
}

struct Card {
    id: String,
    title: SharedString,
    label: SharedString,
    kind: String,
    links: Vec<usize>,
    entry: String,
    busy: bool,
}

#[derive(Default)]
pub(super) struct Graph {
    #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
    stripe_phase: Option<bool>,
    options: Options,
    loaded: bool,
    grid_fade: Option<GridFade>,
    layout: Option<Layout>,
    camera: Camera,
    area: Pos,
    fit_area: FitArea,
    fit_pending: bool,
    last_fit: Option<Camera>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    top_inset: Pixels,
    keys: Vec<String>,
    cards: Vec<Card>,
    revision: Option<u64>,
    root: std::path::PathBuf,
    filter: TypeFilter,
    language: Option<Language>,
    pub(super) populated: bool,
    focus: HashMap<String, (FocusHandle, FocusHandle)>,
    drag: Option<Drag>,
    connecting: Option<usize>,
    link_drag: Option<LinkDrag>,
    pub(super) placement: Option<Placement>,
    hover: Option<usize>,
    selected: Option<(usize, usize)>,
    hover_edge: Option<(usize, usize)>,
    edge_focus: Vec<FocusHandle>,
    viewport_focus: Option<FocusHandle>,
    pub(super) options_anchor: Rc<Cell<Bounds<Pixels>>>,
    pub(super) options_focus: Option<FocusHandle>,
}
fn pxpos(p: Pos) -> Point<Pixels> {
    point(px(p.x as f32), px(p.y as f32))
}
fn f(p: Pixels) -> f64 {
    f32::from(p) as f64
}

impl Graph {
    pub(super) fn grid_level(&self, visible: bool, now: Instant) -> (f32, bool) {
        let target = f32::from(u8::from(visible && self.options.grid));
        self.grid_fade
            .as_ref()
            .filter(|fade| fade.to == target)
            .filter(|_| !resona_platform::preferences::current().reduce_motion)
            .map_or((target, false), |fade| fade.sample(now))
    }

    pub(super) fn fade_grid(&mut self, was_visible: bool, visible: bool, now: Instant) {
        let (from, _) = self.grid_level(was_visible, now);
        let to = f32::from(u8::from(visible && self.options.grid));
        self.grid_fade = (from != to).then_some(GridFade {
            from,
            to,
            started: now,
        });
    }

    pub fn update(
        &mut self,
        profile: &crate::Profile,
        indexes: &cache::Cache,
        filter: &TypeFilter,
        lang: Language,
        viewport: Size<Pixels>,
        dock_clearance: Pixels,
        cx: &App,
    ) -> bool {
        if !self.loaded {
            self.options = Options::load(profile.path());
            self.loaded = true;
        }
        self.top_inset = px(TOP_OVERLAP) + object_controls_bottom(viewport.width);
        self.options_focus.get_or_insert_with(|| cx.focus_handle());
        let area = Pos::new(f(viewport.width), f(viewport.height));
        let lib = &profile.library;
        // A physics or pointer frame changes only the projection. Rebuilding
        // occurrences, aliases, edges and accessible labels is independent
        // of the camera and can be shared until the next library edit.
        let resized = self.area.x != area.x || self.area.y != area.y;
        self.area = area;
        let refit = if self.root != lib.root()
            || self.revision != Some(lib.revision())
            || &self.filter != filter
            || self.language != Some(lang)
            || self.layout.is_none()
        {
            self.rebuild(lib, &indexes.index(lib), filter, lang, cx)
        } else {
            false
        };
        if resized || refit {
            self.fit_pending = true;
        }
        self.update_fit_area(dock_clearance);
        !self.cards.is_empty()
    }

    fn rebuild(
        &mut self,
        lib: &resona_library::Library,
        index: &cache::Index,
        filter: &TypeFilter,
        lang: Language,
        cx: &App,
    ) -> bool {
        let same_library = self.root == lib.root();
        let filter_changed = &self.filter != filter;
        let previous_count = self.keys.len();
        if filter_changed {
            self.leave();
        }
        self.root = lib.root().to_path_buf();
        self.revision = Some(lib.revision());
        self.filter.clone_from(filter);
        self.language = Some(lang);
        self.populated = index.populated();
        let groups = index.graph_groups(lib, filter).collect::<Vec<_>>();
        let keys = groups.iter().map(|g| g.key.to_owned()).collect::<Vec<_>>();
        let by_key = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (k.as_str(), i))
            .collect::<HashMap<_, _>>();
        let mut edges = vec![];
        self.cards.clear();
        for (i, g) in groups.iter().enumerate() {
            let topic = g.primary.topic;
            let label = topic["customType"]
                .as_str()
                .unwrap_or_else(|| type_label(g.kind, lang == Language::Ru, false));
            let mut links = Vec::with_capacity(g.links.len());
            for k in g.links {
                if let Some(&j) = by_key.get(k.as_str()) {
                    links.push(j);
                    if k.encode_utf16().cmp(g.key.encode_utf16()).is_gt() {
                        edges.push((i, j))
                    }
                }
            }
            self.cards.push(Card {
                id: g.primary.id().into(),
                title: string(&topic["title"]).to_owned().into(),
                label: label.to_owned().into(),
                kind: g.kind.to_owned(),
                links,
                entry: g.primary.entry.id.clone(),
                busy: matches!(
                    g.primary.entry.status.as_str(),
                    "recording" | "processing" | "importing"
                ),
            });
        }
        let placed = self.placement.take().and_then(|placement| {
            self.cards
                .iter()
                .position(|card| card.id == placement.id)
                .map(|index| (index, placement.point))
        });
        let refit = filter_changed
            || !same_library
            || self.layout.is_none()
            || previous_count != keys.len();
        let changed = !same_library
            || self.keys != keys
            || self
                .layout
                .as_ref()
                .is_none_or(|scene| scene.edges != edges);
        if changed {
            self.focus
                .retain(|key, _| by_key.contains_key(key.as_str()));
            for key in &keys {
                self.focus
                    .entry(key.clone())
                    .or_insert_with(|| (cx.focus_handle(), cx.focus_handle()));
            }
            self.cancel();
            self.viewport_focus.get_or_insert_with(|| cx.focus_handle());
            self.edge_focus = (0..edges.len()).map(|_| cx.focus_handle()).collect();
            self.hover_edge = None;
            let mut next = Layout::new(groups.len(), edges, self.options);
            if same_library && let Some(previous) = &self.layout {
                for (key, node) in self.keys.iter().zip(&previous.nodes) {
                    if let Some(&i) = by_key.get(key.as_str()) {
                        next.nodes[i].pos = node.pos;
                        next.nodes[i].pinned = node.pinned;
                    }
                }
            }
            self.keys = keys;
            self.layout = Some(next);
            self.hover = None;
        }
        if let Some((index, point)) = placed
            && let Some(scene) = &mut self.layout
        {
            scene.nodes[index] = Default::default();
            scene.nodes[index].pos = point;
            self.last_fit = None;
            self.fit_pending = false;
        }
        refit && placed.is_none()
    }
    pub fn cancel(&mut self) -> bool {
        let dragging = self.release().is_some();
        let linking = self.link_drag.take().is_some();
        let picked = self.selected.take().is_some();
        self.connecting.take().is_some() || picked || dragging || linking
    }

    pub(super) fn leave(&mut self) {
        self.cancel();
        self.hover = None;
        self.hover_edge = None;
    }

    fn update_fit_area(&mut self, dock_clearance: Pixels) {
        let bottom = self.area.y - f(dock_clearance);
        let toolbar_bottom = f(self.top_inset);
        let tail = if cfg!(feature = "dock-filter") {
            f(px(TOP_FADE_TAIL)).min(((bottom - toolbar_bottom) * 0.1).max(0.))
        } else {
            0.
        };
        let area = FitArea {
            min: Pos::new(0., toolbar_bottom + tail),
            max: Pos::new(self.area.x, bottom),
        };
        // The dock publishes its measured height after prepaint. Correct a
        // recent fit when that measurement arrives and the user hasn't moved it.
        let follow = self.fit_area != area
            && self.last_fit == Some(self.camera)
            && self.drag.is_none()
            && self.connecting.is_none();
        self.fit_area = area;
        if self.fit_pending || follow {
            self.fit();
        }
    }

    fn fit(&mut self) {
        if let Some(scene) = &self.layout {
            self.fit_pending = !self.camera.fit(&scene.nodes, self.fit_area);
            self.last_fit = (!self.fit_pending).then_some(self.camera);
        }
    }
    fn zoom(&mut self, scale: f64) {
        self.zoom_at(scale, self.fit_area.center());
    }

    fn zoom_at(&mut self, scale: f64, anchor: Pos) {
        self.last_fit = None;
        self.fit_pending = false;
        self.camera.zoom(scale, anchor);
    }
    fn local(&self, point: Point<Pixels>) -> Pos {
        let pos = point - self.bounds.get().origin;
        Pos::new(f(pos.x), f(pos.y))
    }
    fn start(&mut self, event: &MouseDownEvent, node: Option<usize>) {
        if self.link_drag.is_some()
            || self
                .drag
                .as_ref()
                .is_some_and(|drag| drag.button != event.button)
        {
            return;
        }
        let _ = self.release();
        let Some(scene) = &self.layout else { return };
        self.selected = None;
        let from = node.map_or(self.camera.origin, |i| scene.nodes[i].pos);
        self.drag = Some(Drag {
            start: event.position,
            from,
            index: node,
            button: event.button,
            on_edge: node.is_none() && self.edge_at(self.local(event.position)).is_some(),
            moved: false,
        })
    }
    fn travel(&mut self, point: Point<Pixels>) -> bool {
        let local = self.local(point);
        if let Some(drag) = &mut self.link_drag {
            drag.tip = Some(local);
            return true;
        }
        let hover = if self.hover.is_none() {
            self.edge_at(local)
        } else {
            None
        };
        std::mem::replace(&mut self.hover_edge, hover) != hover
    }

    fn track_drag(&mut self, event: &MouseMoveEvent) -> bool {
        let Some(drag) = &self.drag else { return false };
        match event.pressed_button {
            Some(button) if button == drag.button => self.move_drag(event.position),
            None => self.release().is_some(),
            _ => false,
        }
    }

    fn move_drag(&mut self, point: Point<Pixels>) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        let delta = point - drag.start;
        let (dx, dy) = (f(delta.x), f(delta.y));
        if !drag.moved && dx.abs() + dy.abs() < 5. {
            return false;
        }
        drag.moved = true;
        if drag.on_edge {
            return false;
        }
        self.last_fit = None;
        self.fit_pending = false;
        if let Some(i) = drag.index {
            if let Some(scene) = self.layout.as_mut() {
                scene.nodes[i].pos = Pos::new(
                    drag.from.x + dx / self.camera.scale,
                    drag.from.y + dy / self.camera.scale,
                );
                scene.nodes[i].pinned = true;
                if self.options.physics {
                    scene.alpha = scene.alpha.max(0.15)
                }
            }
        } else {
            self.camera.origin = Pos::new(drag.from.x + dx, drag.from.y + dy)
        }
        true
    }
    fn finish_drag(&mut self, event: &MouseUpEvent, over_node: Option<usize>) -> Option<Drag> {
        let drag = self.drag.as_ref()?;
        if drag.button != event.button || over_node.is_some_and(|i| drag.index != Some(i)) {
            return None;
        }
        // A release can be the first event beyond the movement threshold.
        self.move_drag(event.position);
        self.release()
    }

    fn release(&mut self) -> Option<Drag> {
        let drag = self.drag.take()?;
        if self.options.physics
            && let Some(i) = drag.index
            && let Some(scene) = self.layout.as_mut()
            && let Some(node) = scene.nodes.get_mut(i)
        {
            node.pinned = false
        }
        Some(drag)
    }
    fn hit(&self, pos: Pos) -> Option<usize> {
        let scale = self.camera.scale;
        self.layout.as_ref()?.nodes.iter().rposition(|node| {
            let p = self.camera.screen(node.pos);
            (p.x - pos.x).abs() <= 78. * scale && (p.y - pos.y).abs() <= 36. * scale
        })
    }

    fn drop_target(&self, point: Pos) -> DropTarget {
        let size = self.bounds.get().size;
        if point.x < 0.
            || point.y < f(self.top_inset)
            || point.x >= f(size.width)
            || point.y >= f(size.height)
        {
            DropTarget::Blocked
        } else if let Some(card) = self.hit(point) {
            DropTarget::Card(card)
        } else if self.edge_at(point).is_some() {
            DropTarget::Blocked
        } else {
            DropTarget::Space
        }
    }

    fn world(&self, point: Pos) -> Pos {
        Pos::new(
            (point.x - self.camera.origin.x) / self.camera.scale,
            (point.y - self.camera.origin.y) / self.camera.scale,
        )
    }
}

impl Resona {
    fn begin_graph_link(
        &mut self,
        index: usize,
        position: Option<Point<Pixels>>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let g = &self.objects.graph;
        if self.objects.dialog.is_some()
            || self.archive.busy()
            || !self.profile.library.is_writable()
            || g.cards[index].busy
            || self.is_analyzing(&g.cards[index].entry)
        {
            return;
        }
        let g = &mut self.objects.graph;
        g.cancel();
        g.connecting = Some(index);
        if let Some(position) = position {
            g.link_drag = Some(LinkDrag {
                start: g.local(position),
                tip: None,
            });
            if let Some(focus) = &g.viewport_focus {
                focus.focus(win, cx);
            }
        }
        cx.notify();
    }

    fn graph_activate(&mut self, index: usize, cx: &mut Context<Self>) {
        let graph = &self.objects.graph;
        if let Some(first) = graph.connecting {
            if first == index {
                return;
            }
            if graph.cards[first].links.contains(&index) {
                self.objects.graph.cancel();
                self.notify_user(
                    self.lang
                        .t("Объекты уже связаны", "Objects are already linked"),
                    cx,
                );
            } else {
                let busy = self.analysis_ids().map(str::to_owned).collect();
                if self.archive.busy()
                    || graph.revision != Some(self.profile.library.revision())
                    || self
                        .profile
                        .library
                        .connect_objects_checked(&graph.keys[first], &graph.keys[index], &busy)
                        .is_err()
                {
                    self.notify_user(
                        self.lang.t(
                            "Сейчас нельзя добавить связь к этому объекту",
                            "A link cannot be added to this object right now",
                        ),
                        cx,
                    );
                } else {
                    self.objects.graph.cancel();
                    self.notify_user(self.lang.t("Связь добавлена", "Link added"), cx);
                }
            }
        } else {
            let key = graph.keys[index].clone();
            self.inspect_primary(&key, cx);
        }
        cx.notify();
    }
    fn graph_release(
        &mut self,
        e: &MouseUpEvent,
        over_viewport: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let g = &mut self.objects.graph;
        if g.link_drag.is_some() && e.button != MouseButton::Left {
            return;
        }
        if let Some(drag) = g.link_drag.take() {
            let point = g.local(e.position);
            let target = if over_viewport {
                g.drop_target(point)
            } else {
                DropTarget::Blocked
            };
            match target {
                DropTarget::Card(index) if Some(index) != g.connecting => {
                    self.graph_activate(index, cx)
                }
                DropTarget::Card(_) => {}
                DropTarget::Space if !drag.moved(point) => {}
                DropTarget::Space => {
                    let source = g.connecting.map(|i| g.cards[i].id.clone());
                    let can_create = g.revision == Some(self.profile.library.revision())
                        && self.objects.dialog.is_none()
                        && self.profile.library.is_writable()
                        && !self.archive.busy();
                    let placement = Placement {
                        id: uuid::Uuid::new_v4().to_string(),
                        point: g.world(point),
                    };
                    g.cancel();
                    if let Some(source) = source.filter(|_| can_create) {
                        self.new_graph_object(placement, source, win, cx);
                    }
                }
                DropTarget::Blocked => {
                    g.cancel();
                }
            }
            cx.notify();
        } else if let Some(drag) = g.finish_drag(e, None) {
            if drag.index.is_none()
                && !drag.moved
                && e.button == MouseButton::Left
                && over_viewport
                && let Some(edge) = g.edge_at(g.local(e.position))
            {
                g.select_edge(edge);
            }
            cx.notify();
        }
    }
    pub(crate) fn graph_choice_index(&self, menu: Picker) -> usize {
        let opts = self.objects.graph.options;
        let (choices, current) = match menu {
            Picker::Distance => ([190., 230., 330.], opts.distance),
            Picker::Repulsion => ([200., 650., 1800.], opts.repulsion),
            _ => return 1,
        };
        choices.iter().position(|v| *v == current).unwrap_or(1)
    }
    pub(crate) fn set_graph_choice(&mut self, menu: Picker, value: &str, cx: &mut Context<Self>) {
        if !matches!(self.objects.dialog, Some(Dialog::Graph)) {
            return;
        }
        let options = &mut self.objects.graph.options;
        match (menu, value) {
            (Picker::Distance, "190" | "230" | "330") => options.distance = value.parse().unwrap(),
            (Picker::Repulsion, "200" | "650" | "1800") => {
                options.repulsion = value.parse().unwrap()
            }
            _ => return,
        }
        self.objects.graph.layout = None;
        self.save_graph_options(cx);
    }

    pub(super) fn graph_panel(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let l = self.lang;
        let o = self.objects.graph.options;
        let title = l.t("Вид графа", "Graph appearance");
        let row = |label: &'static str| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .w_full()
                .h(px(32.))
                .gap(px(16.))
                .child(label)
        };
        let mut rows = div().flex().flex_col().gap(px(8.));
        for (menu, label) in [
            (Picker::Distance, l.t("Длина связей", "Link distance")),
            (Picker::Repulsion, l.t("Отталкивание", "Repulsion")),
        ] {
            rows = rows.child(row(label).child(self.picker(menu, label, cx)));
        }
        for (id, label, on) in [
            ("physics", l.t("Физика связей", "Live physics"), o.physics),
            ("labels", l.t("Типы объектов", "Object types"), o.labels),
            ("grid", l.t("Сетка", "Grid"), o.grid),
        ] {
            rows = rows.child(
                row(label).child(self.switch_control(id, label, on).h(px(32.)).on_click(
                    cx.listener(move |app, _, _, cx| {
                        let graph = &mut app.objects.graph;
                        match id {
                            "physics" => graph.options.physics = !on,
                            "labels" => graph.options.labels = !on,
                            _ => {
                                graph.options.grid = !on;
                                graph.grid_fade = None;
                            }
                        }
                        app.save_graph_options(cx)
                    }),
                )),
            );
        }
        div()
            .id("graph-appearance")
            .role(Role::Dialog)
            .aria_label(title)
            .w(px(292.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(16.))
            .bg(p.card)
            .p(px(16.))
            .text_size(px(13.))
            .line_height(px(20.))
            .shadow(p.floating_shadow())
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(self.appearance.observe("graph-options", rows))
    }
    fn save_graph_options(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.objects.graph.options.save(self.profile.path()) {
            self.error = Some(error.to_string())
        }
        cx.notify();
    }
    pub(super) fn graph_view(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let g = &self.objects.graph;
        let Some(scene) = &g.layout else { return div() };
        let scale = g.camera.scale as f32;
        let points = scene
            .nodes
            .iter()
            .map(|n| g.camera.screen(n.pos))
            .collect::<Vec<_>>();
        let edges = scene
            .edges
            .iter()
            .map(|&(i, j)| {
                let selected = g.selected == Some((i, j)) || g.hover_edge == Some((i, j));
                (
                    points[i],
                    points[j],
                    if selected {
                        2
                    } else if g.hover == Some(i) || g.hover == Some(j) {
                        1
                    } else {
                        0
                    },
                )
            })
            .collect::<Vec<_>>();
        #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
        let stripes = g.stripe_phase;
        let target = g.target();
        let existing = g.existing_link();
        let preview = g.preview(&points);
        let bounds = g.bounds.clone();
        let animate = !g.cards.is_empty()
            && g.options.physics
            && scene.alpha >= 0.001
            && g.connecting.is_none()
            && self.objects.dialog.is_none();
        let this = cx.weak_entity();
        let drag_view = this.clone();
        let background = canvas(
            move |area, _, _| bounds.set(area),
            move |area, _, win, _| {
                // Track a press even when the pointer leaves the viewport or passes
                // over an overlay. A round trip still counts as a drag.
                win.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture()
                        && let Some(view) = drag_view.upgrade()
                        && view.read(cx).objects.graph.drag.is_some()
                    {
                        view.update(cx, |app, cx| {
                            if app.objects.graph.track_drag(event) {
                                cx.notify();
                            }
                        });
                    }
                });
                #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
                if stripes.is_some() {
                    return;
                }
                if animate {
                    win.on_next_frame(move |_, cx| {
                        let _ = this.update(cx, |app, cx| {
                            let g = &mut app.objects.graph;
                            if g.options.physics
                                && g.connecting.is_none()
                                && app.objects.dialog.is_none()
                                && let Some(scene) = &mut g.layout
                            {
                                scene.tick(g.options);
                                cx.notify();
                            }
                        });
                    });
                }
                for highlight in 0..=2 {
                    let mut path = PathBuilder::stroke(px(if highlight == 2 {
                        3.
                    } else if highlight == 1 {
                        2.
                    } else {
                        1.25
                    }));
                    for &(a, b, _) in edges.iter().filter(|(_, _, active)| *active == highlight) {
                        path.move_to(area.origin + pxpos(a));
                        path.line_to(area.origin + pxpos(b));
                    }
                    if let Ok(path) = path.build() {
                        win.paint_path(
                            path,
                            if highlight > 0 {
                                p.accent
                            } else {
                                p.muted.opacity(0.55)
                            },
                        )
                    }
                }
                if let Some(preview) = preview {
                    let path = preview.path(area.origin, existing);
                    if let Ok(path) = path.build() {
                        win.paint_path(path, p.accent);
                    }
                    let tip =
                        Bounds::centered_at(area.origin + pxpos(preview.end), size(px(8.), px(8.)));
                    win.paint_quad(fill(tip, p.accent).corner_radii(px(4.)));
                }
            },
        )
        .absolute()
        .inset_0();
        let mut viewport = div()
            .id("object-graph")
            .track_focus(g.viewport_focus.as_ref().expect("graph initialized"))
            .absolute()
            .inset_0()
            .overflow_hidden()
            .tab_index(0)
            .cursor_grab()
            .when(g.drag.as_ref().is_some_and(|drag| drag.moved), |d| {
                d.cursor_grabbing()
            })
            .aria_label(l.t(
                "Холст графа. Перетащите карточку или холст. Плюс создаёт связь.",
                "Graph canvas. Drag a card or the canvas. Plus creates a link.",
            ))
            .focus_visible(|s| s.bg(p.accent.opacity(0.04)))
            .child(background)
            .on_scroll(cx.listener(|app, e: &ScrollEvent, _, cx| {
                let g = &mut app.objects.graph;
                let delta = e.delta.pixel_delta(px(16.));
                let amount = f(if delta.y == px(0.) { delta.x } else { delta.y });
                let factor = if e.modifiers.control { 0.008 } else { 0.002 };
                g.zoom_at(
                    g.camera.scale * (amount * factor).exp(),
                    g.local(e.position),
                );
                cx.stop_propagation();
                cx.notify();
            }))
            .on_pinch(cx.listener(|app, e: &PinchEvent, _, cx| {
                let g = &mut app.objects.graph;
                g.zoom_at(
                    g.camera.scale * (1. + f64::from(e.delta)),
                    g.local(e.position),
                );
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|app, e: &MouseMoveEvent, _, cx| {
                let g = &mut app.objects.graph;
                let changed = if g.drag.is_some() {
                    false
                } else if g.link_drag.is_some() && e.pressed_button.is_none() {
                    g.cancel()
                } else {
                    g.travel(e.position)
                };
                if changed {
                    cx.notify()
                }
            }))
            .on_hover(cx.listener(|app, hovered, _, cx| {
                let g = &mut app.objects.graph;
                if !hovered
                    && let Some(drag) = &mut g.link_drag
                    && drag.tip.take().is_some()
                {
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|app, e: &KeyDownEvent, win, cx| {
                if matches!(e.keystroke.key.as_str(), "delete" | "backspace")
                    && app.objects.graph.selected.is_some()
                {
                    app.delete_graph_link(cx);
                    cx.stop_propagation();
                    return;
                }
                let g = &mut app.objects.graph;
                if e.keystroke.key == "escape" && g.cancel() {
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if !g
                    .viewport_focus
                    .as_ref()
                    .is_some_and(|handle| handle.is_focused(win))
                {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "left" => g.camera.origin.x += 40.,
                    "right" => g.camera.origin.x -= 40.,
                    "up" => g.camera.origin.y += 40.,
                    "down" => g.camera.origin.y -= 40.,
                    "+" | "=" => g.zoom(g.camera.scale * 1.25),
                    "-" => g.zoom(g.camera.scale / 1.25),
                    "0" => g.fit(),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify()
            }));
        for button in [MouseButton::Left, MouseButton::Middle] {
            viewport = viewport
                .on_mouse_down(
                    button,
                    cx.listener(|app, e: &MouseDownEvent, win, cx| {
                        let g = &mut app.objects.graph;
                        if let Some(focus) = &g.viewport_focus {
                            focus.focus(win, cx);
                        }
                        g.start(e, None);
                        cx.notify()
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(|app, e: &MouseUpEvent, win, cx| {
                        app.graph_release(e, true, win, cx)
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|app, e: &MouseUpEvent, win, cx| {
                        app.graph_release(e, false, win, cx)
                    }),
                );
        }
        for (index, &(i, j)) in scene.edges.iter().enumerate() {
            let Some((a, b)) = links::clip_edge(points[i], points[j], f(g.top_inset)) else {
                continue;
            };
            let label = format!("{} ↔ {}", g.cards[i].title, g.cards[j].title);
            let edge = (i, j);
            // The canvas handles the 16 px hit stroke. Its keyboard control
            // lives on the segment midpoint and has the same accessible name.
            viewport = viewport.child(
                div()
                    .id(("graph-edge", index))
                    .role(Role::Button)
                    .track_focus(&g.edge_focus[index])
                    .tab_index(0)
                    .aria_label(label)
                    .aria_toggled((g.selected == Some(edge)).into())
                    .absolute()
                    .left(px(((a.x + b.x) * 0.5 - 6.) as f32))
                    .top(px(((a.y + b.y) * 0.5 - 6.) as f32))
                    .size(px(12.))
                    .rounded_full()
                    .cursor_pointer()
                    .focus_visible(|s| s.bg(p.accent))
                    .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                        if !matches!(e, ClickEvent::Mouse(_)) {
                            app.objects.graph.select_edge(edge);
                            cx.notify();
                        }
                    }))
                    .on_key_down(cx.listener(move |app, key: &KeyDownEvent, _, cx| {
                        if matches!(key.keystroke.key.as_str(), "enter" | "space") {
                            app.objects.graph.select_edge(edge);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    })),
            );
        }
        // Cards cover the grid and any incident line ends.
        let dark = p.ink.l > 0.5;
        let idle: Hsla = if p.glass {
            p.graph_fill()
        } else if dark {
            rgb(0x303138).into()
        } else {
            white()
        };
        let highlighted: Hsla = if p.glass {
            p.graph_hover()
        } else if dark {
            rgb(0x3b3d46).into()
        } else {
            white()
        };
        let surface = |tint: Hsla| {
            if p.glass {
                crate::style::backdrop(14., tint)
            } else {
                Background::from(tint)
            }
        };
        let analyzing: std::collections::HashSet<_> = self.analysis_ids().collect();
        let paint_top = if cfg!(feature = "dock-filter") {
            px(TOP_OVERLAP)
        } else {
            g.top_inset
        };
        for (i, group) in g.cards.iter().enumerate() {
            let pos = points[i];
            let name = group.title.clone();
            let label = group.label.clone();
            let active = g.connecting == Some(i);
            let disabled = group.busy
                || analyzing.contains(group.entry.as_str())
                || !self.profile.library.is_writable()
                || self.archive.busy();
            let candidate = target == Some(i);
            let linked = g.hover.is_some_and(|j| g.cards[j].links.contains(&i));
            let handle = l.t("Связать", "Link");
            let handle_pos = preview.filter(|_| active).map_or_else(
                || Pos::new(pos.x + 78. * f64::from(scale), pos.y),
                |arc| arc.start,
            );
            let node_bottom = pos.y + 36. * f64::from(scale);
            let link_bottom = handle_pos.y + 11. * f64::from(scale);
            let node_visible = node_bottom > f(paint_top);
            let link_visible = link_bottom > f(paint_top);
            if !node_visible && !link_visible {
                continue;
            }
            let (node_focus, link_focus) = &g.focus[&g.keys[i]];
            let mut card = div()
                .id(("graph-card", i))
                .absolute()
                .left(px(pos.x as f32 - CARD_WIDTH * 0.5 * scale))
                .top(px(pos.y as f32 - CARD_HEIGHT * 0.5 * scale))
                .w(px(CARD_WIDTH * scale))
                .h(px(CARD_HEIGHT * scale))
                .on_hover(cx.listener(move |app, on: &bool, _, cx| {
                    if *on {
                        app.objects.graph.hover = Some(i)
                    } else if app.objects.graph.hover == Some(i) {
                        app.objects.graph.hover = None
                    }
                    cx.notify();
                }));
            for button in [MouseButton::Left, MouseButton::Middle] {
                card = card.on_mouse_down(
                    button,
                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                        app.objects.graph.start(e, Some(i));
                        cx.stop_propagation();
                    }),
                );
            }
            let node = p
                .control(("graph-node", i), format!("{name} · {label}"))
                .track_focus(node_focus)
                .tab_stop(node_bottom > f(g.top_inset))
                .size_full()
                .flex_col()
                .items_start()
                .gap(px(4. * scale))
                .pl(px(10. * scale))
                .pr(px(8. * scale))
                .rounded(px(12. * scale))
                .border(crate::style::EDGE_WIDTH)
                .border_color(if linked || candidate || active {
                    p.accent
                } else if p.glass {
                    if dark {
                        white().opacity(0.18)
                    } else {
                        black().opacity(0.14)
                    }
                } else {
                    p.ink.opacity(0.15)
                })
                .bg(surface(if active && !p.glass {
                    p.selected
                } else if active || linked {
                    highlighted
                } else {
                    idle
                }))
                .shadow_sm()
                .when(!candidate, |d| {
                    d.hover(|style| style.bg(surface(highlighted)).border_color(p.accent))
                        .focus_visible(|style| {
                            style.bg(surface(highlighted)).border_color(p.accent)
                        })
                })
                .when(candidate, |d| {
                    d.bg(surface(if existing && p.glass {
                        highlighted
                    } else if existing {
                        idle
                    } else {
                        idle.blend(p.accent.opacity(if p.glass { 0.25 } else { 0.18 }))
                    }))
                    .shadow(vec![
                        BoxShadow::new(
                            px(0.),
                            px(0.),
                            if existing {
                                p.accent
                            } else {
                                p.accent.opacity(0.25)
                            },
                        )
                        .spread_radius(px(if existing { 3. } else { 4. })),
                    ])
                })
                .when(g.options.labels, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6. * scale))
                            .text_color(p.muted)
                            .text_size(px(12. * scale))
                            .line_height(px(16. * scale))
                            .child(self.type_symbol(&group.kind, 14. * scale))
                            .child(label),
                    )
                })
                .child(
                    div()
                        .max_w_full()
                        .max_h(px(40. * scale))
                        .overflow_hidden()
                        .text_size(px(12. * scale))
                        .line_height(px(20. * scale))
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.clone()),
                )
                // GPUI can emit Click before the viewport's bubbling MouseUp.
                // Finish the matching press here, where the node is still hit-tested.
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseUpEvent, _, cx| {
                        if let Some(drag) = app.objects.graph.finish_drag(e, Some(i)) {
                            if !drag.moved {
                                app.graph_activate(i, cx);
                            }
                            cx.notify();
                        }
                    }),
                )
                .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                    if !matches!(e, ClickEvent::Mouse(_)) {
                        app.graph_activate(i, cx)
                    }
                }))
                .on_key_down(cx.listener(move |app, e: &KeyDownEvent, _, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        app.graph_activate(i, cx)
                    }
                }));
            let link = p
                .control(("graph-link", i), format!("{handle}: {name}"))
                .track_focus(link_focus)
                .tab_stop(!disabled && link_bottom > f(g.top_inset))
                .aria_toggled(active.into())
                .absolute()
                .left(px((handle_pos.x - pos.x) as f32 + 67. * scale))
                .top(px((handle_pos.y - pos.y) as f32 + 25. * scale))
                .rounded_full()
                .size(px(LINK_HANDLE_SIZE * scale))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(transparent_black())
                .bg(p.accent)
                .focus_visible(|s| s.opacity(1.).border_color(p.ink))
                .when(disabled, |d| d.tab_stop(false).cursor_default())
                .when(g.hover != Some(i) && !active, |d| {
                    d.opacity(0.).hover(|s| s.opacity(1.))
                })
                .child(icon(include_bytes!("../../art/Plus.svg"), 14. * scale).text_color(p.bg))
                .on_click(cx.listener(move |app, e: &ClickEvent, win, cx| {
                    if !matches!(e, ClickEvent::Mouse(_)) {
                        app.begin_graph_link(i, None, win, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseDownEvent, win, cx| {
                        app.begin_graph_link(i, Some(e.position), win, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_key_down(cx.listener(move |app, e: &KeyDownEvent, win, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        app.begin_graph_link(i, None, win, cx);
                        cx.stop_propagation();
                    }
                }));
            viewport = viewport.child(
                card.children(node_visible.then_some(node))
                    .children(link_visible.then_some(link)),
            );
        }
        let view = div()
            .absolute()
            .inset_0()
            .top(px(-TOP_OVERLAP))
            .overflow_hidden();
        #[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
        let view = view.when_some(stripes, |d, phase| {
            d.child(
                canvas(
                    |_, _, _| (),
                    move |area, _, win, _| pixels::paint_stripes(area, phase, win),
                )
                .absolute()
                .inset_0(),
            )
        });
        let clipped = ViewportClip {
            content: viewport.into_any_element(),
            hit_top: g.top_inset,
            paint_top,
            #[cfg(feature = "dock-filter")]
            fade_end: px(g.fit_area.min.y as f32),
        };
        view.child(clipped)
            .when(g.connecting.is_some() || g.selected.is_some(), |d| {
                d.child(
                    self.appearance.observe(
                        "graph-status",
                        div()
                            .absolute()
                            .top(g.top_inset + px(10.))
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .flex()
                                    .occlude()
                                    .items_center()
                                    .rounded(px(12.))
                                    .id("graph-link-status")
                                    .map(|d| {
                                        crate::motion::popup(
                                            d,
                                            "graph-link-status-motion",
                                            0.5,
                                            0.,
                                            0.05,
                                        )
                                    })
                                    .role(Role::Status)
                                    .aria_label(g.link_status(l))
                                    .bg(p.graph_surface())
                                    .shadow(p.floating_shadow())
                                    .py(px(6.))
                                    .pr(px(8.))
                                    .pl(px(12.))
                                    .gap(px(8.))
                                    .child(g.link_status(l))
                                    .child(
                                        p.button("cancel-link", l.t("Отмена", "Cancel"))
                                            .size(px(32.))
                                            .child(
                                                icon(include_bytes!("../../art/X.svg"), 14.)
                                                    .text_color(p.muted),
                                            )
                                            .on_click(cx.listener(|app, _, _, cx| {
                                                app.objects.graph.cancel();
                                                cx.notify()
                                            })),
                                    ),
                            ),
                    ),
                )
            })
    }
    pub(crate) fn graph_active(&self) -> bool {
        self.page == crate::Page::Objects && self.current.is_none() && self.objects.graph_mode
    }

    pub(crate) fn graph_actions(&self, cx: &Context<Self>) -> Option<Div> {
        if !self.graph_active() || self.objects.graph.cards.is_empty() {
            return None;
        }
        let p = self.palette;
        let l = self.lang;
        let scale = self.objects.graph.camera.scale;
        let mut tools = div()
            .flex_none()
            .w(px(crate::dock::GRAPH_TOOLS_WIDTH))
            .h(px(44.))
            .items_center()
            .shadow(p.dock_shadow())
            .occlude()
            .flex()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(22.))
            .bg(p.graph_surface());
        for (i, (label, image)) in [
            (
                l.t("Уменьшить", "Zoom out"),
                Some(include_bytes!("../../art/Minus.svg").as_slice()),
            ),
            (l.t("Исходный размер", "Actual size"), None),
            (
                l.t("Увеличить", "Zoom in"),
                Some(include_bytes!("../../art/Plus.svg").as_slice()),
            ),
            (l.t("Показать весь граф", "Fit graph"), Some(icons::FIT)),
            (l.t("Вид графа", "Graph appearance"), Some(icons::OPTIONS)),
        ]
        .into_iter()
        .enumerate()
        {
            let disabled = (i == 0 && scale <= 0.02) || (i == 2 && scale >= 3.);
            let button = p
                .control(("graph-tool", i), label)
                .size(px(36.))
                .flex_none()
                .tooltip(crate::appearance::hint(label, p))
                .rounded(px(18.))
                .text_size(px(if image.is_none() && scale >= 0.995 {
                    11.
                } else {
                    12.
                }))
                .whitespace_nowrap()
                .text_color(p.muted)
                .when(disabled, |d| {
                    d.opacity(0.5).tab_stop(false).cursor_default()
                })
                .when(!disabled, |d| {
                    d.hover(move |s| s.bg(p.graph_hover()).text_color(p.ink))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let g = &mut app.objects.graph;
                            match i {
                                0 => g.zoom(g.camera.scale / 1.25),
                                1 => g.zoom(1.),
                                2 => g.zoom(g.camera.scale * 1.25),
                                3 => g.fit(),
                                _ => app.objects.dialog = Some(Dialog::Graph),
                            }
                            cx.notify()
                        }))
                });
            let button = if i == 4 {
                button
                    .aria_expanded(self.objects.graph_options_open())
                    .when_some(self.objects.graph.options_focus.as_ref(), |d, focus| {
                        d.track_focus(focus)
                    })
            } else {
                button
            };
            tools = tools.child(if let Some(bytes) = image {
                button.child(icon(bytes, if i == 4 { 15. } else { 14. }))
            } else if scale < 0.01 {
                button.child("<1%")
            } else {
                button.child(format!("{:.0}%", scale * 100.))
            });
        }
        let anchor = self.objects.graph.options_anchor.clone();
        #[cfg(test)]
        let record = self.appearance.bounds_recorder("graph-actions");
        let tools = tools.on_children_prepainted(move |buttons, _, _| {
            #[cfg(test)]
            record(&buttons);
            if let Some(last) = buttons.last() {
                anchor.set(*last);
            }
        });
        // The action host shares horizontal compression with the search bar.
        // Keep the five hit targets at their full size inside it.
        Some(
            div()
                .child(
                    div()
                        .id("graph-tools")
                        .role(Role::Toolbar)
                        .aria_label(l.t("Управление графом", "Graph controls"))
                        .flex()
                        .min_w_0()
                        .w(px(crate::dock::GRAPH_TOOLS_WIDTH))
                        .child(tools),
                )
                .flex()
                .min_w_0()
                .w(px(crate::dock::GRAPH_TOOLS_WIDTH)),
        )
    }
}
