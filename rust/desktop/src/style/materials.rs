use super::Palette;
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, Bounds, Context, Div, ListAlignment, ListOffset, ListState, ScrollHandle,
    Window, WindowBounds, WindowKind, WindowOptions, div, list, point, prelude::*, px, rgb, size,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

struct SurfaceProbe {
    palette: Palette,
    lists: [ScrollHandle; 6],
    virtual_rows: ListState,
    short_list: ListState,
    actions: bool,
    bands: bool,
    edges: bool,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
}

impl SurfaceProbe {
    fn scroll_edges(&self) -> Div {
        let backdrop = rgb(0x202020);
        let ink = rgb(0xe0e0e0);
        // Both children overflow on two axes. Only one axis on each parent scrolls.
        let wide_and_tall = || div().flex_none().w(px(264.)).h(px(240.)).bg(ink);
        let virtual_list = |state: &ListState, height| {
            list(state.clone(), move |_, _, _| {
                div().w_full().h(px(height)).bg(ink).into_any_element()
            })
            .size_full()
        };
        div()
            .size_full()
            .bg(backdrop)
            .child(
                rect(12., 20., 104., 80.)
                    .bg(backdrop)
                    .id("horizontal-probe")
                    .track_scroll(&self.lists[0])
                    .overflow_hidden()
                    .overflow_x_scroll()
                    .child(wide_and_tall()),
            )
            .child(
                rect(132., 20., 104., 80.)
                    .bg(backdrop)
                    .id("entry-model-options")
                    .track_scroll(&self.lists[1])
                    .overflow_hidden()
                    .overflow_y_scroll()
                    .child(wide_and_tall()),
            )
            .child(
                rect(252., 20., 104., 80.)
                    .bg(backdrop)
                    .id("sidebar-navigation")
                    .track_scroll(&self.lists[2])
                    .overflow_y_scroll()
                    .child(div().flex_none().w_full().h(px(240.)).bg(ink)),
            )
            .child(rect(252., 8., 104., 12.).bg(ink))
            .child(rect(252., 100., 104., 12.).bg(ink))
            .child(
                rect(372., 20., 104., 80.)
                    .id("short-probe")
                    .track_scroll(&self.lists[3])
                    .overflow_scroll()
                    .child(div().size_full().bg(ink)),
            )
            .child(rect(12., 164., 104., 168.).child(virtual_list(&self.virtual_rows, 32.)))
            .child(rect(132., 164., 104., 168.).bg(ink))
            .child(rect(252., 164., 104., 168.).child(virtual_list(&self.short_list, 160.)))
            .child(crate::dock::dock_filter(backdrop.into(), px(62.)))
    }
}

