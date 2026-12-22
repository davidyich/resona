// Run on an Apple Silicon Mac with node rust/tools/package-mac.mjs Test --test-metal.
// All input is synthetic. Read back only an offscreen GPUI texture.
use super::{
    Bounds, ContentMask, DevicePixels, MetalRenderer, Result, RgbaImage, ScaledPixels, Scene, size,
};
use anyhow::Context as _;
use gpui::{
    Background, BorderStyle, Corners, FontId, GlyphId, MonochromeSprite, PlatformAtlas, Quad,
    RenderGlyphParams, SpriteAnimationId, TransformationMatrix, black, linear_color_stop,
    linear_gradient, point, px, white,
};
use std::borrow::Cow;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<ScaledPixels> {
    Bounds::new(
        point(ScaledPixels(x), ScaledPixels(y)),
        size(ScaledPixels(w), ScaledPixels(h)),
    )
}

fn quad(bounds: Bounds<ScaledPixels>, fill: impl Into<Background>) -> Quad {
    Quad {
        bounds,
        content_mask: ContentMask { bounds },
        background: fill.into(),
        ..Default::default()
    }
}

fn effect(bounds: Bounds<ScaledPixels>, code: u32, scale: f32) -> Quad {
    let tint = black().opacity(0.001);
    quad(
        bounds,
        linear_gradient(
            1024. + code as f32,
            linear_color_stop(tint, 0.),
            linear_color_stop(tint, scale),
        ),
    )
}

fn paint(renderer: &mut MetalRenderer, scene: &mut Scene) -> Result<RgbaImage> {
    scene.finish();
    renderer.render_scene_to_image(scene, size(DevicePixels(256), DevicePixels(160)))
}

fn close(got: u8, unit: f32, tolerance: u8) {
    let want = (255. * unit).round() as u8;
    assert!(got.abs_diff(want) <= tolerance, "{got} vs {want}");
}

#[test]
fn glyphs_paint_over_earlier_opaque_quads_and_under_later_ones() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    let key = RenderGlyphParams {
        font_id: FontId(0),
        glyph_id: GlyphId(1),
        font_size: px(16.),
        subpixel_variant: point(0, 0),
        scale_factor: 1.,
        is_emoji: false,
        subpixel_rendering: false,
        dilation: 0,
    };
    let tile = renderer
        .sprite_atlas
        .get_or_insert_with(key.into(), &mut || {
            Ok(Some((
                size(DevicePixels(16), DevicePixels(16)),
                Cow::Borrowed(&[255; 256]),
            )))
        })?
        .context("uploading the glyph mask")?;
    let mut scene = Scene::default();
    let background = rect(0., 0., 256., 160.);
    let glyph = |x, y| MonochromeSprite {
        order: 0,
        animation: SpriteAnimationId::NONE,
        tile,
        bounds: rect(x, y, 16., 16.),
        content_mask: ContentMask { bounds: background },
        color: black(),
        transformation: TransformationMatrix::unit(),
    };
    scene.insert_primitive(quad(background, white()));
    scene.insert_primitive(glyph(20., 24.));
    scene.insert_primitive(quad(rect(28., 24., 16., 16.), white()));
    scene.insert_primitive(quad(rect(20., 48., 24., 24.), white()));
    // Three quads put the last batch at the original depth range boundary.
    scene.insert_primitive(glyph(22., 50.));
    let image = paint(&mut renderer, &mut scene)?;
    assert_eq!(image.get_pixel(24, 28).0, [0, 0, 0, 255]);
    assert_eq!(image.get_pixel(32, 28).0, [255; 4]);
    assert_eq!(image.get_pixel(26, 54).0, [0, 0, 0, 255]);
    Ok(())
}

#[test]
fn edge_directions_stops_and_premultiplied_alpha() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    renderer.opaque = false;
    let bounds = rect(10., 10., 100., 100.);
    for code in 202..=208 {
        let mut scene = Scene::default();
        scene.insert_primitive(effect(bounds, 201, 2.));
        // Opaque foreground must not appear in the earlier snapshot.
        scene.insert_primitive(quad(bounds, white()));
        scene.insert_primitive(effect(bounds, code, 2.));
        let image = paint(&mut renderer, &mut scene)?;
        assert_eq!(image.get_pixel(9, 10).0, [0; 4]);
        for (i, k) in match code {
            206 | 207 => vec![(14, 0.05), (30, 0.22), (50, 0.50), (70, 0.78), (86, 0.95)],
            208 => vec![(22, 0.10), (50, 0.50), (78, 0.90)],
            _ => vec![(10, 0.10), (45, 0.45), (90, 0.90)],
        } {
            let at = if matches!(code, 203 | 205 | 207) {
                109 - i
            } else {
                10 + i
            };
            let (x, y) = if matches!(code, 204 | 205) {
                (at, 40)
            } else {
                (40, at)
            };
            for value in image.get_pixel(x, y).0 {
                close(value, k, 4);
            }
        }
    }
    Ok(())
}

