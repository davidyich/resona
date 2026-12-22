//! Hidden renderer captures paired with rust/parity/sections.mjs.
use crate::{Language, Page, Phase, Profile, Resona, detail, settings};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, Bounds, EntityInputHandler, Focusable, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    time::Duration,
};

fn geometry(app: &Resona, screen: &str) -> Result<Value> {
    let mut controls = Vec::new();
    let mut include = |name, index| -> Result<()> {
        let b = app
            .appearance
            .observed_bounds(name, index)
            .with_context(|| format!("missing {name} #{index}"))?;
        controls.push([b.left(), b.top(), b.size.width, b.size.height].map(f32::from));
        Ok(())
    };
    match screen {
        "drawer" => {
            for index in 0..6 {
                include("sidebar-pages", index)?;
            }
            include("sidebar-nav", 2)?;
        }
        #[cfg(feature = "test-channel")]
        "testing" => {
            include("test-choice", 0)?;
            include("test-segments", 1)?;
            include("test-segments", 2)?;
            include("test-onboarding", 1)?;
            include("test-reset", 1)?;
        }
        "analysis" => {
            ensure!(
                app.appearance.observed_bounds("settings-tabs", 5).is_some()
                    && app.appearance.observed_bounds("settings-tabs", 6).is_some()
                        == cfg!(feature = "test-channel"),
                "wrong channel-specific tabs"
            );
            for name in [
                "analysis-provider",
                "analysis-model",
                "analysis-effort",
                "chat-provider",
                "chat-model",
                "chat-effort",
            ] {
                include(name, 0)?;
            }
        }
        "graph" | "options" => {
            for i in 0..5 {
                include(
                    if screen == "graph" {
                        "graph-actions"
                    } else {
                        "graph-options"
                    },
                    i,
                )?;
            }
        }
        "chat" | "source" => {
            for i in 2..4 {
                include("chat-actions", i)?;
            }
        }
        "distance" => {
            for i in 0..3 {
                include("display-options", i)?;
            }
        }
        "mentions" => (),
        _ => return Ok(Value::Null),
    }
    let clearance =
        (!matches!(screen, "analysis" | "testing")).then_some(f32::from(app.dock_clearance));
    Ok(json!({"controls": controls, "clearance": clearance}))
}

// The Windows CSS corrects a Segoe UI baseline. Verify Onest by its actual
// ink rather than shifting a second typeface by the same amount.
fn badge_metrics(frame: &image::RgbaImage, dark: bool) -> Result<Vec<[f32; 4]>> {
    let rows = if frame.width() == 1030 {
        &[(270, 400, 26), (80, 200, 226)][..]
    } else {
        &[(63, 245, 26)][..]
    };
    let mut measurements = vec![];
    for &(start, end, center) in rows {
        let (mut x0, mut x1, mut y0, mut y1) = (end, start, center + 16, center - 16);
        // The badge is the last coloured run. ClearType may also introduce
        // isolated blue pixels on the preceding label in the opaque build.
        for x in (start..end).rev() {
            let mut colored = false;
            for y in center - 16..center + 16 {
                let [r, _, b, _] = frame.get_pixel(x, y).0;
                if b.saturating_sub(r) > if dark { 4 } else { 12 } {
                    colored = true;
                    x0 = x0.min(x);
                    x1 = x1.max(x + 1);
                    y0 = y0.min(y);
                    y1 = y1.max(y + 1);
                }
            }
            if !colored && x1 > x0 {
                break;
            }
        }
        ensure!(x1 > x0 + 8 && y1 > y0, "missing beta badge at {center}");
        let (mut top, mut bottom) = (y1, y0);
        for y in y0..y1 {
            for x in x0 + 4..x1 - 4 {
                let r = frame.get_pixel(x, y)[0];
                if if dark { r > 160 } else { r < 115 } {
                    top = top.min(y);
                    bottom = bottom.max(y + 1);
                }
            }
        }
        ensure!(
            top > y0 && bottom < y1 && top < bottom,
            "missing or clipped badge ink"
        );
        measurements.push([
            (x1 - x0) as f32,
            (y1 - y0) as f32,
            (y0 + y1) as f32 / 2.,
            (top + bottom) as f32 / 2.,
        ]);
    }
    Ok(measurements)
}