impl Render for SurfaceProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        if self.edges {
            return self.scroll_edges();
        }
        if self.bands {
            // Thin, high contrast rows under a modal used to alias into
            // horizontal stripes when upsampling the vertical blur pass.
            return div()
                .relative()
                .size_full()
                .bg(rgb(0x000000))
                .child(rect(0., 160., 240., 8.).bg(rgb(0xffffff)))
                .child(rect(356., 0., 8., 332.).bg(rgb(0xffffff)))
                .child(div().absolute().inset_0().bg(p.scrim()));
        }
        if self.actions {
            let mut row = div().size_full().bg(p.bg).font_family(super::FONT);
            for (i, label) in ["Save", "Delete", "Disabled"].into_iter().enumerate() {
                row = row.child(
                    p.action_fill(p.control(label, label), i != 2, i == 1)
                        .absolute()
                        .left(px(16. + i as f32 * 156.))
                        .top(px(24.))
                        .w(px(136.))
                        .h(px(36.))
                        .child(label),
                );
            }
            // Same material on the same flat background. The outer shadow
            // must change only the pixels outside the second surface.
            return row
                .child(rect(0., 76., 480., 256.).bg(rgb(0xb0b0b0)))
                .child(rect(40., 122., 160., 160.).rounded(px(18.)).bg(p.card))
                .child(
                    rect(280., 122., 160., 160.)
                        .rounded(px(18.))
                        .bg(p.card)
                        .shadow(p.floating_shadow()),
                );
        }
        div()
            .size_full()
            .relative()
            .bg(p.bg)
            .children((0..60).map(|i| rect(i as f32 * 8., 0., 4., 116.).bg(p.ink.opacity(0.95))))
            .child(
                rect(24., 12., 182., 92.)
                    .rounded(px(18.))
                    .bg(p.card)
                    .shadow(p.floating_shadow())
                    .child(rect(34., 30., 2., 22.).bg(p.ink)),
            )
            .child(rect(264., 12., 182., 92.).bg(p.scrim()))
            // Same stripes under an entering glass panel at 0% and 50%.
            .child(rect(214., 12., 40., 24.).opacity(0.).bg(p.card))
            .child(rect(214., 76., 40., 24.).opacity(0.5).bg(p.card))
            // Match the inherited SVG in the voice model download button.
            .child(
                rect(218., 44., 24., 24.)
                    .bg(p.bg)
                    .text_color(p.ink)
                    .child(super::icon(include_bytes!("../../art/Download.svg"), 24.)),
            )
            .children([0x505050, 0xa0a0a0].into_iter().enumerate().map(|(i, c)| {
                rect(i as f32 * 240., 118., 240., 34.)
                    .bg(rgb(c))
                    .child(rect(16., 2., 208., 30.).rounded(px(9.)).bg(p.secondary))
            }))
            .children(
                ["entry-probe-0", "settings-0", "modal-probe"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, id)| {
                        rect(i as f32 * 160., 160., if i == 0 { 154. } else { 74. }, 104.)
                            .bg(p.panel)
                            .id(id)
                            .track_scroll(&self.lists[i])
                            .overflow_y_scroll()
                            .child(div().h(px(264.)).w_full().bg(p.ink.opacity(0.8)))
                    }),
            )
            .child(
                rect(240., 160., 74., 104.)
                    .bg(p.panel)
                    .id("settings-draft")
                    .track_scroll(&self.lists[5])
                    .overflow_y_scroll()
                    .pb(px(crate::settings::SAVE_OVERLAP))
                    .child(
                        div()
                            .h(px(264. - crate::settings::SAVE_OVERLAP))
                            .w_full()
                            .bg(p.ink.opacity(0.8)),
                    ),
            )
            .children([28., 64.].into_iter().enumerate().map(|(i, depth)| {
                rect(400. + i as f32 * 40., 160., 34., 104.)
                    .id(("calendar-probe", i))
                    .child(
                        div()
                            .size_full()
                            .id("calendar-scroll")
                            .pb(px(depth))
                            .bg(p.panel)
                            .track_scroll(&self.lists[3 + i])
                            .overflow_y_scroll()
                            .child(div().h(px(264. - depth)).w_full().bg(p.ink.opacity(0.8))),
                    )
            }))
            .child(rect(0., 270., 240., 62.).bg(p.ink.opacity(0.9)))
            .children(
                (0..30).map(|i| rect(240. + i as f32 * 8., 270., 4., 62.).bg(p.ink.opacity(0.9))),
            )
            .child(crate::dock::dock_filter(p.bg, px(62.)))
    }
}

