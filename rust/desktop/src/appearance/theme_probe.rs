//! Exercise the real GPU renderer without activating a window or loading a
//! user's profile. Built only for local debug Test clients with gpu-probe.
use super::{ACCENTS, Palette, Profile, palette};
use anyhow::{Context as _, Result, ensure};
use gpui::{prelude::*, *};
use image::RgbaImage;
use serde_json::json;
use std::{io::Write, path::PathBuf, time::Duration};

const WIDTH: f32 = 720.;
const HEIGHT: f32 = 120.;
const ROLES: [&str; 10] = [
    "primary",
    "secondary",
    "disabled-primary",
    "disabled-secondary",
    "danger",
    "select",
    "suggestions",
    "tab",
    "selected",
    "switch",
];

struct Controls(Palette, Option<bool>);

impl Controls {
    // Exercise the real reduced-motion path without changing OS preferences.
    fn switches(&self, on: bool) -> Div {
        let mut root = div().size_full().relative();
        for row in 0..2 {
            let surface = if row == 0 { black() } else { white() };
            let mut strip = div()
                .absolute()
                .left_0()
                .top(px(row as f32 * 60.))
                .w_full()
                .h(px(60.))
                .bg(surface);
            for (i, color) in ACCENTS.iter().enumerate() {
                let mut palette = self.0;
                palette.accent = rgb(if palette.ink.l > 0.5 {
                    color.dark
                } else {
                    color.light
                })
                .into();
                let x = px(i as f32 * 120.);
                let cell = div()
                    .id(("switch-pair", row * 6 + i))
                    .absolute()
                    .left(x)
                    .top(px(13.))
                    .flex()
                    .gap(px(12.))
                    .px(px(12.))
                    .child(palette.switch_with_motion("live", "Enabled", on, true, true))
                    .child(palette.switch_with_motion("locked", "Disabled", on, false, true));
                strip = strip.child(cell);
            }
            root = root.child(strip);
        }
        root
    }
}

fn origin(i: usize) -> (f32, f32) {
    (12. + (i % 5) as f32 * 141., 16. + (i / 5) as f32 * 54.)
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(on) = self.1 {
            return self.switches(on);
        }
        let p = self.0;
        let mut root = div()
            .relative()
            .size_full()
            .bg(p.bg)
            .text_color(p.ink)
            .font_family(crate::style::FONT)
            .child(div().absolute().inset(px(4.)).rounded(px(18.)).bg(p.panel));
        for (i, label) in [
            "Сохранить",
            "Отменить",
            "Сохранить",
            "Отменить",
            "Удалить",
            "Все типы",
            "Предложения",
            "Лента",
            "Граф",
            "Включить",
        ]
        .into_iter()
        .enumerate()
        {
            let (x, y) = origin(i);
            let button = p.control(ROLES[i], label).child(label);
            let button = match i {
                0 | 2 => p.primary(button, i == 0),
                1 | 3 => p.secondary_action(button, i == 1),
                4 => p.action_fill(button, true, true),
                5 => p.setting_surface(
                    button
                        .role(Role::ComboBox)
                        .child(crate::style::icon(
                            include_bytes!("../../art/ChevronDown.svg"),
                            14.,
                        ))
                        .hover(|s| s.bg(p.field_hover())),
                ),
                6 => p.accent_secondary(button, true),
                7 | 8 => {
                    let (fill, hover) = p.object_toolbar_fills(i == 8);
                    button.bg(fill).hover(|s| s.bg(hover))
                }
                _ => p.switch_face("switch", label, true, true),
            };
            root = root.child(
                button
                    .absolute()
                    .top(px(y))
                    .left(px(x))
                    .h(px(crate::settings::ACTION_HEIGHT))
                    .when(i != 9, |d| d.w(px(130.))),
            );
        }
        root
    }
}

