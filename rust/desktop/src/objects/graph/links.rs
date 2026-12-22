use super::*;
use resona_library::objects::UnlinkRelation;

type Pair = (usize, usize);

pub(super) fn clip_edge(mut a: Pos, mut b: Pos, top: f64) -> Option<(Pos, Pos)> {
    if a.y <= top && b.y <= top {
        return None;
    }
    let clip = |from: Pos, to: Pos| {
        let fraction = (top - from.y) / (to.y - from.y);
        Pos::new(from.x + (to.x - from.x) * fraction, top)
    };
    if a.y < top {
        a = clip(a, b);
    } else if b.y < top {
        b = clip(b, a);
    }
    Some((a, b))
}

impl Graph {
    pub(super) fn edge_at(&self, point: Pos) -> Option<Pair> {
        let top = f(self.top_inset);
        if point.y < top {
            return None;
        }
        let layout = self.layout.as_ref()?;
        layout.edges.iter().rev().copied().find(|&(i, j)| {
            let a = self.camera.screen(layout.nodes[i].pos);
            let b = self.camera.screen(layout.nodes[j].pos);
            let Some((a, b)) = clip_edge(a, b, top) else {
                return false;
            };
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let length = dx * dx + dy * dy;
            if length < 1e-6 {
                return false;
            }
            let t = (((point.x - a.x) * dx + (point.y - a.y) * dy) / length).clamp(0., 1.);
            (point.x - a.x - t * dx).hypot(point.y - a.y - t * dy) <= 8.
        })
    }

    pub(super) fn select_edge(&mut self, edge: Pair) {
        self.cancel();
        self.selected = Some(edge);
    }

    pub(super) fn target(&self) -> Option<usize> {
        let source = self.connecting?;
        let i = if let Some(drag) = &self.link_drag {
            match self.drop_target(drag.tip?) {
                DropTarget::Card(index) => Some(index),
                _ => None,
            }
        } else {
            self.hover
        }?;
        (i != source).then_some(i)
    }

    pub(super) fn existing_link(&self) -> bool {
        self.target()
            .zip(self.connecting)
            .is_some_and(|(target, source)| self.cards[source].links.contains(&target))
    }

    pub(super) fn link_status(&self, l: Language) -> &'static str {
        if self.selected.is_some() {
            l.t(
                "Связь выбрана · Delete, чтобы удалить",
                "Link selected · Delete to remove",
            )
        } else if self.existing_link() {
            l.t("Объекты уже связаны", "Objects are already linked")
        } else if self.link_drag.as_ref().is_some_and(|drag| {
            drag.tip.is_some_and(|point| {
                drag.moved(point) && matches!(self.drop_target(point), DropTarget::Space)
            })
        }) {
            l.t(
                "Отпустите, чтобы создать объект",
                "Release to create an object",
            )
        } else if self.target().is_none() {
            l.t("Выберите второй объект", "Choose the other object")
        } else if self.link_drag.is_some() {
            l.t("Отпустите, чтобы связать", "Release to link")
        } else {
            l.t("Нажмите, чтобы связать", "Activate to link")
        }
    }

    pub(super) fn preview(&self, points: &[Pos]) -> Option<Preview> {
        let source = points[self.connecting?];
        let target = self.target().map(|index| points[index]);
        let tip = target.or_else(|| self.link_drag.as_ref()?.tip)?;
        Preview::new(source, tip, target, self.camera.scale)
    }
}

impl Resona {
    pub(super) fn delete_graph_link(&mut self, cx: &mut Context<Self>) {
        let g = &self.objects.graph;
        let Some((i, j)) = g.selected else { return };
        if self.archive.busy() || g.revision != Some(self.profile.library.revision()) {
            self.notify_user(
                self.lang.t(
                    "Библиотека изменилась. Выберите связь ещё раз.",
                    "The library changed. Select the link again.",
                ),
                cx,
            );
            self.objects.graph.cancel();
            return;
        }
        let edge = UnlinkRelation {
            source_id: g.cards[i].id.clone(),
            target_id: g.cards[j].id.clone(),
        };
        let busy = self.analysis_ids().map(str::to_owned).collect();
        match self.profile.library.unlink_relations(&[edge], &busy, None) {
            Ok(()) => {
                self.objects.graph.cancel();
                self.notify_user(self.lang.t("Связь удалена", "Link removed"), cx);
            }
            Err(e) => self.object_error(e),
        }
        cx.notify();
    }
}

