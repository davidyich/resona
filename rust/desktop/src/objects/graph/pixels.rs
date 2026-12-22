//! Exercise the real grid and a separate contrast pattern as in tests/popup-surfaces.mjs.
use super::{App, Bounds, Entity, Pixels, Resona, Window, px};
use anyhow::{Context as _, Result, ensure};
use gpui::{black, fill, point, size, white};

pub(super) fn paint_stripes(area: Bounds<Pixels>, phase: bool, win: &mut Window) {
    assert!(!resona_platform::visible(win));
    for i in 0..(f32::from(area.size.width) / 4.).ceil() as usize {
        let start = area.origin + point(px(4. * i as f32), px(0.));
        let color = if phase == i.is_multiple_of(2) {
            white()
        } else {
            black()
        };
        win.paint_quad(fill(
            Bounds::new(start, size(px(4.), area.size.height)),
            color,
        ));
    }
}

pub(in crate::objects) fn check_grid(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    ensure!(!resona_platform::visible(win));
    let saved = root.update(cx, |app, cx| {
        let g = &mut app.objects.graph;
        let saved = (
            g.camera.origin,
            g.camera.scale,
            g.options,
            g.grid_fade.take(),
            g.connecting,
            g.hover,
            g.link_drag.take(),
        );
        g.camera.origin.x -= 5000.;
        g.camera.scale = 0.82;
        g.options.physics = false;
        g.options.grid = true;
        g.connecting = Some(0);
        g.hover = None;
        cx.notify();
        saved
    });
    win.draw(cx).clear(cx);
    let on = win.render_to_image()?;
    root.update(cx, |app, cx| {
        app.objects.graph.options.grid = false;
        cx.notify();
    });
    win.draw(cx).clear(cx);
    let off = win.render_to_image()?;
    let scale = win.scale_factor();
    let peak = |b: Bounds<Pixels>| -> Result<u8> {
        let start = |v| (f32::from(v + px(7.)) * scale).ceil() as u32;
        let end = |v| (f32::from(v - px(7.)) * scale).ceil() as u32;
        let (x0, y0) = (start(b.left()), start(b.top()));
        let (x1, y1) = (end(b.right()), end(b.bottom()));
        ensure!(
            x0 < x1 && y0 < y1 && x1 <= on.width() && y1 <= on.height(),
            "grid sample outside viewport {b:?}"
        );
        let mut delta = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                delta = delta.max(on.get_pixel(x, y)[0].abs_diff(off.get_pixel(x, y)[0]));
            }
        }
        Ok(delta)
    };
    let app = root.read(cx);
    let grid = peak(app.objects.graph.bounds.get())?;
    ensure!(grid > 8, "grid not visible on canvas {grid}");
    let mut worst = 0;
    let mut samples = Vec::new();
    for (name, count) in [
        ("object-modes", 2),
        ("object-filters", 3),
        ("graph-status", 1),
        ("composer", 1),
        ("graph-actions", 5),
    ] {
        for i in 0..count {
            let b = app
                .appearance
                .observed_bounds(name, i)
                .with_context(|| format!("{name} #{i}"))?;
            let delta = peak(b)?;
            if delta > 5 {
                let path =
                    std::path::PathBuf::from(std::env::var_os("RESONA_PROBE_OUTPUT").unwrap());
                on.save(path.join("grid-on.png"))?;
                off.save(path.join("grid-off.png"))?;
            }
            ensure!(delta <= 5, "sharp grid under {name} #{i} {b:?}: {delta}");
            samples.push((name, i, b));
            worst = worst.max(delta);
        }
    }
    eprintln!("Grid red channel peak: canvas {grid}, controls {worst}");
    let mut capture = |phase| {
        root.update(cx, |app, cx| {
            app.objects.graph.stripe_phase = Some(phase);
            cx.notify();
        });
        win.draw(cx).clear(cx);
        win.render_to_image()
    };
    let a = capture(true)?;
    let b = capture(false)?;
    let contrast = |x: u32, y: u32| a.get_pixel(x, y)[0].abs_diff(b.get_pixel(x, y)[0]);
    let canvas = root.read(cx).objects.graph.bounds.get();
    ensure!(
        contrast(
            (f32::from(canvas.center().x) * scale) as u32,
            (f32::from(canvas.center().y) * scale) as u32
        ) > 160,
        "missing contrast pattern in viewport"
    );
    let mut max_mean = 0_f32;
    for (name, i, rect) in samples {
        let left = f32::from(rect.left()) * scale;
        let top = f32::from(rect.top()) * scale;
        let w = f32::from(rect.size.width) * scale;
        let h = f32::from(rect.size.height) * scale;
        let inset = 9. * scale;
        let mut sum = 0_u64;
        let mut count = 0_u64;
        for y in (top + inset).ceil() as u32..(top + h - inset) as u32 {
            for x in (left + inset).ceil() as u32..(left + w - inset) as u32 {
                sum += u64::from(contrast(x, y));
                count += 1;
            }
        }
        let mean = sum as f32 / count as f32;
        if mean >= 6. {
            let path = std::path::PathBuf::from(std::env::var_os("RESONA_PROBE_OUTPUT").unwrap());
            a.save(path.join("stripes-a.png"))?;
            b.save(path.join("stripes-b.png"))?;
        }
        ensure!(mean < 6., "sharp stripes under {name} #{i}: {mean}");
        max_mean = max_mean.max(mean);
        if name == "composer" {
            // A second blur island displaced upward by 20pt can pass the
            // corner check. The real search shadow may attenuate the pattern,
            // but must leave the stripes sharp across the whole strip.
            for above in [2., 6., 12., 19.] {
                let y = (top - above * scale) as u32;
                let start = (left + 22. * scale).ceil() as u32;
                let end = (left + w - 22. * scale) as u32;
                let sharp = (start..end).filter(|&x| contrast(x, y) > 90).count();
                ensure!(
                    sharp * 10 >= (end - start) as usize * 9,
                    "extra blur {above}pt above search: {sharp} sharp pixels of {}",
                    end - start
                );
            }
            // Just outside both curved ends the original pattern must
            // still be sharply visible. This catches rectangular masks.
            for x in [left + 3. * scale, left + w - 3. * scale] {
                let delta = contrast(x as u32, (top + 3. * scale) as u32);
                ensure!(
                    delta > 90,
                    "blur beyond search corner at {x}, delta {delta}"
                );
            }
        }
    }
    eprintln!("Stripe phase, highest control mean: {max_mean:.2}");
    check_card(root, win, cx)?;
    root.update(cx, |app, cx| {
        let g = &mut app.objects.graph;
        g.stripe_phase = None;
        (
            g.camera.origin,
            g.camera.scale,
            g.options,
            g.grid_fade,
            g.connecting,
            g.hover,
            g.link_drag,
        ) = saved;
        cx.notify();
    });
    win.draw(cx).clear(cx);
    Ok(())
}