#[test]
#[ignore = "requires the staged GPU backends and a Windows desktop"]
fn native_materials() -> Result<()> {
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        super::init_fonts(cx);
        let viewport = size(px(480.), px(332.));
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, viewport, cx))),
            titlebar: None,
            focus: false,
            show: false,
            is_resizable: false,
            kind: WindowKind::PopUp,
            ..Default::default()
        };
        let open = cx.open_window(opts, move |_, cx| {
            cx.new(|_| SurfaceProbe {
                palette: Palette::new(false),
                lists: Default::default(),
                virtual_rows: ListState::new(10, ListAlignment::Top, px(64.))
                    .with_uniform_item_height(px(32.)),
                short_list: ListState::new(1, ListAlignment::Bottom, px(64.))
                    .with_uniform_item_height(px(160.)),
                actions: false,
                bands: false,
                edges: false,
            })
        });
        cx.spawn(async move |cx| {
            let outcome = async {
                let handle: AnyWindowHandle = open.await?.into();
                let run = async {
                    handle.update(cx, |_, win, _| win.resize(viewport))?;
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    for (dark, glass) in
                        [(false, false), (false, true), (true, true), (true, false)]
                    {
                        for offset in [0., 72., 160.] {
                            handle.update(cx, |root, win, cx| {
                                let entity = root
                                    .downcast::<SurfaceProbe>()
                                    .ok()
                                    .context("missing probe")?;
                                entity.update(cx, |view, cx| {
                                    let p = Palette::new(dark);
                                    view.palette = if glass { p.with_glass() } else { p };
                                    view.actions = false;
                                    for list in &view.lists {
                                        list.set_offset(point(px(0.), px(-offset)));
                                    }
                                    cx.notify();
                                });
                                win.refresh();
                                anyhow::Ok(())
                            })??;
                            cx.background_executor()
                                .timer(Duration::from_millis(145))
                                .await;
                            let image = handle.update(cx, |_, win, cx| {
                                ensure!(
                                    !resona_platform::visible(win),
                                    "synthetic scene must stay hidden"
                                );
                                win.draw(cx).clear(cx);
                                win.render_to_image()
                            })??;
                            if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                                image.save(
                                    std::path::PathBuf::from(dir)
                                        .join(format!("dark-{dark}-glass-{glass}-{offset}.png")),
                                )?;
                            }
                            check(&image, dark, glass, offset).with_context(|| {
                                format!("dark={dark} glass={glass} scroll={offset}")
                            })?;
                        }
                        handle.update(cx, |root, win, cx| {
                            root.downcast::<SurfaceProbe>()
                                .unwrap()
                                .update(cx, |view, cx| {
                                    view.actions = true;
                                    cx.notify();
                                });
                            win.refresh();
                            win.draw(cx).clear(cx);
                            check_actions(win, cx, dark, glass)
                        })??;
                    }
                    handle.update(cx, |root, win, cx| {
                        root.downcast::<SurfaceProbe>()
                            .unwrap()
                            .update(cx, |view, cx| {
                                view.bands = true;
                                view.palette = Palette::new(true).with_glass();
                                cx.notify();
                            });
                        win.refresh();
                        win.draw(cx).clear(cx);
                        let frame = win.render_to_image()?;
                        let scale = frame.width() as f32 / 480.;
                        let px_at = |x: f32, y: f32| {
                            frame.get_pixel((x * scale) as u32, (y * scale) as u32)[0] as i32
                        };
                        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                            frame.save(std::path::PathBuf::from(dir).join("scrim-lines.png"))?;
                        }
                        let profile: Vec<_> =
                            (-30..=30).map(|d| px_at(100., 164. + d as f32)).collect();
                        let ripple = profile
                            .windows(3)
                            .map(|v| (v[0] - 2 * v[1] + v[2]).abs())
                            .max()
                            .unwrap();
                        let mismatch = (-30..=30)
                            .map(|d| {
                                (px_at(100., 164. + d as f32) - px_at(360. + d as f32, 140.)).abs()
                            })
                            .max()
                            .unwrap();
                        eprintln!(
                            "scrim ripple={ripple}, axis delta={mismatch}, profile={profile:?}"
                        );
                        ensure!(
                            profile[30] > 50 && ripple <= 4 && mismatch <= 5,
                            "uneven modal blur"
                        );
                        anyhow::Ok(())
                    })??;
                    for offset in [0., 72., 160.] {
                        handle.update(cx, |root, win, cx| {
                            root.downcast::<SurfaceProbe>()
                                .unwrap()
                                .update(cx, |view, cx| {
                                    view.edges = true;
                                    view.lists[0].set_offset(point(px(-offset), px(0.)));
                                    for handle in &view.lists[1..3] {
                                        handle.set_offset(point(px(0.), px(-offset)));
                                    }
                                    if offset == 160. {
                                        view.virtual_rows.scroll_to_end();
                                    } else {
                                        view.virtual_rows.scroll_to(ListOffset {
                                            item_ix: usize::from(offset > 0.),
                                            offset_in_item: px(0.),
                                        });
                                    }
                                    cx.notify();
                                });
                            win.refresh();
                            win.draw(cx).clear(cx);
                            let frame = win.render_to_image()?;
                            if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
                                frame.save(
                                    std::path::PathBuf::from(dir)
                                        .join(format!("scroll-edges-{offset}.png")),
                                )?;
                            }
                            check_scroll_edges(&frame, offset)
                                .with_context(|| format!("scroll edges at offset {offset}"))
                        })??;
                    }
                    anyhow::Ok(())
                }
                .await;
                handle.update(cx, |_, win, _| win.remove_window())?;
                run
            }
            .await;
            *out.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing result")?
}

