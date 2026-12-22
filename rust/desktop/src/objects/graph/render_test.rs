use super::{CARD_HEIGHT, CARD_WIDTH, Dialog, DropTarget, Graph, LinkDrag, Options, Pos, pxpos};
use crate::objects::form::render_test as materials;
use crate::objects::review::render_test::{click, mouse};
use crate::objects::thumbnails::render_test as thumbnails;
use crate::objects::types::render_test as types;
use crate::{Language, Page, Phase, Profile, Resona, editor};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, Window, WindowBounds, WindowOptions, point,
    prelude::*, px, size,
};
use resona_library::objects::groups;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn native_graph() -> Result<()> {
    run_graph(false)
}

#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn hidden_linked_draft() -> Result<()> {
    run_graph(true)
}

fn run_graph(check_draft: bool) -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-graph-test-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
        "--size=1100x780".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({
        "listen":false,"cliEnabled":false,"autoSync":false,"recipes":[],"schedules":{},
        "meetingKeys":{},"events":[],"modelsReviewed":true,"onboarded":true,
        "showObjects":true,"showTasks":true,"uiLanguage":"en","theme":"light",
        "assistantEnabled":false
    }))?;
    for (i, (kind, title)) in [
        ("person", "Ada"),
        ("project", "Launch"),
        ("task", "Follow up"),
        ("term", "Research"),
    ]
    .into_iter()
    .enumerate()
    {
        profile.library.create_object(
            json!({"id":format!("graph-{i}"),"type":kind,"title":title,"at":0,"origin":"analysis"}),
        )?;
    }
    let outcome = Rc::new(RefCell::new(None));
    let probe = outcome.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    profile.size,
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| {
                cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.phase = Phase::Library;
                    app.page = Page::Objects;
                    app.objects.graph_mode = true;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let result = async {
                let window: AnyWindowHandle = open.await?.into();
                let root = window.update(cx, |root, _, _| {
                    root.downcast::<Resona>().ok().context("missing graph root")
                })??;
                for (width, height) in [(1100., 780.), (560., 670.)] {
                    let target = size(px(width), px(height));
                    window.update(cx, |_, win, _| win.resize(target))?;
                    // Pending platform resize notifications replace the pointer
                    // position and dismiss hints. Wait for the settled hitboxes.
                    let mut previous = None;
                    for i in 0..60 {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(10))
                            .await;
                        let button = window.update(cx, |_, win, cx| {
                            win.draw(cx).clear(cx);
                            let ready = (win.viewport_size().width - target.width).abs() < px(2.)
                                && (win.viewport_size().height - target.height).abs() < px(2.)
                                && root.read(cx).motion.opacity == 1.;
                            root.read(cx)
                                .appearance
                                .observed_bounds("graph-actions", 3)
                                .filter(|b| {
                                    ready
                                        && b.left() >= px(0.)
                                        && b.top() >= px(0.)
                                        && b.right() <= target.width
                                        && b.bottom() <= target.height
                                })
                        })?;
                        if button.is_some() && previous == button {
                            break;
                        }
                        previous = button;
                        ensure!(i < 59, "graph has not settled at {target:?}");
                    }
                    #[cfg(all(feature = "dock-filter", feature = "gpu-probe"))]
                    check_hint(window, &root, cx).await?;
                    window.update(cx, |_, win, cx| -> Result<()> {
                        ensure!(
                            (win.viewport_size().width - target.width).abs() < px(2.),
                            "wrong viewport {:?}",
                            win.viewport_size()
                        );
                        if width == 1100. {
                            keyboard(&root, win, cx)
                        } else {
                            drag(&root, win, cx)
                        }
                    })??;
                }
                if check_draft {
                    let (space, scale, origin) =
                        window.update(cx, |_, win, cx| linked_draft(&root, win, cx))??;
                    window.update(cx, |_, win, cx| {
                        win.draw(cx).clear(cx);
                        let app = root.read(cx);
                        ensure!(!app.objects.has_editor(), "save left the draft open");
                        let g = &app.objects.graph;
                        let scene = g.layout.as_ref().context("missing saved layout")?;
                        let orbit = index(g, "orbit")?;
                        let saved =
                            g.bounds.get().origin + pxpos(g.camera.screen(scene.nodes[orbit].pos));
                        ensure!(
                            (saved.x - space.x).abs() < px(1.)
                                && (saved.y - space.y).abs() < px(1.)
                        );
                        ensure!(
                            g.camera.scale == scale
                                && g.camera.origin.x == origin.x
                                && g.camera.origin.y == origin.y
                        );
                        ensure!(
                            scene.edges.len() == 3 && g.cards.len() == 5 && g.placement.is_none()
                        );
                        Ok::<_, anyhow::Error>(())
                    })??;
                    window.update(cx, |_, win, _| win.remove_window())?;
                    return Ok(());
                }
                #[cfg(feature = "gpu-probe")]
                capture_objects_views(window, &root, cx).await?;
                window.update(cx, |_, win, cx| {
                    switch_views(&root, win, cx)?;
                    check_empty_graph(&root, win, cx)?;
                    materials::check_picker(&root, win, cx)
                })??;
                window.update(cx, |_, win, cx| types::create(&root, win, cx))??;
                for _ in 0..100 {
                    if !window.update(cx, |_, _, cx| root.read(cx).analysis_busy())? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                window.update(cx, |_, win, cx| types::merge(&root, win, cx))??;
                window.update(cx, |_, win, cx| materials::start(&root, win, cx))??;
                for step in [materials::save, materials::verify] {
                    for _ in 0..100 {
                        if !window.update(cx, |_, _, cx| materials::waiting(root.read(cx)))? {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(10))
                            .await;
                    }
                    window.update(cx, |_, win, cx| step(&root, win, cx))??;
                }
                materials::check_weekly_file(window, &root, cx).await?;
                window.update(cx, |_, win, cx| thumbnails::start(&root, win, cx))??;
                for _ in 0..100 {
                    if window.update(cx, |_, win, cx| {
                        win.draw(cx).clear(cx);
                        root.read(cx).objects.thumbnails.loaded() > 0
                    })? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                window.update(cx, |_, win, cx| thumbnails::verify(&root, win, cx))??;
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            *probe.borrow_mut() = Some(result);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    outcome.take().context("missing graph result")??;
    let profile = Profile::load_with_args(args)?;
    let options = Options::load(profile.path());
    ensure!(!options.physics && !options.grid && options.distance == 330.);
    let all = groups(&profile.library);
    if check_draft {
        let ada = all
            .iter()
            .find(|g| g.primary.topic["title"] == "Ada")
            .context("missing Ada")?;
        let orbit = all
            .iter()
            .find(|g| g.primary.topic["title"] == "Orbit")
            .context("missing Orbit")?;
        ensure!(orbit.primary.topic["customType"] == "Venue");
        ensure!(orbit.primary.topic["related"] == json!(["graph-0"]));
        ensure!(
            ada.links.len() == 2
                && ada.links.contains(&orbit.key)
                && orbit.links == [ada.key.clone()]
        );
        return Ok(());
    }
    ensure!(profile.library.settings()["excludedAnalysisTypes"] == json!(["term"]));
    for (from, to) in [
        ("Ada", "Launch"),
        ("Follow up", "Research"),
        ("Фирма", "Иван"),
    ] {
        let find = |name: &str| {
            all.iter()
                .find(|g| g.primary.topic["title"] == name)
                .context("missing group")
        };
        let (source, target) = (find(from)?, find(to)?);
        if from == "Фирма" {
            ensure!(source.primary.topic["type"] == "project");
        } else {
            ensure!(source.primary.topic["origin"] == "manual");
        }
        ensure!(source.links == [target.key.clone()] && target.links == [source.key.clone()]);
    }
    Ok(())
}

fn switch_views(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    click(root, "object-modes", 1, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).scrollbar.content_handle().is_none());
    let toolbar = |app: &Resona| {
        [
            app.appearance.observed_bounds("object-modes", 0),
            app.appearance.observed_bounds("object-modes", 1),
            app.appearance.observed_bounds("object-filters", 0),
            app.appearance.observed_bounds("object-filters", 1),
            app.appearance.observed_bounds("object-filters", 2),
        ]
    };
    let graph_toolbar = toolbar(root.read(cx));
    ensure!(graph_toolbar.iter().all(Option::is_some));
    click(root, "object-modes", 0, win, cx)?;
    win.draw(cx).clear(cx);
    let app = root.read(cx);
    ensure!(!app.graph_active());
    ensure!(
        toolbar(app) == graph_toolbar,
        "object toolbar moved on mode switch"
    );
    click(root, "object-filters", 1, win, cx)?;
    win.draw(cx).clear(cx);
    let press_filter = |key, win: &mut Window, cx: &mut App| -> Result<()> {
        let keystroke = Keystroke::parse(key)?;
        ensure!(win.dispatch_keystroke(keystroke.clone(), cx));
        win.draw(cx).clear(cx);
        win.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
        win.draw(cx).clear(cx);
        Ok(())
    };
    for key in ["down", "enter", "down", "space"] {
        press_filter(key, win, cx)?;
        ensure!(matches!(root.read(cx).objects.dialog, Some(Dialog::Filter)));
    }
    let app = root.read(cx);
    let filter = app.objects.filter.clone();
    ensure!(filter.selected("person") && filter.selected("project"));
    {
        let lib = &app.profile.library;
        let timeline = app.objects.cache.index(lib);
        let ids = timeline
            .timeline(lib, &filter)
            .map(|item| item.id())
            .collect::<std::collections::BTreeSet<_>>();
        ensure!(ids == std::collections::BTreeSet::from(["graph-0", "graph-1"]));
    }
    root.update(cx, |app, cx| {
        app.objects.graph.camera.origin = Pos::new(-2000., -2000.);
        cx.notify();
    });
    press_filter("escape", win, cx)?;
    let app = root.read(cx);
    ensure!(!app.objects.has_editor());
    ensure!(app.objects.filter_focus.as_ref().unwrap().is_focused(win));
    click(root, "object-modes", 1, win, cx)?;
    win.draw(cx).clear(cx);
    let app = root.read(cx);
    ensure!(app.graph_active());
    ensure!(
        app.objects.filter == filter,
        "graph lost the timeline filter"
    );
    let graph = &app.objects.graph;
    let layout = graph.layout.as_ref().context("missing filtered layout")?;
    ensure!(graph.cards.len() == 2 && layout.edges.len() == 1);
    let (a, b) = layout.edges[0];
    ensure!(
        graph.cards[a].links == [b] && graph.cards[b].links == [a],
        "links to hidden nodes survived filtering"
    );
    let half_width = f64::from(CARD_WIDTH) * graph.camera.scale * 0.5;
    let half_height = f64::from(CARD_HEIGHT) * graph.camera.scale * 0.5;
    for node in &layout.nodes {
        let point = graph.camera.screen(node.pos);
        ensure!(point.x - half_width >= graph.fit_area.min.x);
        ensure!(point.x + half_width <= graph.fit_area.max.x);
        ensure!(point.y - half_height >= graph.fit_area.min.y);
        ensure!(point.y + half_height <= graph.fit_area.max.y);
    }

    click(root, "object-filters", 1, win, cx)?;
    win.draw(cx).clear(cx);
    let scroll = &root.read(cx).objects.filter_picker.scroll;
    let person = scroll.bounds_for_item(1).context("missing person filter")?;
    let person_center = person.center() + scroll.offset();
    ensure!(scroll.bounds().contains(&person_center));
    mouse(person_center, true, win, cx);
    mouse(person_center, false, win, cx);
    let app = root.read(cx);
    ensure!(matches!(app.objects.dialog, Some(Dialog::Filter)));
    ensure!(app.objects.filter == "project");
    ensure!(app.objects.graph.cards.len() == 1);
    ensure!(app.objects.graph.layout.as_ref().unwrap().edges.is_empty());
    for key in ["home", "enter"] {
        press_filter(key, win, cx)?;
    }
    let app = root.read(cx);
    ensure!(app.objects.filter.is_empty());
    ensure!(matches!(app.objects.dialog, Some(Dialog::Filter)));
    ensure!(app.objects.graph.cards.len() == 4);
    ensure!(app.objects.graph.layout.as_ref().unwrap().edges.len() == 2);
    press_filter("escape", win, cx)?;

    // One synthetic recording with enough occurrences to scroll the timeline.
    let extra_entry = root.update(cx, |app, cx| -> Result<_> {
        let mut entry = resona_library::Entry::new("meeting", "Scroll fixture");
        entry.status = "ready".into();
        entry.objects = (0..16)
            .map(|i| json!({"id":format!("scroll-fixture-{i}"),"title":format!("Term {i}"),"type":"term","at":0}))
            .collect();
        let id = entry.id.clone();
        app.profile.library.put(entry).context("save timeline scroll fixture")?;
        cx.notify();
        Ok(id)
    })?;
    click(root, "object-modes", 0, win, cx)?;
    win.draw(cx).clear(cx);
    let scroll = root
        .read(cx)
        .scrollbar
        .content_handle()
        .context("timeline has no scroller")?;
    let position = point(px(0.), px(-20.));
    scroll.set_offset(position);
    win.draw(cx).clear(cx);
    ensure!(
        scroll.offset() == position,
        "timeline fixture did not scroll"
    );
    click(root, "object-modes", 1, win, cx)?;
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).graph_active());
    ensure!(
        root.read(cx).scrollbar.content_handle().is_none(),
        "graph has a page scroller"
    );
    click(root, "object-modes", 0, win, cx)?;
    win.draw(cx).clear(cx);
    let restored = root
        .read(cx)
        .scrollbar
        .content_handle()
        .context("return lost timeline scroller")?;
    ensure!(
        restored.offset() == position,
        "return to timeline lost {position:?}: {:?}",
        restored.offset()
    );
    restored.set_offset(Point::default());
    click(root, "object-modes", 1, win, cx)?;
    root.update(cx, |app, cx| {
        app.profile
            .library
            .remove(&extra_entry)
            .context("remove timeline scroll fixture")?;
        cx.notify();
        Ok::<_, anyhow::Error>(())
    })?;
    win.draw(cx).clear(cx);
    Ok(())
}

