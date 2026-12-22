use super::*;

fn graph() -> Graph {
    let options = Options {
        physics: false,
        ..Options::default()
    };
    Graph {
        options,
        layout: Some(Layout::new(1, Vec::new(), options)),
        camera: Camera {
            scale: 0.5,
            ..Camera::default()
        },
        ..Graph::default()
    }
}

fn down(position: Point<Pixels>, button: MouseButton) -> MouseDownEvent {
    MouseDownEvent {
        position,
        button,
        ..Default::default()
    }
}

fn up(position: Point<Pixels>, button: MouseButton) -> MouseUpEvent {
    MouseUpEvent {
        position,
        button,
        ..Default::default()
    }
}

#[::core::prelude::v1::test]
fn subthreshold_motion_activates_once() {
    let mut g = graph();
    let left = MouseButton::Left;
    g.start(&down(point(px(10.), px(10.)), left), Some(0));
    assert!(!g.move_drag(point(px(12.), px(12.))));
    let event = up(point(px(13.), px(11.)), left);
    assert!(!g.finish_drag(&event, Some(0)).unwrap().moved);
    assert!(g.finish_drag(&event, None).is_none());
    assert!(g.finish_drag(&event, Some(0)).is_none());
}

#[::core::prelude::v1::test]
fn release_can_cross_the_threshold_without_a_move_event() {
    let mut g = graph();
    let left = MouseButton::Left;
    let start = point(px(10.), px(10.));
    g.start(&down(start, left), Some(0));
    let release = start + point(px(3.), px(2.));
    assert!(g.finish_drag(&up(release, left), Some(0)).unwrap().moved);
    let node = &g.layout.as_ref().unwrap().nodes[0];
    assert_eq!((node.pos.x, node.pos.y), (6., 4.));
    assert!(node.pinned);
}

#[::core::prelude::v1::test]
fn returning_to_the_press_point_is_still_a_drag_and_the_next_click_works() {
    let mut g = graph();
    let left = MouseButton::Left;
    let start = point(px(10.), px(10.));
    g.start(&down(start, left), Some(0));
    assert!(g.track_drag(&MouseMoveEvent {
        position: point(px(-40.), px(10.)),
        pressed_button: Some(left),
        ..Default::default()
    }));
    assert!(g.finish_drag(&up(start, left), Some(0)).unwrap().moved);
    let node = &g.layout.as_ref().unwrap().nodes[0];
    assert_eq!((node.pos.x, node.pos.y), (0., 0.));

    g.start(&down(start, left), Some(0));
    assert!(!g.finish_drag(&up(start, left), Some(0)).unwrap().moved);
}

#[::core::prelude::v1::test]
fn viewport_finishes_off_node_releases_and_middle_button_pans() {
    let mut g = graph();
    let left = MouseButton::Left;
    let middle = MouseButton::Middle;
    let start = point(px(10.), px(10.));
    let outside = point(px(100.), px(10.));
    g.start(&down(start, left), Some(0));
    assert!(g.finish_drag(&up(outside, left), Some(1)).is_none());
    assert!(g.finish_drag(&up(outside, left), None).unwrap().moved);
    assert!(g.finish_drag(&up(outside, left), Some(0)).is_none());

    g.start(&down(start, middle), None);
    assert!(g.finish_drag(&up(outside, left), None).is_none());
    assert!(g.finish_drag(&up(outside, middle), Some(0)).is_none());
    let pan = g.finish_drag(&up(outside, middle), None).unwrap();
    assert!(pan.moved && pan.index.is_none());
    assert_eq!((g.camera.origin.x, g.camera.origin.y), (90., 0.));
}

#[::core::prelude::v1::test]
fn cancellation_or_a_missing_release_clears_the_press() {
    let mut g = graph();
    g.options.physics = true;
    let left = MouseButton::Left;
    let start = point(px(10.), px(10.));
    let end = point(px(20.), px(10.));
    g.start(&down(start, left), Some(0));
    assert!(g.move_drag(end));
    assert!(g.layout.as_ref().unwrap().nodes[0].pinned);
    assert!(g.cancel());
    assert!(!g.layout.as_ref().unwrap().nodes[0].pinned);
    assert!(g.finish_drag(&up(end, left), Some(0)).is_none());

    g.start(&down(end, left), Some(0));
    assert!(g.track_drag(&MouseMoveEvent {
        position: end,
        ..Default::default()
    }));
    assert!(g.finish_drag(&up(end, left), Some(0)).is_none());
    g.start(&down(end, left), Some(0));
    assert!(!g.finish_drag(&up(end, left), Some(0)).unwrap().moved);
}

