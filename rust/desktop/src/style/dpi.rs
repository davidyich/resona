//! GPUI's test-only scale override, real DirectWrite + hidden D3D11.
//! See tools/dpi.ps1 for the isolated AccessKit instrumentation.
use super::{FONT, Language};
use crate::{Page, Profile, Resona, editor, help::Help, settings::Tab, setup::Phase};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, FontWeight, KeyDownEvent, KeyUpEvent, Keystroke,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, TextRun, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, font, point,
    prelude::*, px, size, white,
};
use image::RgbaImage;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

#[test]
#[ignore = "requires a hidden Windows D3D11 surface and tools/dpi.ps1"]
fn hidden_dpi() -> Result<()> {
    let output = PathBuf::from(std::env::var_os("RESONA_DPI_PROBE").context("Run tools/dpi.ps1")?);
    ensure!(output.is_dir() && output.read_dir()?.next().is_none());
    let temp = tempfile::Builder::new().prefix("resona-dpi-").tempdir()?;
    let mut profile = Profile::load_with_args([
        format!("--user-data-dir={}", temp.path().display()),
        "--size=560x410".into(),
        "--lang=ru".into(),
    ])?;
    profile
        .library
        .update_settings(json!({"listen":false,"glass":false,"cliEnabled":false,
        "autoTranscribe":false,"autoSync":false,"autoIndex":false,"assistantEnabled":false,
        "meetingsEnabled":true,"voiceNotesEnabled":true,"pinned":true,"showTasks":true}))?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        editor::init(cx);
        let options = |cx: &App| WindowOptions {
            titlebar: None,
            show: false,
            focus: false,
            kind: WindowKind::PopUp,
            is_resizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                profile.size,
                cx,
            ))),
            ..Default::default()
        };
        let main_options = options(cx);
        let compact_options = options(cx);
        let open = cx.open_window(main_options, move |window, cx| {
            cx.new(|cx| Resona::new(profile, window, cx))
        });
        cx.spawn(async move |cx| {
            let outcome = async {
                let handle: AnyWindowHandle = open.await?.into();
                let owner = handle.update(cx, |any, _, _| {
                    any.downcast::<Resona>().ok().context("missing main")
                })??;
                let compact: AnyWindowHandle = cx
                    .update(|cx| {
                        cx.open_window(compact_options, move |_, cx| {
                            cx.new(|_| Host {
                                owner,
                                fields: false,
                            })
                        })
                    })
                    .await?
                    .into();
                let run = run_profiles(cx, handle, compact, &output).await;
                compact.update(cx, |_, win, _| win.remove_window())?;
                handle.update(cx, |_, win, _| win.remove_window())?;
                run
            }
            .await;
            *out.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing DPI report")?
}

async fn run_profiles(
    cx: &mut gpui::AsyncApp,
    handle: AnyWindowHandle,
    compact: AnyWindowHandle,
    output: &Path,
) -> Result<()> {
    let resize = |win: &mut Window| {
        let host = win.scale_factor();
        // Enough physical pixels for every synthetic viewport.
        win.resize(size(px(1128. / host), px(828. / host)));
        host
    };
    let host = handle.update(cx, |_, win, _| resize(win))?;
    ensure!(compact.update(cx, |_, win, _| resize(win))? == host);
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    let mut cases = Vec::new();
    for scale in [1.25, 1.5, 2.] {
        for lang in [Language::Ru, Language::En] {
            for theme in ["light", "dark"] {
                let key = format!("{}-{}-{theme}", (scale * 100.) as u32, lang.code());
                let mut case = handle
                    .update(cx, |any, win, cx| {
                        let root = any.downcast::<Resona>().ok().context("missing main")?;
                        ensure!(!resona_platform::visible(win));
                        win.set_scale_factor(scale);
                        root.update(cx, |app, cx| {
                            app.focus.focus(win, cx);
                            app.lang = lang;
                            app.phase = Phase::Welcome;
                            app.help = Help::Closed;
                            app.recording_note = false;
                            app.languages = false;
                            app.save_setting(json!({"theme":theme}), cx);
                        });
                        let mut probe = Probe {
                            win,
                            cx,
                            root,
                            key: &key,
                            output,
                            scale,
                        };
                        probe.exercise(lang)
                    })?
                    .with_context(|| key.clone())?;
                compact
                    .update(cx, |any, win, cx| {
                        let host = any.downcast::<Host>().ok().context("missing compact")?;
                        let root = host.read(cx).owner.clone();
                        host.update(cx, |v, cx| {
                            v.fields = false;
                            cx.notify();
                        });
                        // Escape emits an editor event. GPUI flushes the subscription
                        // after the main window update, before entering this one.
                        ensure!(!root.read(cx).tasks.has_editor(), "editor escape");
                        ensure!(!resona_platform::visible(win));
                        win.set_scale_factor(scale);
                        let mut probe = Probe {
                            win,
                            cx,
                            root,
                            key: &key,
                            output,
                            scale,
                        };
                        probe.compact(lang, &mut case)?;
                        host.update(probe.cx, |v, cx| {
                            v.fields = true;
                            cx.notify();
                        });
                        case["glassFields"] = probe.glass_fields(lang)?;
                        anyhow::Ok(())
                    })?
                    .with_context(|| key.clone())?;
                println!("{key} ok");
                cases.push(case);
            }
        }
    }
    fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&json!({
            "hostScale":host,"logical":[560,410],"testChannel":cfg!(feature="test-channel"),
            "dpi":"GPUI simulation","cases":cases
        }))?,
    )?;

    Ok(())
}