#[cfg(feature = "gpu-probe")]
async fn capture_objects_views(
    window: AnyWindowHandle,
    root: &Entity<Resona>,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    let Some(output) = std::env::var_os("RESONA_PROBE_OUTPUT") else {
        return Ok(());
    };
    let output = std::path::PathBuf::from(output);
    let grid = root.update(cx, |app, cx| {
        app.notification = None;
        cx.notify();
        std::mem::replace(&mut app.objects.graph.options.grid, true)
    });
    for (mode, name) in [(0, "objects-timeline.png"), (1, "objects-graph.png")] {
        window.update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            click(root, "object-modes", mode, win, cx)?;
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(-10.), px(-10.)),
                    ..Default::default()
                }),
                cx,
            );
            win.draw(cx).clear(cx);
            Ok::<_, anyhow::Error>(())
        })??;
        cx.background_executor()
            .timer(std::time::Duration::from_millis(220))
            .await;
        window.update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let frame = win.render_to_image()?;
            frame.save(output.join(name))?;
            if mode == 1 {
                check_edge_ink(&root.read(cx).objects.graph, win.scale_factor(), &frame)?;
            }
            Ok::<_, anyhow::Error>(())
        })??;
    }
    root.update(cx, |app, cx| {
        app.objects.graph.options.grid = grid;
        cx.notify();
    });
    Ok(())
}