fn compare_badges(output: &Path, file: &str, frame: &image::RgbaImage, dark: bool) -> Result<()> {
    let path = output
        .parent()
        .context("missing output root")?
        .join("reference")
        .join(file);
    if !path.exists() {
        return Ok(());
    }
    let expected = badge_metrics(&image::open(path)?.into_rgba8(), dark)?;
    let measured = badge_metrics(frame, dark)?;
    ensure!(measured.len() == expected.len());
    for (a, b) in measured.iter().zip(&expected) {
        ensure!(
            a[1] == b[1] && a[2] == b[2] && (a[0] - b[0]).abs() <= 1. && (a[3] - b[3]).abs() <= 1.,
            "{file}: badge width, height, center and ink, reference {b:?}, Onest {a:?}"
        );
    }
    Ok(())
}

fn compare_geometry(output: &Path, file: &str, measured: Value) -> Result<()> {
    if measured.is_null() {
        return Ok(());
    }
    let name = Path::new(file).with_extension("json");
    fs::write(output.join(&name), serde_json::to_vec(&measured)?)?;
    let reference = output
        .parent()
        .context("missing output root")?
        .join("reference");
    if !reference.exists() {
        return Ok(()); // A standalone -NativeOnly capture has no Electron measurements.
    }
    let expected: Value = serde_json::from_slice(&fs::read(reference.join(name))?)?;
    let controls =
        |value: &Value| serde_json::from_value::<Vec<[f64; 4]>>(value["controls"].clone());
    let (a, b) = (controls(&expected)?, controls(&measured)?);
    ensure!(a.len() == b.len(), "control count on {file} {a:?} vs {b:?}");
    let gaps = expected["headingGaps"].as_array();
    for (i, (a, b)) in a.iter().zip(&b).enumerate() {
        let mut target = *a;
        if file.contains("-analysis") || file.contains("-testing") {
            // 0.2.5 mixes 9 px and 16 px. The requested GPUI spacing
            // is 12 px after every heading, with or without a description.
            let group = expected["groupIndices"][i]
                .as_u64()
                .context("missing settings group")? as usize;
            for gap in gaps
                .and_then(|g| g.get(..=group))
                .context("missing settings gap")?
            {
                target[1] += 12. - gap.as_f64().context("invalid heading gap")?;
            }
        }
        ensure!(
            target.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.) && a[3] == b[3],
            "{file} control {i} Electron {a:?} target {target:?} GPUI {b:?}"
        );
    }
    ensure!(
        expected["clearance"].as_f64() == measured["clearance"].as_f64(),
        "{file} dock clearance Electron {} GPUI {}",
        expected["clearance"],
        measured["clearance"]
    );
    Ok(())
}

