//! Render only into the hidden GPUI test host. Never construct the live Mini
//! window, whose configure path would explicitly reveal the native surface.
mod mentions;

use crate::{Language, Palette, Phase, Profile, Resona, editor};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, MouseButton, MouseDownEvent, MouseUpEvent,
    PlatformInput, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};
use resona_audio::{CaptureState, Kind};
use resona_library::Entry;
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

type Surface = fn(&Resona, &Context<Resona>) -> gpui::Div;
struct Host(Entity<Resona>, Surface);
impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |app, cx| {
            div()
                .size_full()
                .font_family(crate::style::FONT)
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(app.palette.ink)
                .child((self.1)(app, cx))
        })
    }
}

pub(crate) fn click(x: f32, y: f32, win: &mut Window, cx: &mut App) {
    let position = point(px(x), px(y));
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
}

#[cfg(feature = "gpu-probe")]
pub(crate) fn recording_probe(
    win: &mut Window,
    extent: gpui::Size<gpui::Pixels>,
    name: &str,
) -> Result<()> {
    let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") else {
        return Ok(());
    };
    let image = win.render_to_image()?;
    let scale = win.scale_factor();
    let width = (f32::from(extent.width) * scale).round() as u32;
    let height = (f32::from(extent.height) * scale).round() as u32;
    ensure!(width <= image.width() && height <= image.height());
    image::imageops::crop_imm(&image, 0, 0, width, height)
        .to_image()
        .save(std::path::PathBuf::from(dir).join(format!("{name}.png")))?;
    Ok(())
}

#[test]
#[ignore = "uses the hidden Windows GPUI host and synthetic recording state"]
fn hidden_compact_recorder() -> Result<()> {
    hidden(
        |app, cx| {
            let (bounds, _) = app.compact_geometry();
            div()
                .w(bounds.width)
                .h(bounds.height)
                .child(app.compact(cx))
        },
        exercise,
    )
}

pub(crate) fn hidden(
    render: Surface,
    exercise: fn(&Entity<Resona>, &mut Window, &mut App) -> Result<()>,
) -> Result<()> {
    hidden_steps(render, move |owner, win, cx| {
        exercise(owner, win, cx)?;
        Ok(true)
    })
}