// A D3D blur pass once cleared the curve buffer. Hit testing still passed,
// but the visible connections were missing or replaced by filled path tiles.
#[cfg(feature = "gpu-probe")]
fn check_edge_ink(g: &Graph, scale: f32, frame: &image::RgbaImage) -> Result<()> {
    let layout = g.layout.as_ref().context("missing graph layout")?;
    let origin = g.bounds.get().origin;
    let centers: Vec<_> = layout
        .nodes
        .iter()
        .map(|n| g.camera.screen(n.pos))
        .collect();
    let mut samples = 0;
    let mut strokes = 0;
    let radius = (4. * scale).ceil() as i32;
    for &(i, j) in &layout.edges {
        let (a, b) = (centers[i], centers[j]);
        for step in 1..40 {
            let t = step as f64 / 40.;
            let p = Pos::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
            if p.y < g.fit_area.min.y + 8.
                || p.y > g.fit_area.max.y - 8.
                || centers.iter().any(|c| {
                    (c.x - p.x).abs() < 78. * g.camera.scale + 8.
                        && (c.y - p.y).abs() < 36. * g.camera.scale + 8.
                })
            {
                continue;
            }
            let point = origin + pxpos(p);
            let x = (f32::from(point.x) * scale).floor() as i32;
            let y = (f32::from(point.y) * scale).floor() as i32;
            if x < radius
                || y < radius
                || x + radius >= frame.width() as i32
                || y + radius >= frame.height() as i32
            {
                continue;
            }
            // A thin stroke contrasts with at least one nearby background
            // pixel. A flat tile or bare grid does not.
            let red = |dx: i32, dy: i32| frame.get_pixel((x + dx) as u32, (y + dy) as u32)[0];
            let contrast = [-radius, 0, radius]
                .into_iter()
                .flat_map(|dx| [-radius, 0, radius].map(|dy| red(0, 0).abs_diff(red(dx, dy))))
                .max()
                .unwrap_or(0);
            samples += 1;
            strokes += usize::from(contrast > 32);
        }
    }
    eprintln!("Visible graph stroke samples: {strokes}/{samples}");
    ensure!(
        samples >= 5 && strokes * 2 > samples,
        "missing graph lines after surface filters"
    );
    Ok(())
}