// Compare the same card text in the header, in the fade and clear of it.
fn check_card(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let app = root.read(cx);
    let g = &app.objects.graph;
    let bounds = g.bounds.get();
    let header_bottom = bounds.top() + px(super::TOP_OVERLAP);
    let cutoff = bounds.top() + g.top_inset;
    let fade_end = bounds.top() + px(g.fit_area.min.y as f32);
    let buttons = [("object-modes", 1), ("object-filters", 0)]
        .into_iter()
        .map(|(group, index)| {
            app.appearance
                .observed_bounds(group, index)
                .context("missing object control")
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!((cutoff - buttons[0].bottom().max(buttons[1].bottom())).abs() < px(1.));
    let gap = buttons[1].left() - buttons[0].right();
    let test_transition = gap >= px(144.);
    let x = if test_transition {
        buttons[0].right() + gap / 2.
    } else {
        bounds.center().x
    };

    let scale = win.scale_factor();
    let (zoom, origin, labels, title) = root.update(cx, |app, cx| {
        let g = &mut app.objects.graph;
        g.stripe_phase = None;
        g.options.grid = true;
        g.connecting = None;
        let zoom = std::mem::replace(&mut g.camera.scale, 1.);
        let labels = std::mem::replace(&mut g.options.labels, false);
        cx.notify();
        (zoom, g.camera.origin, labels, g.cards[0].title.clone())
    });
    let mut peak_at = |y: Pixels, cx: &mut App| -> Result<u8> {
        let mut frame = |title: &'static str, cx: &mut App| {
            root.update(cx, |app, cx| {
                let g = &mut app.objects.graph;
                let center = g.local(point(x, y));
                let node = g.layout.as_ref().unwrap().nodes[0].pos;
                g.camera.origin = super::Pos::new(center.x - node.x, center.y - node.y);
                g.cards[0].title = title.into();
                cx.notify();
            });
            win.draw(cx).clear(cx);
            win.render_to_image()
        };
        let letters = frame("MMMMMMMMMMMM", cx)?;
        let blank = frame(" ", cx)?;
        let device = |x: Pixels| (f32::from(x) * scale).round() as u32;
        let mut delta = 0;
        for y in device(y - px(10.))..device(y + px(10.)) {
            for x in device(x - px(68.))..device(x + px(68.)) {
                delta = delta.max(letters.get_pixel(x, y)[0].abs_diff(blank.get_pixel(x, y)[0]));
            }
        }
        Ok(delta)
    };
    let hidden = peak_at(header_bottom - px(16.), cx);
    let transition = test_transition.then(|| {
        [
            header_bottom + (cutoff - header_bottom) * 0.4,
            cutoff - px(6.),
        ]
        .map(|y| peak_at(y, cx))
    });
    let full = peak_at(fade_end + px(16.), cx);
    root.update(cx, |app, cx| {
        let g = &mut app.objects.graph;
        g.camera.scale = zoom;
        g.camera.origin = origin;
        g.options.labels = labels;
        g.cards[0].title = title;
        cx.notify();
    });
    let (hidden, full) = (hidden?, full?);
    ensure!(
        hidden <= 2 && full > 60,
        "card ink in header {hidden}, below fade {full}"
    );
    if let Some([early, late]) = transition {
        let (early, late) = (early?, late?);
        ensure!(
            early > 8 && early < late && late < full,
            "card ink across toolbar gap {early} then {late}, below fade {full}"
        );
    }
    Ok(())
}