fn capture(win: &mut Window, cx: &mut App, x: f32, y: f32) -> Result<RgbaImage> {
    ensure!(
        !resona_platform::visible(win),
        "control fixture must stay hidden"
    );
    win.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
    // Hidden windows do not have a display link.
    std::thread::sleep(Duration::from_millis(170));
    win.draw(cx).clear(cx);
    win.render_to_image()
}

fn luminance(color: [u8; 4]) -> f64 {
    let channel = |byte: u8| {
        let x = byte as f64 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2])
}

fn sample(image: &RgbaImage, i: usize) -> ([u8; 4], f64) {
    let (x, y) = origin(i);
    let scale = image.width() as f32 / WIDTH;
    let dx = |v: f32| ((x + v) * scale).round() as u32;
    let dy = |v: f32| ((y + v) * scale).round() as u32;
    let fill = image.get_pixel(dx(9.), dy(17.)).0;
    let base = luminance(fill) + 0.05;
    let mut peak = 1_f64;
    let end = if i == 9 { 40. } else { 114. };
    for y in dy(7.)..dy(27.) {
        for x in dx(16.)..dx(end) {
            let ink = luminance(image.get_pixel(x, y).0) + 0.05;
            peak = peak.max(ink.max(base) / ink.min(base));
        }
    }
    (fill, peak)
}