fn check_empty_graph(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let (graph_mode, filter, grid) = root.update(cx, |app, cx| {
        let mode = std::mem::replace(&mut app.objects.graph_mode, true);
        let filter = std::mem::take(&mut app.objects.filter);
        app.objects.filter.toggle("file");
        let grid = std::mem::replace(&mut app.objects.graph.options.grid, true);
        app.objects.graph.bounds.set(Bounds::default());
        cx.notify();
        (mode, filter, grid)
    });
    win.draw(cx).clear(cx);
    {
        let app = root.read(cx);
        ensure!(app.graph_active() && app.objects.graph.cards.is_empty());
        ensure!(
            app.objects.graph.bounds.get().size.height > px(0.),
            "filtered graph lost its grid viewport"
        );
    }
    root.update(cx, |app, cx| {
        app.objects.graph_mode = graph_mode;
        app.objects.filter = filter;
        app.objects.graph.options.grid = grid;
        cx.notify();
    });
    Ok(())
}

fn index(graph: &Graph, title: &str) -> Result<usize> {
    graph
        .keys
        .iter()
        .position(|k| k.contains(title))
        .with_context(|| format!("missing {title}"))
}

#[cfg(all(feature = "dock-filter", feature = "gpu-probe"))]
async fn check_hint(
    window: AnyWindowHandle,
    root: &Entity<Resona>,
    cx: &mut gpui::AsyncApp,
) -> Result<()> {
    use crate::appearance::HINT_FRAME;
    use gpui::{KeyDownEvent, Modifiers, ModifiersChangedEvent, MouseMoveEvent, PlatformInput};
    let button = window.update(cx, |_, win, cx| -> Result<_> {
        ensure!(!resona_platform::visible(win));
        win.draw(cx).clear(cx);
        let b = root
            .read(cx)
            .appearance
            .observed_bounds("graph-actions", 3)
            .context("missing fit button")?;
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: b.center() + point(px(7.), px(3.)),
                ..Default::default()
            }),
            cx,
        );
        HINT_FRAME.take();
        win.draw(cx).clear(cx);
        ensure!(HINT_FRAME.take().is_none());
        Ok(b)
    })??;
    wait_for_hint(window, cx, Some(button.center() + point(px(7.), px(3.)))).await?;
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        let hint = HINT_FRAME.take().context("missing graph hint")?;
        ensure!(
            (hint.bottom() + px(6.) - button.top()).abs() < px(1.)
                && (hint.center().x - button.center().x).abs() < px(1.)
                && hint.size.height == px(28.),
            "bad hint {hint:?} at {button:?}"
        );
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        win.dispatch_event(
            PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                modifiers: ctrl,
                ..Default::default()
            }),
            cx,
        );
        for key in ["control", "shift", "alt", "altgraph", "meta", "escape"] {
            let result = win.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke {
                        key: key.into(),
                        modifiers: ctrl,
                        key_char: None,
                    },
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            win.draw(cx).clear(cx);
            if key == "escape" {
                ensure!(
                    result.default_prevented && !result.propagate && HINT_FRAME.take().is_none()
                );
            } else {
                ensure!(HINT_FRAME.take() == Some(hint), "hint changed on {key}");
            }
        }
        win.dispatch_event(PlatformInput::ModifiersChanged(Default::default()), cx);
        click(root, "graph-actions", 3, win, cx)?;
        let fit = win.focused(cx).context("fit did not receive focus")?;
        win.dispatch_event(PlatformInput::MouseMove(Default::default()), cx);
        win.draw(cx).clear(cx);
        ensure!(win.dispatch_keystroke(Keystroke::parse("tab")?, cx));
        win.draw(cx).clear(cx);
        ensure!(!fit.is_focused(win));
        ensure!(win.dispatch_keystroke(Keystroke::parse("shift-tab")?, cx));
        win.draw(cx).clear(cx);
        ensure!(fit.is_focused(win) && HINT_FRAME.take().is_none());
        Ok(())
    })??;
    wait_for_hint(window, cx, None).await?;
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        let hint = HINT_FRAME
            .take()
            .context("missing keyboard hint after Tab")?;
        ensure!((hint.center().x - button.center().x).abs() < px(1.));
        let focus = win.focused(cx).context("lost keyboard focus")?;
        win.dispatch_event(
            PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                modifiers: Modifiers {
                    control: true,
                    ..Default::default()
                },
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        ensure!(HINT_FRAME.take() == Some(hint));
        win.dispatch_event(PlatformInput::ModifiersChanged(Default::default()), cx);
        win.dispatch_keystroke(Keystroke::parse("escape")?, cx);
        win.draw(cx).clear(cx);
        ensure!(HINT_FRAME.take().is_none() && focus.is_focused(win));
        Ok(())
    })??;
    cx.background_executor()
        .timer(std::time::Duration::from_millis(580))
        .await;
    window.update(cx, |_, win, cx| -> Result<()> {
        win.draw(cx).clear(cx);
        ensure!(HINT_FRAME.take().is_none(), "Escape restarted the hint");
        Ok(())
    })?
}