fn check_scroll_edges(frame: &image::RgbaImage, offset: f32) -> Result<()> {
    let scale = frame.width() as f32 / 480.;
    let at = |x, y| frame.get_pixel((x as f32 * scale) as u32, (y as f32 * scale) as u32)[0];
    let edge = |x, y, faded| -> Result<()> {
        let ink = at(x, y);
        ensure!(
            if faded {
                ink < 90
            } else {
                ink.abs_diff(224) <= 2
            },
            "pixel ({x}, {y}) has value {ink}, expected fade={faded}"
        );
        Ok(())
    };
    edge(13, 60, offset > 0.)?;
    edge(114, 60, offset < 160.)?;
    for x in [184, 304] {
        edge(x, 21, offset > 0.)?;
        edge(x, 98, offset < 160.)?;
    }
    for (x, y) in [
        (64, 21),
        (64, 98),
        (133, 60),
        (234, 60),
        (304, 14),
        (304, 106),
        (373, 60),
        (474, 60),
        (424, 21),
        (424, 98),
    ] {
        edge(x, y, false)?;
    }
    edge(64, 165, offset > 0.)?;
    // At a one-row offset the fade is 32px deep, and a short bottom-aligned
    // list must never fade just because its logical anchor points to the end.
    if offset == 72. {
        edge(64, 201, false)?;
    }
    edge(304, 184, false)?;
    // The full-length virtual list and the flat control share only the dock mask.
    for y in [274, 284, 295, 310, 322, 326] {
        ensure!(
            at(64, y).abs_diff(at(184, y)) <= 2,
            "virtual list changes the dock fade at y={y}"
        );
    }
    Ok(())
}