// Never construct a live Mini, which configures and shows the OS window.
// The compact content is the same GPUI tree the mini renderer uses.
struct Host {
    owner: Entity<Resona>,
    fields: bool,
}
impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        self.owner.update(cx, |app, cx| {
            if self.fields {
                // Render the actual controls directly to a transparent target.
                // No OS material, native backdrop or visible window is needed.
                let palette = app.palette;
                app.palette = palette.with_glass();
                let view = div()
                    .size_full()
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .font_family(FONT)
                    .text_size(px(14.))
                    .line_height(px(22.))
                    .text_color(app.palette.ink)
                    .child(app.close_picker(app.lang.t("При закрытии", "On close"), cx))
                    .child(app.appearance_settings(cx));
                app.palette = palette;
                return view;
            }
            let (size, _) = app.compact_geometry();
            div()
                .w(size.width)
                .h(size.height)
                .track_focus(&app.focus)
                .font_family(FONT)
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(app.palette.ink)
                .on_key_down(cx.listener(|_, event: &KeyDownEvent, win, cx| {
                    if event.keystroke.key == "tab" {
                        if event.keystroke.modifiers.shift {
                            win.focus_prev(cx)
                        } else {
                            win.focus_next(cx)
                        }
                        cx.stop_propagation();
                    }
                }))
                .child(app.compact(cx))
        })
    }
}

struct Probe<'a> {
    root: Entity<Resona>,
    win: &'a mut Window,
    cx: &'a mut App,
    key: &'a str,
    output: &'a Path,
    scale: f32,
}
impl Probe<'_> {
    fn tree(&mut self) -> Result<Value> {
        ensure!(!resona_platform::visible(self.win), "probe was visible");
        self.win.refresh();
        self.win.draw(self.cx).clear(self.cx);
        let mut tree: Value = serde_json::from_str(
            &self
                .win
                .debug_a11y_tree_json()
                .context("missing AccessKit capture")?,
        )?;
        ensure!(
            tree["frame"]["scale_factor"] == self.scale
                && self.win.viewport_size() == size(px(560.), px(410.))
        );
        for node in tree["nodes"].as_object_mut().unwrap().values_mut() {
            node.as_object_mut().unwrap().remove("source_location");
        }
        Ok(tree)
    }

    fn image(&self, name: &str) -> Result<RgbaImage> {
        ensure!(!resona_platform::visible(self.win));
        let frame = self.win.render_to_image()?;
        let (w, h) = (
            (560. * self.scale).round() as u32,
            (410. * self.scale).round() as u32,
        );
        ensure!(
            frame.width() >= w && frame.height() >= h,
            "small D3D11 buffer {:?}",
            frame.dimensions()
        );
        let img = image::imageops::crop_imm(&frame, 0, 0, w, h).to_image();
        img.save(self.output.join(format!("{}-{name}.png", self.key)))?;
        Ok(img)
    }

    fn capture(&mut self, name: &str) -> Result<(Value, RgbaImage)> {
        let tree = self.tree()?;
        fs::write(
            self.output.join(format!("{}-{name}.json", self.key)),
            serde_json::to_vec_pretty(&tree)?,
        )?;
        Ok((tree, self.image(name)?))
    }
}
type Rect = [f32; 4];