#[test]
fn disjoint_and_nested_captures_preserve_paint_order() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    let mut scene = Scene::default();
    let a = rect(0., 0., 101., 101.);
    let b = rect(120., 0., 101., 101.);
    scene.insert_primitive(quad(a, white()));
    scene.insert_primitive(effect(a, 201, 1.));
    scene.insert_primitive(effect(a, 201, 1.));
    scene.insert_primitive(effect(b, 201, 1.));
    scene.insert_primitive(quad(a, black()));
    scene.insert_primitive(quad(b, white()));
    scene.insert_primitive(effect(a, 202, 1.));
    scene.insert_primitive(effect(a, 204, 1.));
    scene.insert_primitive(effect(b, 203, 1.));
    let image = paint(&mut renderer, &mut scene)?;
    close(image.get_pixel(50, 50).0[0], 0.75, 2);
    close(image.get_pixel(150, 25).0[0], 0.75, 2);
    Ok(())
}

#[test]
fn search_shadow_stays_outside_the_unshifted_rounded_background() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    for scale in [1., 2.] {
        let screen = rect(0., 0., 256., 160.);
        let element_bounds = rect(48., 24., 160., 96.);
        let mut scene = Scene::default();
        scene.insert_primitive(quad(screen, white()));
        let mut card = effect(element_bounds, 28, scale);
        let corners = Corners::all(ScaledPixels(24.));
        card.corner_radii = corners;
        scene.insert_primitive(card);
        scene.insert_primitive(gpui::Shadow {
            order: 0,
            blur_radius: ScaledPixels(6.),
            bounds: rect(30., 16., 196., 132.),
            corner_radii: Corners::default(),
            content_mask: ContentMask { bounds: screen },
            color: black().opacity(0.5),
            element_bounds,
            shape_bounds: rect(48., 34., 160., 96.),
            shape_corner_radii: corners,
            inset: false.into(),
            pad: 0,
        });
        let image = paint(&mut renderer, &mut scene)?;
        for (x, y) in [(128, 72), (128, 117), (60, 106)] {
            close(image.get_pixel(x, y).0[0], 1., 2);
        }
        // The shifted shadow remains visible below the face and just
        // outside its curved corner, still inside the bounding rectangle.
        for (x, y) in [(128, 125), (52, 116)] {
            assert!(
                image.get_pixel(x, y).0[0] < 242,
                "missing shadow at {x},{y}"
            );
        }
    }
    Ok(())
}

#[test]
fn blur_spreads_a_step_inside_the_rounded_clip_on_both_scales() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    for scale in [1., 2.] {
        let mut adjacent = Vec::new();
        for code in [8, 14, 28] {
            let mut scene = Scene::default();
            scene.insert_primitive(quad(rect(0., 0., 128., 160.), white()));
            let mut surface = effect(rect(96., 0., 128., 160.), code, scale);
            surface.corner_radii = Corners::all(ScaledPixels(32.));
            surface.content_mask.bounds = rect(96., 0., 128., 152.);
            scene.insert_primitive(surface);
            let image = paint(&mut renderer, &mut scene)?;
            assert_eq!(image.get_pixel(96, 0).0, [255; 4]);
            assert_eq!(image.get_pixel(128, 155).0, [0, 0, 0, 255]);
            let center = image.get_pixel(128, 80).0;
            assert!(
                center[0] > 80 && center[0] < 170 && center[3] == 255,
                "{center:?}"
            );
            adjacent.push(image.get_pixel(148, 80).0[0]);
        }
        assert!(
            adjacent[2] > adjacent[0] + 15
                && adjacent[0] < adjacent[1]
                && adjacent[1] < adjacent[2],
            "{adjacent:?}"
        );
    }
    Ok(())
}

#[test]
fn entering_panel_blends_the_filter_with_the_unmodified_scene() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    for scale in [1., 2.] {
        let mut samples = Vec::new();
        for opacity in [0., 0.5, 1.] {
            let mut scene = Scene::default();
            scene.insert_primitive(quad(rect(0., 0., 128., 160.), white()));
            let tint = black().opacity(0.001);
            scene.insert_primitive(quad(
                rect(64., 0., 128., 160.),
                linear_gradient(
                    1024. + 28.,
                    linear_color_stop(tint, opacity - 1.),
                    linear_color_stop(tint, scale),
                ),
            ));
            samples.push(paint(&mut renderer, &mut scene)?.get_pixel(128, 80)[0]);
        }
        assert_eq!(samples[0], 0);
        assert!(samples[2] > 80, "{samples:?}");
        assert!(samples[1].abs_diff(samples[2] / 2) <= 3, "{samples:?}");
    }
    Ok(())
}