fn check(win: &mut Window, cx: &mut App, output: &std::path::Path) -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let launch =
        crate::profile::Launch::parse([format!("--user-data-dir={}", scratch.path().display())])?;
    let mut profile = Profile::open(launch, None)?;
    let controls = win
        .root::<Controls>()
        .flatten()
        .context("missing controls")?;
    if std::env::var_os("RESONA_PROBE_SWITCHES_ONLY").is_some() {
        for dark in [false, true] {
            for glass in [false, true] {
                for on in [false, true] {
                    let mut palette = Palette::new(dark);
                    if glass {
                        palette = palette.with_glass();
                    }
                    controls.update(cx, |v, cx| {
                        v.0 = palette;
                        v.1 = Some(on);
                        cx.notify();
                    });
                    win.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: point(px(2.), px(2.)),
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                    let frame = win.render_to_image()?;
                    let scale = frame.width() as f32 / WIDTH;
                    let prefix = format!("dark-{dark}-glass-{glass}-on-{on}");
                    frame.save(output.join(format!("{prefix}.png")))?;
                    let hover = capture(win, cx, 86., 30.)?;
                    let mut minimum = f64::INFINITY;
                    for row in [30., 90.] {
                        for i in 0..6 {
                            let x = 12. + 120. * i as f32;
                            let pixel = |frame: &RgbaImage, dx: f32| {
                                frame
                                    .get_pixel(((x + dx) * scale) as u32, (row * scale) as u32)
                                    .0
                            };
                            let (knob, track) = if on { (30., 10.) } else { (12., 32.) };
                            let a = luminance(pixel(&frame, knob)) + 0.05;
                            let b = luminance(pixel(&frame, track)) + 0.05;
                            minimum = minimum.min(a.max(b) / a.min(b));
                            ensure!(
                                pixel(&frame, 54. + track) == pixel(&hover, 54. + track),
                                "disabled hover changed"
                            );
                        }
                    }
                    eprintln!(
                        "{prefix} first frame min contrast {minimum:.3}, disabled hover stable"
                    );
                    ensure!(minimum >= 3., "switch contrast too low");
                }
            }
        }
        return Ok(());
    }
    let mut report = std::fs::File::create(output.join("matrix.csv"))?;
    writeln!(
        report,
        "theme,system,glass,accent,role,idle,hover,contrast_idle,contrast_hover,passed"
    )?;
    let mut failures = 0;
    for (theme, os, dark) in [
        ("light", "dark", false),
        ("dark", "light", true),
        ("system", "light", false),
        ("system", "dark", true),
    ] {
        for glass in [false, true] {
            for accent in &ACCENTS {
                profile
                    .library
                    .update_settings(json!({"theme":theme,"glass":glass,"accent":accent.id}))?;
                let mut p = palette(
                    &profile,
                    if os == "dark" {
                        WindowAppearance::Dark
                    } else {
                        WindowAppearance::Light
                    },
                );
                ensure!(
                    (p.ink.l > 0.5) == dark
                        && p.accent
                            == Hsla::from(rgb(if dark { accent.dark } else { accent.light }))
                );
                if glass {
                    p = p.with_glass();
                }
                controls.update(cx, |v, cx| {
                    v.0 = p;
                    cx.notify();
                });
                win.refresh();
                win.draw(cx).clear(cx);
                let name = format!("{theme}-{os}-{glass}-{}", accent.id);
                let idle = capture(win, cx, 2., 2.)?;
                let scale = idle.width() as f32 / WIDTH;
                ensure!(
                    scale >= 1. && (idle.height() as f32 - HEIGHT * scale).abs() < 2.,
                    "unexpected viewport {:?}",
                    idle.dimensions()
                );
                // Each hover tile is from a real pointer move to that target.
                let mut pair = RgbaImage::new(idle.width(), idle.height() * 2);
                image::imageops::replace(&mut pair, &idle, 0, 0);
                for (i, role) in ROLES.iter().enumerate() {
                    let (x, y) = origin(i);
                    let hover = capture(win, cx, x + 20., y + 17.)?;
                    let (a, c1) = sample(&idle, i);
                    let (b, c2) = sample(&hover, i);
                    let disabled = matches!(i, 2 | 3);
                    let pass = (if disabled { a == b } else { a != b })
                        && c1.min(c2) >= if disabled || i == 9 { 3. } else { 4.5 };
                    failures += usize::from(!pass);
                    let hex = |c: [u8; 4]| format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                    writeln!(
                        report,
                        "{theme},{os},{glass},{},{role},{},{},{c1:.3},{c2:.3},{pass}",
                        accent.id,
                        hex(a),
                        hex(b)
                    )?;
                    let x0 = if i % 5 == 0 {
                        0
                    } else {
                        ((x - 6.) * scale).round() as u32
                    };
                    let x1 = if i % 5 == 4 {
                        idle.width()
                    } else {
                        ((x + 135.) * scale).round() as u32
                    };
                    let y0 = if i < 5 { 0 } else { idle.height() / 2 };
                    let tile =
                        image::imageops::crop_imm(&hover, x0, y0, x1 - x0, idle.height() / 2);
                    image::imageops::replace(
                        &mut pair,
                        &*tile,
                        x0.into(),
                        (idle.height() + y0).into(),
                    );
                }
                pair.save(output.join(format!("{name}.png")))?;
                eprintln!("{name} checked");
            }
        }
    }
    ensure!(failures == 0, "{failures} control state pairs failed");
    Ok(())
}

pub(crate) fn run() -> Result<()> {
    let output = PathBuf::from(
        std::env::var_os("RESONA_PROBE_OUTPUT").context("provide a fresh output directory")?,
    );
    ensure!(
        output.is_dir() && !output.join("matrix.csv").exists(),
        "expected a fresh probe directory"
    );
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        let viewport = size(px(WIDTH), px(HEIGHT));
        let open = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, viewport, cx))),
                titlebar: None,
                show: false,
                focus: false,
                is_resizable: false,
                kind: WindowKind::PopUp,
                ..Default::default()
            },
            |_, cx| cx.new(|_| Controls(Palette::new(false), None)),
        );
        cx.spawn(async move |cx| {
            let outcome = async {
                let handle: AnyWindowHandle = open.await?.into();
                handle.update(cx, |_, win, _| win.resize(viewport))?;
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                handle.update(cx, |_, win, cx| check(win, cx, &output))??;
                anyhow::Ok(())
            }
            .await;
            if let Err(error) = outcome {
                eprintln!("Control probe failed: {error:#}");
                std::process::exit(1);
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    Ok(())
}