fn check_actions(win: &mut Window, cx: &mut gpui::App, dark: bool, glass: bool) -> Result<()> {
    use gpui::{MouseMoveEvent, PlatformInput};
    let mut capture = |x: f32, state: &str| -> Result<_> {
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(42.)),
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        if !resona_platform::preferences::current().reduce_motion {
            if state == "delete" {
                let first = win.render_to_image()?;
                std::thread::sleep(Duration::from_millis(42));
                win.draw(cx).clear(cx);
                let middle = win.render_to_image()?;
                std::thread::sleep(Duration::from_millis(140));
                win.draw(cx).clear(cx);
                let last = win.render_to_image()?;
                let sample = |f: &image::RgbaImage| {
                    let scale = f.width() as f32 / 480.;
                    f.get_pixel((184. * scale) as u32, (42. * scale) as u32)[1]
                };
                let (a, b, c) = (sample(&first), sample(&middle), sample(&last));
                ensure!(a > b && b > c, "delete hover jumped {a} -> {b} -> {c}");
                eprintln!("delete hover channel {a} -> {b} -> {c}");
            } else {
                std::thread::sleep(Duration::from_millis(180));
            }
            win.draw(cx).clear(cx);
        }
        let frame = win.render_to_image()?;
        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
            frame.save(
                std::path::PathBuf::from(dir).join(format!("actions-{dark}-{glass}-{state}.png")),
            )?;
        }
        Ok(frame)
    };
    let idle = capture(2., "idle")?;
    let scale = idle.width() as f32 / 480.;
    let pixel = |im: &image::RgbaImage, x: u32, y: u32| {
        im.get_pixel((x as f32 * scale) as u32, (y as f32 * scale) as u32)
            .0
            .map(i16::from)
    };
    for (x, y) in [(120, 202), (48, 202), (120, 274), (52, 134)] {
        let flat = pixel(&idle, x, y);
        let raised = pixel(&idle, x + 240, y);
        ensure!(
            flat.iter().zip(raised).all(|(a, b)| (a - b).abs() <= 2),
            "self-shadow at {x},{y} {flat:?} -> {raised:?}, dark={dark} glass={glass}"
        );
    }
    ensure!(
        pixel(&idle, 120, 287)[0] - pixel(&idle, 360, 287)[0] >= 5,
        "missing exterior shadow"
    );
    for (i, state) in ["save", "delete", "disabled"].into_iter().enumerate() {
        let x = 16 + i as u32 * 156;
        let hover = capture(x as f32 + 68., state)?;
        let before = pixel(&idle, x + 12, 42);
        let after = pixel(&hover, x + 12, 42);
        if i == 2 {
            ensure!(before == after, "disabled hover {before:?} -> {after:?}");
            continue;
        }
        ensure!(before != after, "missing hover on {state}");
        for (frame, fill) in [(&idle, before), (&hover, after)] {
            let [r, g, b, _] = fill;
            ensure!(
                if i == 0 {
                    g > r + 30 && g > b + 20
                } else {
                    r > g + 70 && r > b + 70
                },
                "{state} changed color family {fill:?}"
            );
            let ink = (x + 38..x + 98)
                .flat_map(|x| (32..52).map(move |y| pixel(frame, x, y)))
                .filter(|px| (px[1] - g).abs() > 90)
                .count();
            ensure!(
                ink > 12,
                "missing label on {state} ({ink} contrasting pixels)"
            );
        }
    }
    Ok(())
}

