//! Physical units and force order mirror ui/graph-layout.ts. A single flat
//! quadtree buffer is reused for repulsion and both collision passes.
use super::graph::{CARD_HEIGHT, CARD_WIDTH, LINK_HANDLE_SIZE, Options};
use std::f64::consts::PI;

#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub(super) struct Pos {
    pub x: f64,
    pub y: f64,
}
impl Pos {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}
#[derive(Default, Clone)]
pub(super) struct Node {
    pub pos: Pos,
    velocity: Pos,
    pub pinned: bool,
}
impl Node {
    fn predicted(&self) -> Pos {
        Pos::new(self.pos.x + self.velocity.x, self.pos.y + self.velocity.y)
    }
}
#[derive(Clone)]
struct Cell {
    origin: Pos,
    size: f64,
    center: Pos,
    mass: f64,
    leaf: Option<usize>,
    children: [usize; 4],
}
const NONE: usize = usize::MAX;
impl Cell {
    fn new(origin: Pos, size: f64) -> Self {
        Self {
            origin,
            size,
            center: Pos::default(),
            mass: 0.,
            leaf: None,
            children: [NONE; 4],
        }
    }
}
#[derive(Default)]
struct Tree(Vec<Cell>);
impl Tree {
    fn build(&mut self, points: &[Pos], strength: f64) {
        self.0.clear();
        let mut min = Pos::new(f64::INFINITY, f64::INFINITY);
        let mut max = Pos::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in points {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        let origin = Pos::new(min.x.floor(), min.y.floor());
        let mut side = 1.;
        while origin.x + side <= max.x || origin.y + side <= max.y {
            side *= 2.
        }
        self.0.push(Cell::new(origin, side));
        for (i, p) in points.iter().enumerate() {
            let mut cursor = 0;
            loop {
                let cell = &self.0[cursor];
                let half = cell.size * 0.5;
                if cell.children == [NONE; 4] {
                    let Some(old) = cell.leaf else {
                        self.0[cursor].leaf = Some(i);
                        break;
                    };
                    if half < 1e-8 {
                        break;
                    }
                    self.0[cursor].leaf = None;
                    let old_cell = self.child(cursor, points[old]);
                    self.0[old_cell].leaf = Some(old);
                }
                cursor = self.child(cursor, *p);
            }
        }
        for i in (0..self.0.len()).rev() {
            if let Some(leaf) = self.0[i].leaf {
                self.0[i].center = points[leaf];
                self.0[i].mass = strength;
            } else {
                let mut center = Pos::default();
                let mut mass = 0.;
                for child in self.0[i].children.into_iter().filter(|&j| j != NONE) {
                    let c = &self.0[child];
                    center.x += c.mass * c.center.x;
                    center.y += c.mass * c.center.y;
                    mass += c.mass;
                }
                self.0[i].center = Pos::new(center.x / mass, center.y / mass);
                self.0[i].mass = mass;
            }
        }
    }
    fn child(&mut self, index: usize, pos: Pos) -> usize {
        let cell = &self.0[index];
        let half = cell.size * 0.5;
        let mut origin = cell.origin;
        let right = pos.x >= origin.x + half;
        let bottom = pos.y >= origin.y + half;
        let quadrant = usize::from(right) + 2 * usize::from(bottom);
        let child = cell.children[quadrant];
        if child != NONE {
            return child;
        }
        if right {
            origin.x += half
        }
        if bottom {
            origin.y += half
        }
        let child = self.0.len();
        self.0[index].children[quadrant] = child;
        self.0.push(Cell::new(origin, half));
        child
    }
    fn visit(&self, index: usize, apply: &mut impl FnMut(&Cell) -> bool) {
        let cell = &self.0[index];
        if !apply(cell) {
            for child in cell.children.into_iter().filter(|&j| j != NONE) {
                self.visit(child, apply)
            }
        }
    }
}
pub(super) struct Layout {
    pub nodes: Vec<Node>,
    pub edges: Vec<(usize, usize)>,
    pub alpha: f64,
    degree: Vec<f64>,
    points: Vec<Pos>,
    tree: Tree,
    rng: u32,
}
fn jitter(random: &mut u32, v: f64) -> f64 {
    if v != 0. {
        return v;
    }
    *random = random.wrapping_mul(1664525).wrapping_add(1013904223);
    (f64::from(*random) / 4294967296. - 0.5) * 1e-6
}

impl Layout {
    pub fn new(n: usize, edges: Vec<(usize, usize)>, options: Options) -> Self {
        let mut degree = vec![0.; n];
        for &(i, j) in &edges {
            degree[i] += 1.;
            degree[j] += 1.
        }
        let nodes = (0..n)
            .map(|i| {
                let angle = i as f64 * PI * (3. - 5f64.sqrt());
                let radius = 110. * (i as f64).sqrt();
                Node {
                    pos: Pos::new(angle.cos() * radius, angle.sin() * radius),
                    ..Default::default()
                }
            })
            .collect();
        let mut layout = Self {
            nodes,
            edges,
            alpha: 1.,
            degree,
            points: vec![Pos::default(); n],
            tree: Tree::default(),
            rng: 1,
        };
        if n > 1 {
            let steps = ((12000. / n as f64).round() as usize).clamp(50, 180);
            for _ in 0..steps {
                layout.tick(options)
            }
        } else {
            layout.alpha = 0.
        }
        layout
    }
    pub fn tick(&mut self, options: Options) {
        let target = if self.nodes.iter().any(|n| n.pinned) {
            0.15
        } else {
            0.
        };
        self.alpha += (target - self.alpha) * (1. - 0.001f64.powf(1. / 300.));
        let alpha = self.alpha;
        let nodes = &mut self.nodes;
        let random = &mut self.rng;
        for &(i, j) in &self.edges {
            let a = &nodes[i];
            let b = &nodes[j];
            let x = jitter(random, b.pos.x + b.velocity.x - a.pos.x - a.velocity.x);
            let y = jitter(random, b.pos.y + b.velocity.y - a.pos.y - a.velocity.y);
            let d = (x * x + y * y).sqrt();
            let strength = (d - options.distance) / d * alpha * 0.25;
            let share = self.degree[i] / (self.degree[i] + self.degree[j]);
            nodes[j].velocity.x -= x * strength * share;
            nodes[j].velocity.y -= y * strength * share;
            nodes[i].velocity.x += x * strength * (1. - share);
            nodes[i].velocity.y += y * strength * (1. - share);
        }
        for (point, node) in self.points.iter_mut().zip(nodes.iter()) {
            *point = node.pos
        }
        self.tree.build(&self.points, options.repulsion);
        for (index, n) in nodes.iter_mut().enumerate() {
            self.tree.visit(0, &mut |cell| {
                if cell.leaf == Some(index) {
                    return true;
                }
                let dx = cell.center.x - n.pos.x;
                let dy = cell.center.y - n.pos.y;
                let l = dx * dx + dy * dy;
                let approximate = cell.size * cell.size / 0.81 < l;
                if !approximate && cell.leaf.is_none() {
                    return false;
                }
                let x = jitter(random, dx);
                let y = jitter(random, dy);
                let mut d = x * x + y * y;
                if d < 1. {
                    d = d.sqrt()
                }
                if approximate {
                    n.velocity.x -= x * cell.mass * alpha / d;
                    n.velocity.y -= y * cell.mass * alpha / d;
                } else {
                    let f = cell.mass * alpha / d;
                    n.velocity.x -= x * f;
                    n.velocity.y -= y * f;
                }
                true
            })
        }
        const DIAMETER: f64 = 188.;
        for _ in 0..2 {
            for (p, n) in self.points.iter_mut().zip(nodes.iter()) {
                *p = n.predicted()
            }
            self.tree.build(&self.points, 1.);
            for i in 0..nodes.len() {
                let pos = nodes[i].predicted();
                self.tree.visit(0, &mut |cell| {
                    let Some(j) = cell.leaf else {
                        return cell.origin.x > pos.x + DIAMETER
                            || cell.origin.x + cell.size < pos.x - DIAMETER
                            || cell.origin.y > pos.y + DIAMETER
                            || cell.origin.y + cell.size < pos.y - DIAMETER;
                    };
                    if i >= j {
                        return true;
                    }
                    let other = &nodes[j];
                    let x = pos.x - other.pos.x - other.velocity.x;
                    let y = pos.y - other.pos.y - other.velocity.y;
                    if x * x + y * y < DIAMETER * DIAMETER {
                        let x = jitter(random, x);
                        let y = jitter(random, y);
                        let d = (x * x + y * y).sqrt();
                        let strength = (DIAMETER - d) / d * 0.5;
                        nodes[i].velocity.x += x * strength;
                        nodes[i].velocity.y += y * strength;
                        nodes[j].velocity.x -= x * strength;
                        nodes[j].velocity.y -= y * strength;
                    }
                    true
                })
            }
        }
        for node in nodes {
            if node.pinned {
                node.velocity = Pos::default();
                continue;
            }
            node.velocity.x = (node.velocity.x - node.pos.x * 0.025 * alpha) * 0.65;
            node.velocity.y = (node.velocity.y - node.pos.y * 0.025 * alpha) * 0.65;
            node.pos = node.predicted();
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) struct FitArea {
    pub min: Pos,
    pub max: Pos,
}

impl FitArea {
    pub fn center(self) -> Pos {
        Pos::new(
            (self.min.x + self.max.x) * 0.5,
            (self.min.y + self.max.y) * 0.5,
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Camera {
    pub origin: Pos,
    pub scale: f64,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: Pos::default(),
            scale: 1.,
        }
    }
}
impl Camera {
    pub fn fit(&mut self, nodes: &[Node], area: FitArea) -> bool {
        let Some((first, rest)) = nodes.split_first() else {
            return true;
        };
        let (mut min, mut max) = (first.pos, first.pos);
        for node in rest {
            let p = node.pos;
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        min.x -= f64::from(CARD_WIDTH) * 0.5;
        max.x += f64::from(CARD_WIDTH + LINK_HANDLE_SIZE) * 0.5;
        min.y -= f64::from(CARD_HEIGHT) * 0.5;
        max.y += f64::from(CARD_HEIGHT) * 0.5;

        let width = area.max.x - area.min.x;
        let height = area.max.y - area.min.y;
        if width <= 0. || height <= 0. {
            return false;
        }
        let padded = |length: f64| length - (length * 0.1).min(20.) * 2.;
        self.scale = (padded(width) / (max.x - min.x))
            .min(padded(height) / (max.y - min.y))
            .min(1.);
        let center = area.center();
        self.origin = Pos::new(
            center.x - (min.x + max.x) * 0.5 * self.scale,
            center.y - (min.y + max.y) * 0.5 * self.scale,
        );
        true
    }
    pub fn zoom(&mut self, scale: f64, anchor: Pos) {
        let previous = self.scale;
        self.scale = scale.clamp(previous.min(0.02), 3.);
        let ratio = self.scale / previous;
        self.origin.x = anchor.x - (anchor.x - self.origin.x) * ratio;
        self.origin.y = anchor.y - (anchor.y - self.origin.y) * ratio;
    }
    pub fn screen(&self, p: Pos) -> Pos {
        Pos::new(
            self.origin.x + p.x * self.scale,
            self.origin.y + p.y * self.scale,
        )
    }
}

#[test]
fn six_nodes_match_beta16_and_zoom_keeps_the_cursor_fixed() {
    // ui/graph-layout.ts graphLayout with initialGraphOptions, before the
    // first animation tick. D3 polar seeds are independent of window size.
    let scene = Layout::new(
        6,
        vec![(0, 1), (0, 2), (1, 2), (2, 4), (3, 5)],
        Options::default(),
    );
    let expected = [
        (69.77503128825118, 5.115855554956497),
        (-149.2780405098959, 64.62715283786603),
        (-70.92470683145102, -179.3405350900805),
        (210.01067706286148, 188.00634101542872),
        (-292.95563820969176, -101.92789759109279),
        (283.7049034238977, -48.88645546635427),
    ];
    for (node, (x, y)) in scene.nodes.iter().zip(expected) {
        assert!(
            (node.pos.x - x).abs() < 0.00001 && (node.pos.y - y).abs() < 0.00001,
            "{:?} != {x},{y}",
            node.pos
        );
    }
    let mut camera = Camera::default();
    assert!(camera.fit(
        &scene.nodes,
        FitArea {
            min: Pos::new(0., 146.),
            max: Pos::new(650., 444.),
        },
    ));
    let p = scene.nodes[4].pos;
    let anchor = camera.screen(p);
    camera.zoom(2.4, anchor);
    let actual = camera.screen(p);
    assert!((actual.x - anchor.x).abs() + (actual.y - anchor.y).abs() < 1e-8);
}