#[cfg(all(feature = "dock-filter", feature = "gpu-probe"))]
async fn wait_for_hint(
    window: AnyWindowHandle,
    cx: &mut gpui::AsyncApp,
    hover: Option<Point<Pixels>>,
) -> Result<()> {
    // Hidden windows do not get continuous platform frames. Pump the GPUI
    // callbacks through the delay, without assuming when the worker wakes.
    let started = std::time::Instant::now();
    let mut armed = started;
    let mut expected_mouse = hover.unwrap_or_default();
    let trigger = if hover.is_some() {
        "pointer"
    } else {
        "keyboard"
    };
    loop {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(20))
            .await;
        let (shown, keyboard, mouse) = window.update(cx, |_, win, cx| {
            win.simulate_next_frame(cx);
            win.draw(cx).clear(cx);
            (
                crate::appearance::HINT_FRAME.get().is_some(),
                win.last_input_was_keyboard(),
                win.mouse_position(),
            )
        })?;
        let elapsed = armed.elapsed().as_millis();
        ensure!(
            elapsed <= 1200 && started.elapsed().as_millis() <= 2400,
            "{trigger} hint timeout, keyboard {keyboard}, mouse {mouse:?}, expected {expected_mouse:?}, armed {elapsed}ms"
        );
        if mouse != expected_mouse {
            // A late WM_SIZE re-reads the physical cursor and cancels pending
            // hints, even for this hidden window. Re-arm only after observing
            // replacement of the injected coordinates.
            expected_mouse = hover.unwrap_or(mouse);
            window.update(cx, |_, win, cx| -> Result<()> {
                if let Some(position) = hover {
                    win.simulate_mouse_move(Point::default(), cx);
                    win.draw(cx).clear(cx);
                    win.simulate_mouse_move(position, cx);
                    win.draw(cx).clear(cx);
                } else {
                    for key in ["tab", "shift-tab"] {
                        ensure!(win.dispatch_keystroke(Keystroke::parse(key)?, cx));
                        win.draw(cx).clear(cx);
                    }
                }
                crate::appearance::HINT_FRAME.take();
                Ok(())
            })??;
            armed = std::time::Instant::now();
            continue;
        }
        if shown {
            ensure!(
                elapsed >= 490,
                "{trigger} hint appeared early after {elapsed}ms"
            );
            eprintln!("{trigger} hint visible after {elapsed}ms");
            return Ok(());
        }
    }
}