fn node<'a>(tree: &'a Value, label: &str, role: &str) -> Result<&'a Value> {
    let n = tree["nodes"]
        .as_object()
        .unwrap()
        .values()
        .find(|n| n["aria"]["label"] == label && n["aria"]["role"] == role)
        .with_context(|| format!("missing {role} {label}"))?;
    let actions = n["aria"]["on_action"]
        .as_array()
        .context("missing actions")?;
    ensure!(
        actions.iter().any(|a| a == "Focus"),
        "not focusable {label}"
    );
    if matches!(
        role,
        "Button" | "Switch" | "RadioButton" | "ListBoxOption" | "ComboBox"
    ) {
        ensure!(
            actions.iter().any(|a| a == "Click"),
            "no Click action for {label}"
        );
    }
    Ok(n)
}

fn focused(tree: &Value) -> &str {
    tree["gpui_focus"]
        .as_str()
        .and_then(|id| tree["nodes"][id]["aria"]["label"].as_str())
        .unwrap_or_default()
}

fn bounds(n: &Value) -> Result<Rect> {
    Ok(serde_json::from_value(n["bounds"].clone())?)
}

fn button(tree: &Value, label: &str) -> Result<Rect> {
    bounds(node(tree, label, "Button")?)
}

fn picker(tree: &Value, label: &str) -> Result<Rect> {
    bounds(node(tree, label, "ComboBox")?)
}

fn row(items: &[Rect], height: f32, scale: f32) -> Result<()> {
    let [_, top, _, bottom] = items[0];
    ensure!(
        items.iter().all(|&[x0, y0, x1, y1]| x0 >= 0.
            && x1 > x0
            && x1 <= 560. * scale + 0.5
            && (y0 - top).abs() <= 1.
            && (bottom - y1).abs() <= 1.
            && (y1 - y0 - height * scale).abs() <= 1.01)
            && items.windows(2).all(|p| p[0][2] <= p[1][0] + 0.01),
        "uneven row at {scale} (height {height}) {items:?}"
    );
    Ok(())
}