#[test]
#[ignore = "uses the staged Windows GPUI renderer and a temporary synthetic profile"]
fn native_sections() -> Result<()> {
    ensure!(
        (std::env::var("RESONA_SECTIONS_STABLE").as_deref() == Ok("1"))
            != cfg!(feature = "test-channel"),
        "wrong package channel for fixture"
    );
    let output =
        PathBuf::from(std::env::var_os("RESONA_PROBE_OUTPUT").context("missing output folder")?)
            .join("native");
    fs::create_dir_all(&output)?;
    let temp = tempfile::Builder::new()
        .prefix("resona-sections-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
        "--size=1030x748".into(),
    ];
    let mut profile = Profile::load_with_args(args)?;
    let fixture = Command::new("node")
        .args(["--import", "tsx", "../parity/sections.mjs", "--fixture"])
        .output()?;
    ensure!(
        fixture.status.success(),
        "{}",
        String::from_utf8_lossy(&fixture.stderr)
    );
    let mut fixture: Value = serde_json::from_slice(&fixture.stdout)?;
    let prefs = fixture["settings"].take();
    let glass = prefs["glass"] == true;
    ensure!(
        prefs["listen"] == false
            && prefs["cliEnabled"] == false
            && prefs["autoSync"] == false
            && prefs["recipes"] == json!([])
            && prefs["schedules"]["daily"]["enabled"] == false
            && prefs["schedules"]["weekly"]["enabled"] == false
    );
    profile.library.update_settings(prefs)?;
    for entry in fixture["entries"].as_array().unwrap() {
        profile
            .library
            .put(serde_json::from_value(entry.clone())?)?;
    }
    let id = profile.library.entries()[0].id.clone();
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        crate::editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                titlebar: None,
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
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            *out.borrow_mut() = Some(
                async {
                    let window: AnyWindowHandle = open.await?.into();
                    let root = window.update(cx, |v, _, _| {
                        v.downcast::<Resona>().ok().context("missing root")
                    })??;
                    let capture = async {
                        for lang in [Language::En, Language::Ru] {
                            for theme in ["light", "dark"] {
                                for (width, height) in [(1030, 748), (560, 410)] {
                                    let target = size(px(width as f32), px(height as f32));
                                    window.update(cx, |_, win, cx| {
                                        win.resize(target);
                                        root.update(cx, |app, cx| {
                                            app.lang = lang;
                                            app.save_setting(
                                                json!({"uiLanguage":lang.code(),"theme":theme}),
                                                cx,
                                            );
                                            app.chat.clear(cx);
                                            app.chat.active = false;
                                            app.search_open = false;
                                            app.current = Some(id.clone());
                                            app.page = Page::Library;
                                            app.tab = detail::Tab::Tasks;
                                            cx.notify();
                                        });
                                    })?;
                                    for _ in 0..50 {
                                        if window.update(cx, |_, win, _| {
                                            (win.viewport_size().width - target.width).abs()
                                                < px(2.)
                                                && (win.viewport_size().height - target.height)
                                                    .abs()
                                                    < px(2.)
                                        })? {
                                            break;
                                        }
                                        cx.background_executor()
                                            .timer(Duration::from_millis(10))
                                            .await;
                                    }
                                    for screen in [
                                        if width <= 780 { "drawer" } else { "folded" }, "tasks",
                                        "review", "objects", "graph", "options", "distance", "analysis", "data",
                                        #[cfg(feature = "test-channel")]
                                        "testing",
                                        "chat",
                                        "mentions", "source",
                                    ] {
                                        if std::env::var("RESONA_TESTING_ONLY").as_deref() == Ok("1") && screen != "testing" {
                                            continue;
                                        }
                                        window.update(cx, |_, win, cx| -> Result<()> {
                                            // Keep the hidden window independent of the actual
                                            // cursor position on the user's display.
                                            win.dispatch_event(
                                                gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                                    position: gpui::point(px(-10.), px(-10.)),
                                                    ..Default::default()
                                                }),
                                                cx,
                                            );
                                            if screen == "source" {
                                                ensure!(root.read(cx).mention_fixture_ready(&id, false), "missing active mention before Tab");
                                                ensure!(win.dispatch_keystroke(gpui::Keystroke::parse("tab")?, cx), "unhandled Tab");
                                                ensure!(root.read(cx).mention_fixture_ready(&id, true), "Tab did not attach the selected meeting");
                                            }
                                            if screen == "distance" {
                                                let b = root.read(cx).appearance.observed_bounds("graph-distance", 0)
                                                    .context("missing link distance control")?;
                                                win.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                                    position: b.center(), ..Default::default()
                                                }), cx);
                                                win.draw(cx).clear(cx);
                                                super::review::render_test::click(&root, "graph-distance", 0, win, cx)?;
                                            }
                                            root.update(cx, |app, cx| {
                                                match screen {
                                                    "drawer" | "folded" | "tasks" | "review" => {
                                                        app.current = (screen == "review").then(|| id.clone());
                                                        app.page = if screen == "tasks" { Page::Tasks } else { Page::Library };
                                                        app.drawer = screen == "drawer";
                                                        app.collapsed = screen == "folded";
                                                    }
                                                    "objects" | "graph" => {
                                                        app.current = None;
                                                        app.page = Page::Objects;
                                                        app.objects.graph_mode = screen == "graph";
                                                    }
                                                    "options" => {
                                                        app.objects.dialog = Some(super::Dialog::Graph);
                                                    }
                                                    #[cfg(feature = "test-channel")]
                                                    "testing" => {
                                                        app.current = None;
                                                        app.page = Page::Settings;
                                                        app.settings_tab = settings::Tab::Testing;
                                                    }
                                                    "analysis" | "data" => {
                                                        app.escape_appearance(cx);
                                                        app.objects.dialog = None;
                                                        app.page = Page::Settings;
                                                        app.settings_tab = if screen == "analysis" {
                                                            settings::Tab::Analysis
                                                        } else {
                                                            settings::Tab::Data
                                                        };
                                                    }
                                                    "chat" | "mentions" => {
                                                        app.current = None;
                                                        app.page = Page::Library;
                                                        app.search_open = true;
                                                        app.chat.active = true;
                                                        app.chat.field.update(cx, |field, cx| {
                                                            field.focus_handle(cx).focus(win, cx);
                                                            if screen == "mentions" {
                                                                field.replace_text_in_range(
                                                                    Some(0..0),
                                                                    "@",
                                                                    win,
                                                                    cx,
                                                                );
                                                            } else {
                                                                field.set_value(String::new(), cx);
                                                                field.place_caret(0, win, cx);
                                                            }
                                                        });
                                                    }
                                                    _ => (),
                                                }
                                                cx.notify();
                                            });
                                            win.refresh();
                                            Ok(())
                                        })??;
                                        // The mention catalog is built on a worker and can finish
                                        // after the 120 ms page reveal and 210 ms dock resize.
                                        for i in 0..60 {
                                            cx.background_executor()
                                                .timer(Duration::from_millis(32))
                                                .await;
                                            let ready = window.update(cx, |_, win, cx| {
                                                win.simulate_next_frame(cx);
                                                win.draw(cx).clear(cx);
                                                let app = root.read(cx);
                                                if i == 59 {
                                                    eprintln!("{} opacity {} open {} target {}",app.mention_fixture_status(cx,win), app.motion.opacity, app.motion.openness, app.search_open);
                                                }
                                                (screen != "mentions" || app.mention_fixture_ready(&id,false))
                                                    && app.motion.opacity == 1.
                                                    && app.motion.openness == if app.search_open { 1. } else { 0. }
                                            })?;
                                            // The rail takes 245 ms on a wide window and the drawer
                                            // takes 170 ms. Capture their settled layout on both sides.
                                            let min_frames = if matches!(screen, "drawer" | "folded" | "tasks") { 9 } else { 2 };
                                            if ready && i >= min_frames { break; }
                                            ensure!(i < 59, "screen not ready on {screen} {} {width} {theme}", lang.code());
                                        }
                                        let (frame, measured) = window.update(cx, |_, win, cx| {
                                            ensure!(
                                                !resona_platform::visible(win),
                                                "probe must remain hidden"
                                            );
                                            ensure!(
                                                (win.viewport_size().width - target.width).abs()
                                                    < px(2.)
                                                    && (win.viewport_size().height - target.height)
                                                        .abs()
                                                        < px(2.)
                                            );
                                            win.draw(cx).clear(cx);
                                            ensure!(
                                                root.read(cx).palette.glass == glass,
                                                "requested transparency unavailable"
                                            );
                                            let frame = win.render_to_image()?;
                                            if screen == "distance" {
                                                ensure!(matches!(root.read(cx).objects.dialog,Some(super::Dialog::Graph)), "graph closed");
                                            }
                                            if screen == "graph" && glass {
                                                super::graph::check_grid(&root, win, cx)?;
                                            }
                                            if matches!(screen, "chat" | "source" | "mentions") {
                                                let inset = px(if height <= 490 { 38. } else { 42. });
                                                let composer = root.read(cx).dock_clearance - inset;
                                                let expected = if screen == "source" { 94. } else { 44. };
                                                ensure!((composer - px(expected)).abs() <= px(1.), "composer height {composer:?} on {screen}");
                                            }
                                            if screen == "analysis" {
                                                let app = root.read(cx);
                                                let sample = |name| -> Result<_> {
                                                    let b = app.appearance.observed_bounds(name, 0)
                                                        .context("missing provider control")?;
                                                    let scale = win.scale_factor();
                                                    let y = (f32::from(b.top() + px(8.)) * scale) as u32;
                                                    let read = |delta| {
                                                        let x = (f32::from(b.left() + px(delta)) * scale) as u32;
                                                        frame.get_pixel(x, y).0
                                                    };
                                                    Ok((read(8.), read(-6.)))
                                                };
                                                let (active, group) = sample("analysis-provider")?;
                                                let (disabled, _) = sample("analysis-effort")?;
                                                if glass {
                                                    ensure!(active[3] < 255, "opaque field {active:?}");
                                                    ensure!(active[0].abs_diff(group[0]) > disabled[0].abs_diff(group[0]),
                                                        "disabled picker must be subtler than active field: {active:?} / {group:?} / {disabled:?}");
                                                } else if theme == "light" {
                                                    ensure!(active == [255;4], "field should be white {active:?}");
                                                }
                                            }
                                            anyhow::Ok((frame, geometry(root.read(cx), screen)?))
                                        })??;
                                        let filename = format!(
                                            "{}-{theme}-{width}x{height}-{screen}{}.png",
                                            lang.code(),
                                            if glass { "-glass" } else { "" }
                                        );
                                        frame.save(output.join(&filename))?;
                                        if screen == "graph" {
                                            compare_badges(&output,&filename,&frame,theme=="dark")?;
                                        }
                                        compare_geometry(&output, &filename, measured)?;
                                        #[cfg(feature = "test-channel")]
                                        if screen == "testing" {
                                            window.update(cx, |_, win, cx| {
                                                exercise_testing(&root, win, cx)
                                            })??;
                                        }
                                    }
                                    if std::env::var("RESONA_SECTIONS_QUICK").as_deref() == Ok("1")
                                    {
                                        return anyhow::Ok(());
                                    }
                                }
                            }
                        }
                        anyhow::Ok(())
                    }
                    .await;
                    window.update(cx, |_, win, _| win.remove_window())?;
                    capture
                }
                .await,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing GPUI result")?
}