fn keyboard(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    let g = &root.read(cx).objects.graph;
    ensure!(
        g.bounds.get().size.width > px(500.) && g.bounds.get().size.height > px(300.),
        "graph area {:?}",
        g.bounds.get()
    );
    ensure!(g.keys.len() == 4 && g.layout.as_ref().unwrap().edges.is_empty());
    let ada = index(g, "ada")?;
    let press = |title: &str,
                 link: bool,
                 key: &'static str,
                 win: &mut Window,
                 cx: &mut App|
     -> Result<()> {
        let g = &root.read(cx).objects.graph;
        let (node, plus) = &g.focus[&g.keys[index(g, title)?]];
        let focus = if link { plus } else { node }.clone();
        focus.focus(win, cx);
        win.draw(cx).clear(cx);
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled {key} on {title}"
        );
        win.draw(cx).clear(cx);
        Ok(())
    };
    press("ada", true, "enter", win, cx)?;
    ensure!(root.read(cx).objects.graph.connecting == Some(ada));
    press("ada", false, "space", win, cx)?;
    ensure!(root.read(cx).objects.graph.connecting == Some(ada));
    press("ada", true, "escape", win, cx)?;
    ensure!(root.read(cx).objects.graph.connecting.is_none());
    press("ada", true, "space", win, cx)?;
    press("launch", false, "enter", win, cx)?;
    ensure!(
        root.read(cx)
            .objects
            .graph
            .layout
            .as_ref()
            .unwrap()
            .edges
            .len()
            == 1
    );
    press("launch", true, "enter", win, cx)?;
    press("ada", false, "space", win, cx)?;
    ensure!(
        root.read(cx)
            .notification
            .as_ref()
            .is_some_and(|notice| notice.message.as_ref() == "Objects are already linked")
    );
    root.update(cx, |app, cx| {
        app.notification = None;
        app.objects.dialog = Some(Dialog::Graph);
        app.objects.graph.options.physics = false;
        app.objects.graph.options.grid = false;
        app.objects.graph.layout = None;
        app.save_graph_options(cx);
    });
    win.draw(cx).clear(cx);
    check_panel(root, cx)?;
    click(root, "graph-distance", 0, win, cx)?;
    for key in ["down", "enter"] {
        let keystroke = Keystroke::parse(key)?;
        ensure!(
            win.dispatch_keystroke(keystroke.clone(), cx),
            "unhandled {key} in graph popup"
        );
        win.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
        win.draw(cx).clear(cx);
    }
    ensure!(
        root.read(cx).objects.graph.options.distance == 330.,
        "distance selection not applied"
    );
    click(root, "graph-repulsion", 0, win, cx)?;
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx).objects.graph_options_open(),
        "Escape skipped a navigation layer"
    );
    ensure!(root.read(cx).objects.graph.options.repulsion == 650.);
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(app.close_objects_overlay(win, cx));
        Ok(())
    })?;
    types::builtin(root, win, cx)?;
    root.update(cx, |app, _| -> Result<()> {
        app.lang = Language::Ru;
        app.profile
            .library
            .update_settings(json!({"theme":"dark","uiLanguage":"ru"}))?;
        Ok(())
    })?;
    Ok(())
}

fn check_panel(root: &Entity<Resona>, cx: &App) -> Result<()> {
    let app = root.read(cx);
    let mut previous = None;
    for i in 0..5 {
        let b = app
            .appearance
            .observed_bounds("graph-options", i)
            .context("missing option")?;
        ensure!(b.size.height == px(32.), "option {i} has bounds {b:?}");
        if let Some(y) = previous {
            ensure!(b.center().y - y == px(40.), "irregular graph options");
        }
        previous = Some(b.center().y);
    }
    Ok(())
}