impl Probe<'_> {
    fn click(&mut self, rect: Rect) -> Result<Value> {
        let [x0, y0, x1, y1] = rect;
        let position = point(
            px(((x0 + x1) * 0.5).floor() / self.scale),
            px(((y0 + y1) * 0.5).floor() / self.scale),
        );
        ensure!(
            x0 >= 0. && y0 >= 0. && x1 <= 560. * self.scale + 1. && y1 <= 410. * self.scale + 1.,
            "offscreen target {rect:?}"
        );
        self.win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            self.cx,
        );
        self.win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            self.cx,
        );
        self.tree()
    }

    fn key(&mut self, key: &'static str) -> Result<Value> {
        let keystroke = Keystroke::parse(key)?;
        self.win.dispatch_keystroke(keystroke.clone(), self.cx);
        self.win
            .dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), self.cx);
        self.tree()
    }

    fn tab_to(&mut self, label: &str) -> Result<()> {
        let mut seen = Vec::new();
        for _ in 0..45 {
            let tree = self.key("tab")?;
            if focused(&tree) == label {
                ensure!(self.win.last_input_was_keyboard());
                return Ok(());
            }
            seen.push(focused(&tree).to_string());
        }
        anyhow::bail!("Tab could not reach {label}: {seen:?}")
    }

    fn task_stop(&mut self, key: &'static str) -> Result<Value> {
        let tree = self.key(key)?;
        let id = tree["gpui_focus"].as_str().context("missing task focus")?;
        let action = &tree["nodes"][id];
        let name = focused(&tree);
        ensure!(!name.trim().is_empty(), "unnamed task field {action:?}");
        let rect = bounds(action)?;
        let inset = 20. * self.scale - 1.;
        ensure!(
            rect[0] >= inset
                && rect[1] >= inset
                && rect[2] <= 560. * self.scale - inset
                && rect[3] <= 410. * self.scale - inset,
            "task focus outside modal on {key}: {name} {rect:?}"
        );
        Ok(json!({"label":name,"bounds":rect}))
    }

    fn focus_change(&self, before: &RgbaImage, after: &RgbaImage, rect: Rect) -> Result<usize> {
        let [x0, y0, x1, y1] = rect.map(|d| d.round() as u32);
        let mut count = 0;
        for x in x0..x1 {
            for y in y0..y1 {
                let a = before.get_pixel(x, y);
                let b = after.get_pixel(x, y);
                if (0..3).any(|c| a[c].abs_diff(b[c]) >= 8) {
                    count += 1
                }
            }
        }
        ensure!(
            count > ((x1 - x0) * (y1 - y0) / 20) as usize,
            "missing visible focus in {rect:?}, changed {count}"
        );
        Ok(count)
    }

    // Validate the actual glyph raster as well as DirectWrite's logical run.
    fn label(
        &self,
        image: &RgbaImage,
        rect: Rect,
        label: &'static str,
        pt: f32,
        weight: FontWeight,
    ) -> Result<Value> {
        let [x0, y0, x1, y1] = rect;
        let ts = self.win.text_system();
        let mut face = font(FONT);
        face.weight = weight;
        let id = ts.resolve_font(&face);
        let run = TextRun {
            len: label.len(),
            font: face.clone(),
            color: white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shape = ts.layout_line(label, px(pt), &[run], None);
        ensure!(
            ts.get_font_for_id(id)
                .is_some_and(|f| f.family.as_ref() == FONT)
                && !shape.runs.is_empty()
                && shape
                    .runs
                    .iter()
                    .all(|r| super::typography::matches_face(ts, &face, r.font_id)),
            "fallback in {label}"
        );
        let width = f32::from(shape.width) * self.scale;
        ensure!(
            width + self.scale * 6. <= x1 - x0,
            "clipped {label} run {width} in {rect:?}"
        );
        let dark = self.root.read(self.cx).palette.ink.l > 0.5;
        let ink = |x, y| {
            let p = image.get_pixel(x, y);
            let sum = p[0] as u32 + p[1] as u32 + p[2] as u32;
            p[3] > 160 && if dark { sum > 360 } else { sum < 450 }
        };
        let mut left = image.width();
        let mut right = 0;
        let mut top = image.height();
        let mut bottom = 0;
        for x in (x0 + 2. * self.scale).ceil() as u32..(x1 - 2. * self.scale).floor() as u32 {
            for y in (y0 + 2. * self.scale).ceil() as u32..(y1 - 2. * self.scale).floor() as u32 {
                if ink(x, y) {
                    left = left.min(x);
                    right = right.max(x + 1);
                    top = top.min(y);
                    bottom = bottom.max(y + 1);
                }
            }
        }
        ensure!(left < right && top < bottom, "no raster for {label}");
        let dx = ((left + right) as f32 - x0 - x1) / 2. / self.scale;
        let dy = ((top + bottom) as f32 - y0 - y1) / 2. / self.scale;
        let target = f32::from(shape.ascent - shape.descent - ts.cap_height(id, px(pt))) / 2.;
        ensure!(
            target.abs() <= 1.
                && dx.abs() <= 1.75
                && dy.abs() <= 2.25
                && ((right - left) as f32 - width).abs() <= 4. * self.scale,
            "misaligned {label} run {width}, dx={dx} dy={dy} cap={target}, ink {left} {top} {right} {bottom}, control {rect:?}"
        );
        Ok(
            json!({"label":label,"widthPx":width,"bounds":rect,"ink":[left,top,right,bottom],"dx":dx,"dy":dy,"cap":target}),
        )
    }

    fn check_empty_group(&self, name: &'static str, count: usize) -> Result<()> {
        let layout = &self.root.read(self.cx).appearance;
        let bounds = |i| layout.observed_bounds(name, i).context(name);
        let top = bounds(0)?.top();
        let bottom = bounds(count - 1)?.bottom();
        // 560 × 410 fixture, with a 52 px header, 12 px gap, one 34 px
        // toolbar and the 30 px status bar. No dock on an empty library.
        ensure!(
            ((top + bottom) / 2. - px(239.)).abs() <= px(1.),
            "{name} vertical bounds {top:?}..{bottom:?}"
        );
        for i in 0..count {
            let item = bounds(i)?;
            ensure!(
                (item.center().x - px(280.)).abs() <= px(1.),
                "{name} item {i} off center: {item:?}"
            );
        }
        Ok(())
    }

    fn exercise(&mut self, l: Language) -> Result<Value> {
        let (tree, before) = self.capture("welcome")?;
        let lang = l.t("Язык интерфейса", "Interface language");
        let language = picker(&tree, lang)?;
        row(
            &[
                language,
                button(&tree, l.t("Свернуть", "Minimize"))?,
                button(&tree, l.t("Развернуть", "Maximize"))?,
                button(&tree, l.t("Выйти из Resona", "Quit Resona"))?,
            ],
            32.,
            self.scale,
        )?;
        row(
            &[
                button(&tree, l.t("Только диктовка", "Dictation only"))?,
                button(&tree, l.t("Диктовка и встречи", "Dictation and meetings"))?,
            ],
            202.,
            self.scale,
        )?;
        let skip = l.t("Пропустить", "Skip");
        let rect = button(&tree, skip)?;
        let mut links = vec![rect];
        if cfg!(feature = "test-channel") {
            links.push(button(&tree, l.t("Открыть библиотеку", "Open library"))?)
        }
        row(&links, 34., self.scale)?;
        let labels = vec![self.label(&before, rect, skip, 13., FontWeight::NORMAL)?];
        self.tab_to(lang)?;
        let focused_frame = self.image("keyboard")?;
        let setup_focus = self.focus_change(&before, &focused_frame, language)?;
        let opening = self.key("enter")?;
        ensure!(
            self.root.read(self.cx).languages && focused(&opening) == l.label(),
            "keyboard language chooser focus {:?}",
            focused(&opening)
        );
        ensure!(focused(&self.key("end")?) == "English");
        ensure!(focused(&self.key("up")?) == "Русский");
        ensure!(focused(&self.key("e")?) == "English");
        ensure!(focused(&self.key("escape")?) == lang && self.root.read(self.cx).lang == l);
        let after = self.click(language)?;
        ensure!(
            self.root.read(self.cx).languages && !self.win.last_input_was_keyboard(),
            "pointer language chooser failed"
        );
        ensure!(node(&after, lang, "ComboBox")?["aria"]["expanded"] == true);
        ensure!(node(&after, l.label(), "ListBoxOption")?["aria"]["selected"] == true);
        let options = [
            bounds(node(&after, "Русский", "ListBoxOption")?)?,
            bounds(node(&after, "English", "ListBoxOption")?)?,
        ];
        ensure!(
            options[0][3] <= options[1][1] + 0.01,
            "language overflow {options:?}"
        );
        self.click(options[if l == Language::Ru { 0 } else { 1 }])?;
        ensure!(!self.root.read(self.cx).languages);
        self.root.update(self.cx, |app, cx| {
            app.phase = Phase::Library;
            app.page = Page::Settings;
            app.settings_tab = Tab::Appearance;
            app.focus.focus(self.win, cx);
            app.motion = Default::default();
            cx.notify();
        });
        let (appearance, _) = self.capture("appearance")?;
        let theme = l.t("Тема", "Theme");
        let palette = picker(&appearance, theme)?;
        let colors = [
            l.t("Зелёный", "Green"),
            l.t("Синий", "Blue"),
            l.t("Розовый", "Pink"),
            l.t("Фиолетовый", "Purple"),
            l.t("Оранжевый", "Orange"),
            l.t("Красный", "Red"),
        ];
        let swatches = colors
            .iter()
            .map(|name| bounds(node(&appearance, name, "RadioButton")?))
            .collect::<Result<Vec<_>>>()?;
        row(&swatches, 34., self.scale)?;
        let glass = bounds(node(
            &appearance,
            l.t("Полупрозрачность", "Translucency"),
            "Switch",
        )?)?;
        for rect in [picker(&appearance, lang)?, palette, glass] {
            row(&[rect], 34., self.scale)?;
        }
        let expanded = self.click(palette)?;
        ensure!(node(&expanded, theme, "ComboBox")?["aria"]["expanded"] == true);
        ensure!(focused(&self.key("home")?) == l.t("Системная", "System"));
        ensure!(focused(&self.key("escape")?) == theme);
        let old = self.root.read(self.cx).profile.library.settings()["theme"].clone();
        self.key("down")?;
        ensure!(focused(&self.key("end")?) == l.t("Тёмная", "Dark"));
        ensure!(self.root.read(self.cx).profile.library.settings()["theme"] == old);
        let closed = self.key("tab")?;
        ensure!(node(&closed, theme, "ComboBox")?["aria"]["expanded"] == false);
        ensure!(
            focused(&closed) == colors[0],
            "Tab after picker focused {:?}",
            focused(&closed)
        );
        self.root.update(self.cx, |app, cx| {
            app.focus.focus(self.win, cx);
            app.show_support(Help::Topics(None), self.win, cx);
        });
        let (help, _) = self.capture("help")?;
        ensure!(
            focused(&help) == l.t("Закрыть", "Close"),
            "help focus {:?}",
            focused(&help)
        );
        ensure!(button(&help, l.t("Настроить по шагам", "Step-by-step setup")).is_err());
        let bottom = self.key("shift-tab")?;
        let footer = button(&bottom, focused(&bottom))?;
        ensure!(
            footer[1] > 0. && footer[3] <= (410. - 36.) * self.scale + 1.,
            "help footer outside modal {footer:?}"
        );
        ensure!(focused(&self.key("tab")?) == l.t("Закрыть", "Close"));
        let first = self.key("tab")?;
        let button_open = button(&first, focused(&first))?;
        self.click(button_open)?;
        ensure!(self.root.read(self.cx).help == Help::Topics(Some(0)));
        self.key("escape")?;
        // Do not capture the closing Help layer over the empty library.
        std::thread::sleep(Duration::from_millis(320));
        self.tree()?;
        for (page, name, count) in [
            (Page::Library, "empty-recordings", 3),
            (Page::Objects, "empty-objects", 4),
        ] {
            self.root.update(self.cx, |app, cx| {
                app.page = page;
                app.motion = Default::default();
                app.focus.focus(self.win, cx);
                cx.notify();
            });
            let (page_tree, _) = self.capture(name)?;
            self.check_empty_group(name, count)?;
            if page == Page::Objects {
                let graph = self.click(button(&page_tree, l.t("Граф", "Graph"))?)?;
                ensure!(self.root.read(self.cx).graph_active());
                self.check_empty_group(name, count)?;
                self.click(button(&graph, l.t("Лента", "Timeline"))?)?;
            }
        }
        self.root.update(self.cx, |app, cx| {
            app.page = Page::Tasks;
            app.motion = Default::default();
            app.focus.focus(self.win, cx);
            cx.notify();
        });
        let (tasks, _) = self.capture("tasks")?;
        self.check_empty_group("empty-tasks", 3)?;
        let list = l.t("Список", "List");
        let board = l.t("Доска", "Board");
        row(
            &[button(&tasks, list)?, button(&tasks, board)?],
            28.,
            self.scale,
        )?;
        let add = button(&tasks, l.t("Добавить задачу", "Add task"))?;
        let status = l.t("Статус задачи", "Task status");
        let filter = picker(&tasks, status)?;
        row(&[filter, add], 34., self.scale)?;
        let open = self.click(filter)?;
        ensure!(node(&open, status, "ComboBox")?["aria"]["expanded"] == true);
        let closed = self.key("escape")?;
        ensure!(focused(&closed) == status);
        ensure!(node(&closed, status, "ComboBox")?["aria"]["expanded"] == false);
        let after = self.click(button(&tasks, board)?)?;
        ensure!(node(&after, board, "Button")?["aria"]["selected"] == true);
        self.click(button(&tasks, list)?)?;
        self.click(add)?;
        let (edit, _) = self.capture("task-form")?;
        let title = l.t("Название задачи", "Task name");
        let description = l.t("Описание", "Description");
        ensure!(
            focused(&edit) == title,
            "task title is not focused {:?}",
            focused(&edit)
        );
        let title_rect = bounds(node(&edit, title, "TextInput")?)?;
        node(&edit, description, "MultilineTextInput")?;
        // The status and priority controls now follow the title on the same row.
        self.tab_to(description)?;
        let title_focus = self.click(title_rect)?;
        ensure!(focused(&title_focus) == title && !self.win.last_input_was_keyboard());
        self.key("x")?;
        let save = l.t("Добавить", "Add");
        let mut stops = Vec::new();
        for _ in 0..45 {
            let stop = self.task_stop("tab")?;
            let last = stop["label"] == save;
            stops.push(stop);
            if last {
                break;
            }
        }
        let (end, _) = self.capture("task-keyboard")?;
        ensure!(focused(&end) == save, "save not focused {stops:?}");
        let end_row = [
            button(&end, l.t("Отмена", "Cancel"))?,
            button(&end, l.t("Добавить ещё", "Add another"))?,
            button(&end, save)?,
        ];
        row(&end_row, crate::settings::ACTION_HEIGHT, self.scale)?;
        ensure!(
            end_row[2][3] <= (410. - 20.) * self.scale + 1.,
            "save not visible {end_row:?}"
        );
        ensure!(
            self.task_stop("tab")?["label"] == title,
            "escaped task modal"
        );
        let mut reverse = Vec::new();
        for expected in stops.iter().rev() {
            let stop = self.task_stop("shift-tab")?;
            ensure!(
                stop["label"] == expected["label"],
                "unexpected Shift+Tab destination {stop:?}, expected {expected:?}"
            );
            reverse.push(stop);
        }
        ensure!(
            self.task_stop("shift-tab")?["label"] == title,
            "escaped task modal backwards"
        );
        self.key("backspace")?;
        self.key("escape")?;
        Ok(
            json!({"case":self.key,"tabStops":tree["frame"]["tab_stop_count"],
            "labels":labels,"setupFocusPixels":setup_focus,"taskFocusStops":stops,
            "taskReverseFocusStops":reverse}),
        )
    }

    fn glass_fields(&mut self, l: Language) -> Result<Value> {
        let move_to = |probe: &mut Self, x: f32, y: f32| {
            probe.win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    ..Default::default()
                }),
                probe.cx,
            );
        };
        move_to(self, 1., 1.);
        let (tree, idle) = self.capture("glass-fields")?;
        let mut results = Vec::new();
        for label in [
            l.t("При закрытии", "On close"),
            l.t("Язык интерфейса", "Interface language"),
            l.t("Тема", "Theme"),
        ] {
            let rect = picker(&tree, label)?;
            row(&[rect], 34., self.scale)?;
            // Sample the field itself, away from text, chevron and corners.
            let x = (rect[2] - 38. * self.scale).round() as u32;
            let y = ((rect[1] + rect[3]) * 0.5).round() as u32;
            let alpha = idle.get_pixel(x, y)[3];
            move_to(self, x as f32 / self.scale, y as f32 / self.scale);
            self.tree()?;
            if !resona_platform::preferences::current().reduce_motion {
                // This synchronous probe drives its own frames. The first draw
                // starts the hover transition and still contains the resting tint.
                let first = self.win.render_to_image()?.get_pixel(x, y)[3];
                ensure!(
                    first.abs_diff(alpha) <= 1,
                    "abrupt hover on {label}: {alpha} to {first}"
                );
                std::thread::sleep(Duration::from_millis(180));
                self.tree()?;
            }
            let hover = self.win.render_to_image()?.get_pixel(x, y)[3];
            ensure!(
                (8..64).contains(&alpha) && hover > alpha + 4 && hover < 80,
                "expected translucent {label}, actual alpha {alpha}, hover {hover} at {x},{y}"
            );
            results.push(json!({"label":label,"alpha":alpha,"hover":hover}));
        }
        Ok(Value::Array(results))
    }

    fn compact(&mut self, l: Language, case: &mut Value) -> Result<()> {
        self.root
            .update(self.cx, |app, cx| app.focus.focus(self.win, cx));
        let labels = case["labels"].as_array_mut().context("missing labels")?;
        let (idle, image) = self.capture("compact")?;
        let meeting = l.t("Встреча", "Meeting");
        let note = l.t("Заметка", "Note");
        let modes = [button(&idle, meeting)?, button(&idle, note)?];
        row(&modes, 28., self.scale)?;
        for (label, rect) in [(meeting, modes[0]), (note, modes[1])] {
            labels.push(self.label(&image, rect, label, 12., FontWeight::MEDIUM)?);
        }
        let mode_top = |i: usize| labels[i]["ink"][1].as_u64().unwrap();
        ensure!(
            mode_top(1).abs_diff(mode_top(2)) <= 1,
            "uneven Onest caps in compact {labels:?}"
        );
        row(
            &[
                button(&idle, l.t("Развернуть приложение", "Expand app"))?,
                button(&idle, l.t("Открепить окно", "Unpin window"))?,
                button(
                    &idle,
                    l.t("Настроить звук встречи", "Configure meeting audio"),
                )?,
                button(&idle, l.t("Записать встречу", "Record meeting"))?,
            ],
            34.,
            self.scale,
        )?;
        // The group has one Tab stop. Arrows move both focus and selection.
        self.tab_to(meeting)?;
        let active = self.image("compact-keyboard")?;
        let compact_focus = self.focus_change(&image, &active, modes[0])?;
        let next = self.key("right")?;
        ensure!(focused(&next) == note && node(&next, note, "Button")?["aria"]["selected"] == true);
        self.key("space")?;
        ensure!(
            self.root.read(self.cx).recording_note,
            "keyboard did not select Note"
        );
        let selected = self.click(modes[0])?;
        ensure!(
            !self.root.read(self.cx).recording_note
                && node(&selected, meeting, "Button")?["aria"]["selected"] == true
        );
        self.click(button(
            &idle,
            l.t("Настроить звук встречи", "Configure meeting audio"),
        )?)?;
        let (menu, _) = self.capture("compact-sources")?;
        button(&menu, l.t("Весь компьютер", "Entire computer"))?;
        let ready = button(&menu, l.t("Готово", "Done"))?;
        row(
            &[button(&menu, l.t("Микрофон", "Microphone"))?, ready],
            34.,
            self.scale,
        )?;
        self.click(ready)?;
        ensure!(
            self.root.read(self.cx).source_menu_kind().is_none(),
            "could not close compact menu"
        );
        // The audio menu is no longer interactive, but its closing layer is
        // still composited over this same offscreen surface. Let it settle
        // before sampling the alpha of the controls in the next scene.
        std::thread::sleep(Duration::from_millis(320));
        self.tree()?;
        case["compactFocusPixels"] = json!(compact_focus);
        Ok(())
    }
}