#[cfg(feature = "test-channel")]
fn exercise_testing(
    root: &gpui::Entity<Resona>,
    win: &mut gpui::Window,
    cx: &mut gpui::App,
) -> Result<()> {
    use super::review::render_test::click;
    let has_open = |cx: &gpui::App| {
        root.read(cx)
            .appearance
            .observed_bounds("test-choice", 1)
            .is_some()
    };
    let has_dialog = |cx: &mut gpui::App| root.update(cx, |app, cx| app.test_dialog(cx).is_some());
    ensure!(!has_open(cx));
    click(root, "test-segments", 2, win, cx)?;
    ensure!(
        has_open(cx) && !root.read(cx).profile.using_original(),
        "selection alone must not open another library"
    );
    root.read(cx)
        .appearance
        .check_controls("test-choice", win, 34., 2)?;
    click(root, "settings-tabs", 5, win, cx)?;
    click(root, "settings-tabs", 6, win, cx)?;
    ensure!(!has_open(cx), "stale selection after tab change");
    for action in ["test-onboarding", "test-reset"] {
        let visible_bottom = win.viewport_size().height - px(46.);
        let bottom = |cx: &gpui::App| {
            root.read(cx)
                .appearance
                .observed_bounds(action, 1)
                .map(|b| b.bottom())
                .context("missing Test action")
        };
        if bottom(cx)? > visible_bottom {
            // At 560 × 410 the last row starts behind the status fade.
            root.read(cx).focus.clone().focus(win, cx);
            win.dispatch_keystroke(gpui::Keystroke::parse("end")?, cx);
            win.draw(cx).clear(cx);
            ensure!(
                bottom(cx)? <= visible_bottom,
                "{action} stayed under the status fade"
            );
        }
        click(root, action, 1, win, cx)?;
        ensure!(has_dialog(cx), "{action} skipped its confirmation");
        win.dispatch_keystroke(gpui::Keystroke::parse("escape")?, cx);
        win.draw(cx).clear(cx);
        ensure!(!has_dialog(cx) && root.read(cx).page == Page::Settings);
    }
    Ok(())
}