fn drag(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    win.draw(cx).clear(cx);
    let before = root.read(cx).objects.graph.camera.scale;
    for (i, width) in [36.; 5].into_iter().enumerate() {
        let b = root
            .read(cx)
            .appearance
            .observed_bounds("graph-actions", i)
            .context("missing dock action")?;
        ensure!(
            b.size.height == px(36.)
                && b.size.width == px(width)
                && b.bottom() <= win.viewport_size().height
                && b.right() <= win.viewport_size().width,
            "clipped graph action {i} {b:?}"
        );
    }
    for (i, expected) in [(0, before / 1.25), (1, 1.), (2, 1.25), (3, before)] {
        click(root, "graph-actions", i, win, cx)?;
        let g = &root.read(cx).objects.graph;
        ensure!(
            (g.camera.scale - expected).abs() < 0.0001 && g.drag.is_none(),
            "graph action {i} zoom {}",
            g.camera.scale
        );
    }
    click(root, "graph-actions", 4, win, cx)?;
    ensure!(matches!(root.read(cx).objects.dialog, Some(Dialog::Graph)));
    check_panel(root, cx)?;
    root.update(cx, |app, cx| app.close_objects_overlay(win, cx));
    win.draw(cx).clear(cx);
    root.update(cx, |app, cx| -> Result<()> {
        ensure!(app.palette.ink.l > 0.5 && app.lang == Language::Ru);
        let g = &mut app.objects.graph;
        let (from, to) = (index(g, "follow up")?, index(g, "research")?);
        let origin = g.bounds.get().origin;
        let start = origin + pxpos(g.camera.screen(g.layout.as_ref().unwrap().nodes[from].pos));
        let end = origin + pxpos(g.camera.screen(g.layout.as_ref().unwrap().nodes[to].pos));
        g.start(
            &MouseDownEvent {
                position: start,
                button: MouseButton::Left,
                ..Default::default()
            },
            Some(from),
        );
        ensure!(!g.move_drag(start + point(px(1.), px(2.))));
        ensure!(g.move_drag(start + point(px(10.), px(10.))));
        ensure!(g.release().is_some());
        ensure!(g.layout.as_ref().unwrap().nodes[from].pinned);
        g.connecting = Some(from);
        g.link_drag = Some(LinkDrag {
            start: g.local(start),
            tip: None,
        });
        ensure!(g.travel(end));
        ensure!(
            g.target() == Some(to)
                && !g.existing_link()
                && g.link_status(app.lang) == "Отпустите, чтобы связать"
        );
        app.graph_release(
            &MouseUpEvent {
                button: MouseButton::Left,
                position: end,
                ..Default::default()
            },
            true,
            win,
            cx,
        );
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    ensure!(
        root.read(cx)
            .objects
            .graph
            .layout
            .as_ref()
            .unwrap()
            .edges
            .len()
            == 2
    );
    // Add a third edge and delete just that edge. The two original pairs
    // must survive both the delete and the final library reopen.
    root.update(cx, |app, cx| -> Result<()> {
        let g = &mut app.objects.graph;
        let (from, to) = (index(g, "ada")?, index(g, "research")?);
        g.connecting = Some(from);
        app.graph_activate(to, cx);
        Ok(())
    })?;
    win.draw(cx).clear(cx);
    let edge = {
        let graph = &root.read(cx).objects.graph;
        let (a, b) = (index(graph, "ada")?, index(graph, "research")?);
        let layout = graph.layout.as_ref().unwrap();
        ensure!(layout.edges.len() == 3);
        let pos = layout
            .edges
            .iter()
            .position(|&(i, j)| (a == i && b == j) || (a == j && b == i))
            .context("new edge")?;
        let left = graph.camera.screen(layout.nodes[a].pos);
        let right = graph.camera.screen(layout.nodes[b].pos);
        ensure!(
            graph.edge_at(super::Pos::new(
                (left.x + right.x) / 2.,
                (left.y + right.y) / 2.
            )) == Some(layout.edges[pos])
        );
        graph.edge_focus[pos].clone()
    };
    edge.focus(win, cx);
    win.draw(cx).clear(cx);
    for key in ["enter", "delete"] {
        ensure!(
            win.dispatch_keystroke(Keystroke::parse(key)?, cx),
            "unhandled graph {key}"
        );
        win.draw(cx).clear(cx);
        ensure!(root.read(cx).objects.graph.selected.is_some() == (key == "enter"));
    }
    ensure!(
        root.read(cx)
            .objects
            .graph
            .layout
            .as_ref()
            .unwrap()
            .edges
            .len()
            == 2
    );
    root.update(cx, |app, cx| {
        let key = app.objects.graph.keys[0].clone();
        app.inspect_primary(&key, cx);
    });
    win.draw(cx).clear(cx);
    ensure!(matches!(
        root.read(cx).objects.dialog,
        Some(Dialog::Editor(_))
    ));
    root.update(cx, |app, cx| {
        app.close_objects_overlay(win, cx);
        app.objects.graph_mode = false;
    });
    win.draw(cx).clear(cx);
    Ok(())
}

fn linked_draft(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<(Point<Pixels>, f64, Pos)> {
    root.update(cx, |app, cx| {
        app.objects.graph_mode = true;
        app.notification = None;
        let graph = &mut app.objects.graph;
        graph.zoom(graph.camera.scale * 0.9);
        graph.camera.origin.x += 12.;
        graph.camera.origin.y -= 9.;
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let (start, space, edge, scale, origin, revision) = {
        let app = root.read(cx);
        let g = &app.objects.graph;
        let scene = g.layout.as_ref().context("missing layout")?;
        let ada = g.camera.screen(scene.nodes[index(g, "ada")?].pos);
        let start = g.bounds.get().origin + pxpos(Pos::new(ada.x + 78. * g.camera.scale, ada.y));
        let space = (170..480)
            .step_by(30)
            .flat_map(|y| {
                (70..490)
                    .step_by(30)
                    .map(move |x| Pos::new(x.into(), y.into()))
            })
            .find(|&p| {
                matches!(g.drop_target(p), DropTarget::Space)
                    && g.edge_at(p).is_none()
                    && scene.nodes.iter().all(|node| {
                        let card = g.camera.screen(node.pos);
                        (p.x - card.x).abs() > 84. * g.camera.scale
                            || (p.y - card.y).abs() > 42. * g.camera.scale
                    })
            })
            .context("missing graph space")?;
        let &(a, b) = scene.edges.first().context("missing edge")?;
        let a = g.camera.screen(scene.nodes[a].pos);
        let b = g.camera.screen(scene.nodes[b].pos);
        let edge = (3..8)
            .map(|step| {
                let t = f64::from(step) / 10.;
                Pos::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
            })
            .find(|&point| matches!(g.drop_target(point), DropTarget::Blocked))
            .context("missing exposed edge")?;
        (
            start,
            g.bounds.get().origin + pxpos(space),
            g.bounds.get().origin + pxpos(edge),
            g.camera.scale,
            g.camera.origin,
            app.profile.library.revision(),
        )
    };
    let begin = |position: Point<Pixels>, win: &mut Window, cx: &mut App| -> Result<()> {
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: start,
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position: start,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        ensure!(
            root.read(cx).objects.graph.link_drag.is_some(),
            "graph plus at {start:?} did not start a drag"
        );
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        Ok(())
    };
    let end = |position, win: &mut Window, cx: &mut App| {
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
    };
    let app = root.read(cx);
    let first_mode = app
        .appearance
        .observed_bounds("object-modes", 0)
        .context("missing timeline button")?;
    let toolbar = app
        .appearance
        .observed_bounds("object-filters", 1)
        .context("missing type filter")?
        .center();
    let gap = point(first_mode.right() + px(2.), first_mode.center().y);
    for position in [toolbar, gap, edge, point(-px(10.), -px(10.))] {
        begin(position, win, cx)?;
        end(position, win, cx);
        let app = root.read(cx);
        ensure!(
            !app.objects.has_editor() && app.objects.graph.connecting.is_none(),
            "drop at {position:?} created a draft"
        );
        ensure!(app.profile.library.revision() == revision);
    }
    begin(start, win, cx)?;
    end(start, win, cx);
    ensure!(root.read(cx).objects.graph.connecting.is_some());
    ensure!(!root.read(cx).objects.has_editor());
    begin(space, win, cx)?;
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    win.draw(cx).clear(cx);
    end(space, win, cx);
    ensure!(
        !root.read(cx).objects.has_editor(),
        "Escape before releasing should cancel the drag"
    );
    for save in [false, true] {
        begin(space, win, cx)?;
        let app = root.read(cx);
        ensure!(app.objects.graph.link_status(app.lang) == "Отпустите, чтобы создать объект");
        end(space, win, cx);
        ensure!(root.read(cx).profile.library.revision() == revision);
        root.update(cx, |app, cx| {
            materials::graph_draft(app, save.then_some("Orbit"), win, cx)
        })?;
        win.draw(cx).clear(cx);
        if save {
            ensure!(win.dispatch_keystroke(Keystroke::parse("enter")?, cx));
        } else {
            click(root, "object-form-actions", 1, win, cx)?;
            ensure!(
                !root.read(cx).objects.has_editor(),
                "Cancel left the draft open"
            );
        }
    }
    Ok((space, scale, origin))
}