#[derive(Clone, Copy)]
pub(super) struct Preview {
    pub start: Pos,
    pub end: Pos,
    control: Pos,
}

impl Preview {
    fn new(source: Pos, tip: Pos, target: Option<Pos>, scale: f64) -> Option<Self> {
        let half_width = 78. * scale;
        let half_height = 36. * scale;
        if (tip.x - source.x).abs() < half_width && (tip.y - source.y).abs() < half_height {
            return None;
        }
        let boundary = |card: Pos, toward: Pos| {
            let dx = toward.x - card.x;
            let dy = toward.y - card.y;
            let ratio = (dx.abs() / half_width).max(dy.abs() / half_height).max(1.);
            Pos::new(card.x + dx / ratio, card.y + dy / ratio)
        };
        let start = boundary(source, tip);
        let end = target.map_or(tip, |card| boundary(card, start));
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        let bend = 0.14_f64.min(24. * scale / dx.hypot(dy).max(scale));
        let control = Pos::new(start.x + dx / 2. - dy * bend, start.y + dy / 2. + dx * bend);
        Some(Self {
            start,
            end,
            control,
        })
    }

    pub(super) fn path(self, origin: Point<Pixels>, existing: bool) -> PathBuilder {
        let mut path = PathBuilder::stroke(px(2.));
        if !existing {
            path = path.dash_array(&[px(5.), px(4.)]);
        }
        path.move_to(origin + pxpos(self.start));
        path.curve_to(origin + pxpos(self.end), origin + pxpos(self.control));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::{Pos, Preview, clip_edge};

    #[test]
    fn edge_targets_start_below_the_top_overlay() {
        let hidden = Pos::new(0., 80.);
        let visible = Pos::new(60., 140.);
        assert!(clip_edge(hidden, Pos::new(100., 98.), 98.).is_none());
        for (a, b) in [(hidden, visible), (visible, hidden)] {
            let (a, b) = clip_edge(a, b, 98.).unwrap();
            let clipped = if a.y < b.y { a } else { b };
            assert_eq!((clipped.x, clipped.y), (18., 98.));
        }
    }

    #[test]
    fn preview_follows_facing_edges_with_a_shallow_arc() {
        let source = Pos::new(0., 0.);
        assert!(Preview::new(source, Pos::new(20., 12.), None, 1.).is_none());
        for (x, y, start, end) in [
            (-250., 0., (-78., 0.), (-172., 0.)),
            (0., -160., (0., -36.), (0., -124.)),
            (0., 160., (0., 36.), (0., 124.)),
            (250., 0., (78., 0.), (172., 0.)),
        ] {
            let point = Pos::new(x, y);
            let preview = Preview::new(source, point, Some(point), 1.).unwrap();
            assert_eq!((preview.start.x, preview.start.y), start);
            assert_eq!((preview.end.x, preview.end.y), end);
            let (dx, dy) = (
                preview.end.x - preview.start.x,
                preview.end.y - preview.start.y,
            );
            let chord = dx.hypot(dy);
            let mut length = 0.;
            let mut last = preview.start;
            for i in 1..=64 {
                let t = f64::from(i) / 64.;
                let u = 1. - t;
                let next = Pos::new(
                    u * u * preview.start.x
                        + 2. * t * u * preview.control.x
                        + t * t * preview.end.x,
                    u * u * preview.start.y
                        + 2. * t * u * preview.control.y
                        + t * t * preview.end.y,
                );
                length += (next.x - last.x).hypot(next.y - last.y);
                last = next;
            }
            assert!(length > chord && length < chord * 1.04);
            let free = Preview::new(source, point, None, 1.).unwrap();
            assert_eq!((free.end.x, free.end.y), (x, y));
        }
    }
}