#[test]
fn modal_blur_has_no_horizontal_bands() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    for scale in [1., 2.] {
        let mut scene = Scene::default();
        let bounds = rect(0., 0., 256., 160.);
        scene.insert_primitive(quad(bounds, black()));
        // The middle of each stripe is far enough from the other stripe
        // to compare the horizontal and vertical filter profiles directly.
        scene.insert_primitive(quad(rect(0., 80., 128., 8. * scale), white()));
        scene.insert_primitive(quad(rect(192., 0., 8. * scale, 160.), white()));
        scene.insert_primitive(effect(bounds, 8, scale));
        let image = paint(&mut renderer, &mut scene)?;
        let sample = |x, y| i32::from(image.get_pixel(x, y)[0]);
        let profile: Vec<_> = (52..116).map(|y| sample(48, y)).collect();
        assert!(profile[32] > 50 && profile[32] < 145, "{profile:?}");
        for (i, v) in profile.windows(3).enumerate() {
            assert!((v[0] - 2 * v[1] + v[2]).abs() <= 5, "{scale}x: {profile:?}");
            let horizontal = sample(192 + i as u32 + 1 - 28, 80);
            assert!(
                (v[1] - horizontal).abs() <= 5,
                "{scale}x at {i}: {v:?} vs {horizontal}"
            );
        }
    }
    Ok(())
}

#[test]
fn odd_width_blur_is_independent_of_stripe_phase() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    for (x, width) in [(12., 93.), (164., 87.)] {
        let mut frames = Vec::new();
        for phase in [0, 1] {
            let mut scene = Scene::default();
            for i in 0..64 {
                let color = if i % 2 == phase { white() } else { black() };
                scene.insert_primitive(quad(rect(4. * i as f32, 0., 4., 160.), color));
            }
            scene.insert_primitive(effect(rect(x, 64., width, 34.), 28, 1.));
            frames.push(paint(&mut renderer, &mut scene)?);
        }
        let delta = |x, y| frames[0].get_pixel(x, y)[0].abs_diff(frames[1].get_pixel(x, y)[0]);
        assert!(delta(120, 23) > 160);
        for i in (x as u32 + 9)..((x + width) as u32 - 9) {
            assert!(delta(i, 80) < 6, "stripe contrast at {i}: {}", delta(i, 80));
        }
    }
    Ok(())
}

fn dock_edge(bounds: Bounds<ScaledPixels>) -> Quad {
    let tint = black().opacity(0.);
    let mut dock = quad(
        bounds,
        linear_gradient(
            180.,
            linear_color_stop(tint, 0.),
            linear_color_stop(tint, 1.),
        ),
    );
    dock.border_style = BorderStyle::Dashed;
    dock.border_color = tint;
    dock
}

#[test]
fn search_blur_never_leaves_a_second_capsule_above_the_dock() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    renderer.opaque = false;
    for scale in [1., 2.] {
        let target = size(
            DevicePixels((352. * scale) as i32),
            DevicePixels((160. * scale) as i32),
        );
        let mut frame = |top: f32, visible: bool| -> Result<RgbaImage> {
            let mut scene = Scene::default();
            for i in 0..88 {
                let color = if i % 2 == 0 { black() } else { white() };
                scene.insert_primitive(quad(
                    rect(4. * i as f32 * scale, 0., 4. * scale, 160. * scale),
                    color,
                ));
            }
            scene.insert_primitive(dock_edge(rect(
                0.,
                (top + 6.) * scale,
                352. * scale,
                56. * scale,
            )));
            if visible {
                let mut pill = effect(
                    rect(34. * scale, top * scale, 284. * scale, 44. * scale),
                    28,
                    scale,
                );
                pill.corner_radii = Corners::all(ScaledPixels(22. * scale));
                scene.insert_primitive(pill);
            }
            scene.finish();
            renderer.render_scene_to_image(&scene, target)
        };
        // Move the search field down by 20pt, the height of the duplicate
        // strip reported on Retina. Compare with the same scroll fade alone.
        let baseline = frame(60., false)?;
        let _ = frame(40., true)?;
        let actual = frame(60., true)?;
        for (x, y, pixel) in actual.enumerate_pixels() {
            let dx = ((x as f32 + 0.5) / scale - 176.).abs();
            let dy = (y as f32 + 0.5) / scale - 82.;
            if (dx - 120.).max(0.).hypot(dy) > 23. {
                assert_eq!(
                    pixel,
                    baseline.get_pixel(x, y),
                    "stray blur at {x},{y} ({scale}x)"
                );
            }
        }
        let sample = |x: f32| actual.get_pixel((x * scale) as u32, (70. * scale) as u32)[0];
        assert!(
            sample(174.).abs_diff(sample(178.)) < 12,
            "search background is sharp"
        );
    }
    Ok(())
}

#[test]
fn dock_reveals_transparency_at_measured_offsets() -> Result<()> {
    let mut renderer = MetalRenderer::new_headless(Default::default())?;
    renderer.opaque = false;
    let mut scene = Scene::default();
    scene.insert_primitive(quad(rect(0., 0., 256., 160.), white()));
    scene.insert_primitive(dock_edge(rect(0., 46., 256., 56.)));
    let image = paint(&mut renderer, &mut scene)?;
    for (offset, opacity) in [
        (5, 1.),
        (14, 0.96),
        (25, 0.75),
        (40, 0.35),
        (54, 0.08),
        (61, 0.005),
    ] {
        for component in image.get_pixel(100, 40 + offset).0 {
            close(component, opacity, 4);
        }
    }
    Ok(())
}