pub(crate) fn hidden_steps(
    render: Surface,
    mut exercise: impl FnMut(&Entity<Resona>, &mut Window, &mut App) -> Result<bool> + 'static,
) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut profile = Profile::load_with_args([
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
    ])?;
    profile.library.update_settings(json!({"onboarded":true,"modelsReviewed":true,"listen":false,"meetingKeys":{},
        "autoTranscribe":false,"autoSync":false,"autoIndex":false,"assistantEnabled":false,"cliEnabled":false,
        "dictationCleanup":false,"schedules":{},"recipes":[],"meetingsEnabled":true,"voiceNotesEnabled":true,"pinned":true}))?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
    gpui_platform::application().run(move |cx| {
        editor::init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(480.), px(420.)),
                    cx,
                ))),
                ..Default::default()
            },
            move |win, cx| {
                let owner = cx.new(|cx| {
                    let mut app = Resona::new(profile, win, cx);
                    app.phase = Phase::Library;
                    app
                });
                cx.new(|_| Host(owner, render))
            },
        );
        cx.spawn(async move |cx| {
            let outcome = async {
                let window: AnyWindowHandle = open.await?.into();
                window.update(cx, |_, win, _| win.resize(size(px(480.), px(420.))))?;
                for _ in 0..50 {
                    if window.update(cx, |_, win, _| win.viewport_size().width >= px(362.))? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
                loop {
                    let done = window.update(cx, |root, win, cx| {
                        let host = root
                            .downcast::<Host>()
                            .ok()
                            .context("missing compact test host")?;
                        let owner = host.read(cx).0.clone();
                        exercise(&owner, win, cx)
                    })??;
                    if done {
                        break;
                    }
                    ensure!(
                        std::time::Instant::now() < deadline,
                        "hidden fixture timed out"
                    );
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(12))
                        .await;
                }
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok(())
            }
            .await;
            *out.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("test host closed")?
}

thread_local! {
    static MODES: RefCell<Vec<Bounds<gpui::Pixels>>> = const { RefCell::new(Vec::new()) };
}
pub(super) fn measure_modes(bounds: Vec<Bounds<gpui::Pixels>>, _: &mut Window, _: &mut App) {
    MODES.replace(bounds);
}

fn modes() -> impl Iterator<Item = (Language, bool, bool)> {
    [Language::En, Language::Ru].into_iter().flat_map(|lang| {
        [false, true].into_iter().flat_map(move |dark| {
            [true, false]
                .into_iter()
                .map(move |glass| (lang, dark, glass))
        })
    })
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    for (lang, dark, glass) in modes() {
        root.update(cx, |app, cx| {
            app.lang = lang;
            let palette = Palette::new(dark);
            app.palette = if glass { palette.with_glass() } else { palette };
            app.windows.glass = glass;
            cx.notify();
        });
        MODES.take();
        win.refresh();
        win.draw(cx).clear(cx);
        let bounds = MODES.take();
        let (track, buttons) = bounds.split_first().context("missing mode track")?;
        ensure!(
            buttons.len() == 2
                && track.left() == buttons[0].left()
                && track.right() == buttons[1].right()
        );
        ensure!(track.size.height == px(28.) && track.top() == buttons[0].top());
        for (button, label) in buttons
            .iter()
            .zip([lang.t("Встреча", "Meeting"), lang.t("Заметка", "Note")])
        {
            let mut run = gpui::TextStyle::default().to_run(label.len());
            run.font = gpui::font(crate::style::FONT);
            run.font.weight = gpui::FontWeight::MEDIUM;
            let line = win
                .text_system()
                .shape_line(label.into(), px(12.), &[run], None);
            ensure!(
                button.size.height == px(28.) && line.width + px(8.) <= button.size.width,
                "{label} ({:?}) was clipped in {:?}",
                line.width,
                button.size
            );
            if !dark && !glass {
                eprintln!("{label} {:?} in {:?}", line.width, button.size);
            }
        }
    }
    ensure!(root.read(cx).compact_geometry().0 == size(px(362.), px(76.)));
    click(92., 38., win, cx);
    ensure!(
        root.read(cx).profile.library.settings()["pinned"] == false,
        "pin action missed"
    );
    click(221., 38., win, cx);
    ensure!(
        root.read(cx).source_kind() == Kind::Note,
        "mode action missed"
    );
    click(284., 38., win, cx);
    ensure!(
        root.read(cx).source_menu_kind() == Some(Kind::Note),
        "microphone menu missed"
    );
    ensure!(root.read(cx).compact_geometry().1.len() == 2);
    root.update(cx, |app, cx| {
        app.close_audio_sources(cx);
        app.recording_note = false;
    });
    win.draw(cx).clear(cx);
    click(284., 38., win, cx);
    ensure!(
        root.read(cx).source_menu_kind() == Some(Kind::Meeting),
        "meeting sources did not open"
    );
    for below in [true, false] {
        root.update(cx, |app, _| app.windows.below = below);
        win.draw(cx).clear(cx);
        let bounds = root.read(cx).compact_geometry();
        ensure!(bounds.0 == size(px(362.), px(368.)) && bounds.1.len() == 2);
        let (bar, menu) = (bounds.1[0], bounds.1[1]);
        ensure!(if below {
            menu.top - bar.top - bar.height == 5.
        } else {
            bar.top - menu.top - menu.height == 5.
        });
    }
    let revision = root.read(cx).profile.library.revision();
    root.update(cx, |app, cx| {
        app.fixture_recording(true, cx);
        app.fixture_sources(true, cx);
    });
    win.draw(cx).clear(cx);
    let (frame, islands) = root.read(cx).compact_geometry();
    ensure!(frame == size(px(362.), px(322.)) && islands.len() == 1);
    // The device menu is inside the existing source island. A dismissal
    // must keep the source picker open without resizing the recording.
    click(62., 233., win, cx);
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).compact_geometry().0 == frame);
    #[cfg(feature = "gpu-probe")]
    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
        let image = win.render_to_image()?;
        let scale = win.scale_factor();
        image::imageops::crop_imm(&image, 0, 0, (362. * scale) as u32, (322. * scale) as u32)
            .to_image()
            .save(std::path::PathBuf::from(dir).join("compact-device-menu.png"))?;
    }
    ensure!(win.dispatch_keystroke(gpui::Keystroke::parse("escape")?, cx));
    win.draw(cx).clear(cx);
    ensure!(root.read(cx).source_menu_kind() == Some(Kind::Meeting));
    root.update(cx, |app, cx| {
        app.fixture_sources(false, cx);
        app.fixture_recording(false, cx);
    });
    ensure!(root.read(cx).profile.library.revision() == revision);
    let mut entry = Entry::new(
        "meeting",
        "Design review for the next release and discussion of the remaining interface updates",
    );
    entry.extra.insert("titleSource".into(), json!("manual"));
    let id = entry.id.clone();
    root.update(cx, |app, cx| -> Result<()> {
        app.close_audio_sources(cx);
        app.profile.library.put(entry)?;
        app.start_recording_draft(&id, Kind::Meeting, cx);
        Ok(())
    })?;
    for (lang, dark, glass) in modes() {
        root.update(cx, |app, cx| {
            if app.lang != lang || app.profile.library.settings()["uiLanguage"] != lang.code() {
                app.pick_language(lang, cx);
            }
            let palette = Palette::new(dark);
            app.palette = if glass { palette.with_glass() } else { palette };
            app.windows.glass = glass;
            for step in 0..44 {
                app.compact.tick(
                    &id,
                    &CaptureState {
                        kind: Kind::Meeting,
                        elapsed: 100. * f64::from(step),
                        has_mic: true,
                        paused: false,
                        mic: 0.25,
                        system: 0.04,
                        quiet: None,
                    },
                );
            }
            cx.notify();
        });
        win.draw(cx).clear(cx);
        ensure!(root.read(cx).profile.library.settings()["uiLanguage"] == lang.code());
        let s = root.read(cx).compact.session.as_ref().unwrap();
        let last = super::METER_SAMPLES - 1;
        ensure!(s.mic[last] > s.system[last] && s.system[last] > 0.);
        ensure!(root.read(cx).compact_geometry().0 == size(px(362.), px(322.)));
        #[cfg(feature = "gpu-probe")]
        recording_probe(
            win,
            size(px(362.), px(322.)),
            &format!(
                "compact-recording-{}-{}-{}",
                lang.t("ru", "en"),
                if dark { "dark" } else { "light" },
                if glass { "glass" } else { "solid" },
            ),
        )?;
        click(325., 35., win, cx);
        ensure!(
            root.read(cx).compact.session.as_ref().unwrap().confirm,
            "discard dialog missed"
        );
        click(107., 276., win, cx);
        ensure!(
            !root.read(cx).compact.session.as_ref().unwrap().confirm,
            "keep action missed"
        );
    }
    ensure!(!root.read(cx).shortcut_ready());
    ensure!(root.read(cx).profile.library.settings()["listen"] == false);
    Ok(())
}