fn check(im: &image::RgbaImage, dark: bool, glass: bool, offset: f32) -> Result<()> {
    let scale = im.width() as f32 / 480.;
    ensure!((im.height() as f32 - 332. * scale).abs() < 2.);
    let lum = |x: u32, y: u32| {
        im.get_pixel((x as f32 * scale) as u32, (y as f32 * scale) as u32)[0] as f32
    };
    let range = |x: u32, y: u32| {
        let mut min = 255f32;
        let mut max = 0f32;
        for i in x..x + 64 {
            let v = lum(i, y);
            min = min.min(v);
            max = max.max(v);
        }
        max - min
    };
    let card = range(72, 52);
    let icon_ink = (44..68)
        .flat_map(|y| (218..242).map(move |x| (x, y)))
        .filter(|&(x, y)| (lum(x, y) - if dark { 0. } else { 255. }).abs() > 80.)
        .count();
    ensure!(
        icon_ink > 44,
        "missing inherited download icon ({icon_ink} pixels)"
    );
    // At 96 DPI a half-pixel inset covers half the outermost device
    // pixel. Sample across the straight edge rather than a curved corner.
    let signed = if dark { 1. } else { -1. };
    let edge = (76..140)
        .map(|x| (lum(x, 12) - lum(x, 14)) * signed)
        .sum::<f32>()
        / 64.;
    ensure!(
        edge > 8. && edge < 58.,
        "floating edge {edge}, dark={dark} glass={glass}"
    );
    ensure!(
        (lum(58, 52) - lum(61, 52)).abs() > 125.,
        "foreground stroke was blurred"
    );
    let modal = range(320, 52);
    ensure!(range(196, 5) > 196. && card < 6., "card contrast={card}");
    if glass {
        let stripes = |y| (lum(225, y) - lum(229, y)).abs();
        ensure!(stripes(24) > 210., "invisible panel blurred the background");
        ensure!(
            (48.0..140.).contains(&stripes(88)),
            "half-visible panel contrast {}",
            stripes(88)
        );
        ensure!(
            modal < 6. && (lum(76, 52) - lum(76, 5)).abs() > 30.,
            "missing blur, scrim={modal}"
        );
        ensure!(
            (lum(120, 130) - lum(360, 130)).abs() > 65.,
            "opaque secondary"
        );
        for (x, base) in [(120, 80.), (360, 160.)] {
            let expected = if dark {
                base * 0.905 + 255. * 0.095
            } else {
                base * 0.935
            };
            ensure!(
                (lum(x, 130) - expected).abs() < 2.,
                "secondary on {base} is {}",
                lum(x, 130)
            );
        }
    } else {
        ensure!(
            modal > 112. && (lum(120, 130) - lum(360, 130)).abs() < 2.,
            "solid mode contrast={modal}"
        );
    }
    for (x, depth) in [(65, 48), (225, 48), (385, 14)] {
        let full = lum(x, 216);
        let edge = lum(x, 160);
        if offset == 0. {
            ensure!((edge - full).abs() < 2., "unexpected start fade at {x}");
        } else {
            ensure!(
                (edge - full).abs() > 118.,
                "no start fade at {x}, {edge}/{full}"
            );
            let k = (lum(x, 160 + depth / 2) - edge) / (full - edge);
            ensure!((k - 0.5).abs() < 0.09, "wrong mask at {x}: {k}");
        }
        if x != 65 {
            let contrast = (lum(x, 263) - full).abs();
            ensure!(
                if offset == 160. {
                    contrast < 2.
                } else {
                    contrast > 118.
                },
                "bottom at {x}: {contrast}"
            );
        }
    }
    for (x, depth) in [(415, 28), (455, 64)] {
        let full = lum(x, 189);
        let edge = lum(x, 263);
        if offset < 160. {
            let k = (lum(x, 264 - depth / 2) - edge) / (full - edge);
            ensure!(
                (k - 0.5).abs() < 0.08 && (full - edge).abs() > 118.,
                "calendar depth={depth}, k={k}"
            );
        } else {
            let base = lum(x, 263);
            ensure!(
                (lum(x, 264 - depth / 2) - base).abs() < 2.,
                "calendar padding at end"
            );
        }
    }
    let full = lum(269, 216);
    if offset < 160. {
        let edge = lum(269, 263);
        let middle = (lum(269, 244) - edge) / (full - edge);
        ensure!(
            (full - edge).abs() > 118. && (middle - 0.5).abs() < 0.06,
            "expected 40px fade behind settings actions, midpoint={middle}"
        );
    } else {
        ensure!(
            (lum(269, 234) - full).abs() < 2. && (lum(269, 237) - full).abs() > 118.,
            "last settings text clipped by actions or still masked"
        );
    }
    let base = if dark { 0. } else { 255. };
    let full = lum(128, 273) - base;
    ensure!(full.abs() > 190.);
    for (y, expected) in [
        (5, 1.),
        (14, 0.96),
        (25, 0.75),
        (40, 0.35),
        (54, 0.08),
        (61, 0.),
    ] {
        let k = (lum(128, 270 + y) - base) / full;
        ensure!((k - expected).abs() < 0.035, "dock +{y}: {k}");
    }
    ensure!(
        range(300, 274) > 190. && range(300, 310) < 57.,
        "missing 4px dock blur"
    );
    Ok(())
}