#[::core::prelude::v1::test]
fn link_drag_does_not_start_a_node_press() {
    let mut g = graph();
    let left = MouseButton::Left;
    let start = point(px(10.), px(10.));
    g.connecting = Some(0);
    g.link_drag = Some(LinkDrag {
        start: g.local(start),
        tip: None,
    });
    g.start(&down(start, left), Some(0));
    assert!(g.finish_drag(&up(start, left), Some(0)).is_none());
    assert!(g.link_drag.is_some());
    assert!(g.cancel());
    assert!(g.link_drag.is_none() && g.connecting.is_none());
}

#[::core::prelude::v1::test]
fn fit_frames_complete_cards_at_both_toolbar_heights() {
    let mut g = graph();
    let mut scene = Layout::new(3, Vec::new(), g.options);
    let positions = [
        Pos::new(500., -2500.),
        Pos::new(1400., -4000.),
        Pos::new(2400., 1800.),
    ];
    for (node, pos) in scene.nodes.iter_mut().zip(positions) {
        node.pos = pos;
    }
    g.layout = Some(scene);
    for (width, height, dock, toolbar) in [
        (560., 410., 82., 46.),
        (446., 410., 134., 46.),
        (445., 410., 134., 85.),
        (420., 370., 134., 85.),
        (420., 280., 134., 85.),
    ] {
        g.area = Pos::new(width, height);
        g.top_inset = px(TOP_OVERLAP) + object_controls_bottom(px(width as f32));
        g.fit_pending = true;
        g.update_fit_area(px(dock as f32));
        assert!(!g.fit_pending);
        assert!(g.camera.scale > 0.);
        let half_width = f64::from(CARD_WIDTH) * g.camera.scale * 0.5;
        let half_height = f64::from(CARD_HEIGHT) * g.camera.scale * 0.5;
        let handle_radius = f64::from(LINK_HANDLE_SIZE) * g.camera.scale * 0.5;
        for node in &g.layout.as_ref().unwrap().nodes {
            let p = g.camera.screen(node.pos);
            assert!(p.x - half_width >= 0.);
            assert!(p.x + half_width + handle_radius <= width);
            assert!(p.y - half_height >= g.fit_area.min.y);
            assert!(g.fit_area.min.y >= f64::from(TOP_OVERLAP + toolbar));
            assert!(g.fit_area.min.y <= f64::from(TOP_OVERLAP + toolbar + TOP_FADE_TAIL));
            assert!(p.y + half_height <= height - dock);
        }
        let anchor = g.fit_area.center();
        let before = g.world(anchor);
        let scale = g.camera.scale * 1.25;
        g.zoom(scale);
        let after = g.world(anchor);
        assert!((before.x - after.x).abs() < 1e-8 && (before.y - after.y).abs() < 1e-8);
        assert!(
            g.layout
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .map(|n| n.pos)
                .eq(positions)
        );
    }
}

#[::core::prelude::v1::test]
fn dock_measurement_updates_fit_and_preserves_a_manual_pan() {
    let mut g = graph();
    g.area = Pos::new(420., 370.);
    g.top_inset = px(TOP_OVERLAP) + object_controls_bottom(px(420.));
    g.fit_pending = true;
    g.update_fit_area(px(82.));
    let initial = g.camera;
    g.update_fit_area(px(134.));
    assert!(g.camera.origin.y < initial.origin.y);

    let button = MouseButton::Middle;
    let start = point(px(150.), px(220.));
    let end = start + point(px(31.), px(18.));
    g.start(&down(start, button), None);
    assert!(g.finish_drag(&up(end, button), None).unwrap().moved);
    let panned = g.camera;
    g.update_fit_area(px(82.));
    assert!(g.camera == panned);
}
