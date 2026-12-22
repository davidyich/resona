//! GPUI settings host for the CLI parity scripts. Only the test supervisor
//! communicates over stdio. Clients use the application's local endpoint.
#[cfg(windows)]
use crate::compact::render_test::click;
use crate::{Language, Phase, Profile, Resona, profile::PRODUCT, settings};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Entity, PlatformInput, ScrollDelta, ScrollEvent, Window, point, px, size,
};
#[cfg(windows)]
use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*};
use resona_library::Entry;
use serde_json::json;
#[cfg(windows)]
use std::{cell::RefCell, rc::Rc};
use std::{
    env,
    io::{self, Write},
    path::PathBuf,
};

const ID: &str = if cfg!(feature = "test-channel") {
    "01234567-aaaa-bbbb-cccc-abcdef012341"
} else {
    "01234567-aaaa-bbbb-cccc-abcdef012342"
};
const SECRET: &str = "01234567-aaaa-bbbb-cccc-abcdef012343";

#[cfg(all(feature = "gpu-probe", feature = "test-channel"))]
#[gpui::test]
fn cli_is_available_after_recovery_before_the_first_draw(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let endpoint = temp.path().join("agent.json");
    let load =
        || Profile::load_with_args([format!("--user-data-dir={}", temp.path().display())]).unwrap();
    {
        let mut profile = load();
        profile
            .initialize(
                json!({
                    "onboarded":true, "modelsReviewed":true, "listen":false, "autoSync":false,
                    "autoIndex":false, "autoTranscribe":false, "cliEnabled":true
                }),
                Language::En,
            )
            .unwrap();
        let mut entry = Entry::new("meeting", "Interrupted");
        entry.id = ID.into();
        entry.status = "recording".into();
        entry.notes = "Keep this text".into();
        profile.library.put(entry).unwrap();
    }
    let profile = load();
    assert_eq!(profile.library.get(ID).unwrap().status, "pending");
    assert!(!endpoint.exists());
    cx.update(crate::editor::init);
    let window = cx.open_window(size(px(560.), px(410.)), |win, cx| {
        let app = Resona::new(profile, win, cx);
        assert!(
            endpoint.is_file(),
            "CLI still depends on drawing the window"
        );
        app
    });
    let window: AnyWindowHandle = window.into();
    cx.update(|cx| window.update(cx, |_, win, _| win.remove_window()))
        .unwrap();
}

fn fixture(pass: &str) -> Result<Profile> {
    let root =
        PathBuf::from(env::var_os("RESONA_CLI_TEST_ROOT").context("use the CLI parity script")?);
    ensure!(
        root.canonicalize()?.parent() == Some(&env::temp_dir().canonicalize()?)
            && root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with("resona-cli-gpui-")
    );
    ensure!(!cfg!(feature = "installed"));
    ensure!(PathBuf::from(env::var_os("LOCALAPPDATA").context("missing local root")?) == root);
    let profiles = root.join("Resona GPUI Sandbox");
    let path = profiles.join(PRODUCT);
    ensure!(path.try_exists()? == (pass != "first"));
    #[cfg(feature = "test-channel")]
    if pass == "preview" {
        resona_library::select_preview(&path, &profiles.join("Resona"), true)?;
    }
    let load = || {
        Profile::load_with_args([
            format!("--user-data-dir={}", path.display()),
            "--lang=en".into(),
            "--size=560x410".into(),
        ])
    };
    if pass == "first" {
        let mut profile = load()?;
        let is_test = cfg!(feature = "test-channel");
        profile.initialize(
            json!({
                "listen":false, "meetingKeys":{}, "autoSync":false, "recipes":[], "schedules":{},
                "events":[], "assistantEnabled":false, "autoTranscribe":false, "autoIndex":false,
                "onboarded":true, "modelsReviewed":true, "cliEnabled":false, "showDictations":false,
                "theme":if is_test {"light"} else {"dark"},"glass":is_test
            }),
            if is_test { Language::Ru } else { Language::En },
        )?;
        let mut entry = Entry::new("note", PRODUCT);
        entry.id = ID.into();
        entry.status = "ready".into();
        entry.notes = format!("{}🚀 Журавли", "x".repeat(3999));
        profile.library.put(entry)?;
        let mut hidden = Entry::new("dictation", "Confidential");
        hidden.id = SECRET.into();
        hidden.status = "ready".into();
        hidden.notes = "Concealed".into();
        profile.library.put(hidden)?;
        for n in 0..15 {
            let mut item = Entry::new("note", &format!("Расписание {n}"));
            item.status = "ready".into();
            item.created_at = 1_700_000_000_000 + n;
            profile.library.put(item)?;
        }
    }
    let profile = load()?;
    ensure!(profile.phase == Phase::Library && profile.explicit_profile);
    ensure!(profile.library.is_preview() == (pass == "preview"));
    ensure!(profile.library.settings()["cliEnabled"] == (pass == "restart"));
    ensure!(!path.join("agent.json").try_exists()?);
    Ok(profile)
}

#[cfg(target_os = "macos")]
fn click(x: f32, y: f32, win: &mut Window, cx: &mut App) {
    use gpui::{MouseButton, MouseDownEvent, MouseUpEvent};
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

fn exercise(step: &str, root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let bounds = |id, i, cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds(id, i)
            .with_context(|| format!("missing {id} #{i}"))
    };
    let toggle = |win: &mut Window, cx: &mut App| -> Result<()> {
        let area = win.viewport_size();
        win.dispatch_event(
            PlatformInput::Scroll(ScrollEvent {
                position: point(settings::inset(area.width) - px(6.), px(225.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-10_000.))),
                ..Default::default()
            }),
            cx,
        );
        win.draw(cx).clear(cx);
        let control = bounds("cliEnabled", 1, cx)?;
        ensure!(
            control.top() > px(90.)
                && control.bottom() < area.height - px(30.)
                && control.right() < area.width
                && (control.size.height - px(34.)).abs() <= px(1.),
            "CLI access clipped: {control:?}"
        );
        let pos = control.center();
        click(pos.x.into(), pos.y.into(), win, cx);
        ensure!(
            root.read(cx).settings_changed(cx),
            "switch did not stage a change"
        );
        Ok(())
    };
    let action = |save: bool, win: &mut Window, cx: &mut App| -> Result<()> {
        let pos = bounds("settings-actions", usize::from(save), cx)?.center();
        click(pos.x.into(), pos.y.into(), win, cx);
        ensure!(
            !root.read(cx).settings_changed(cx),
            "action failed at {step}"
        );
        Ok(())
    };
    let access = |cx: &App| root.read(cx).profile.library.settings()["cliEnabled"] == true;
    let before = access(cx);
    match step {
        "initial" | "restart" | "preview" => {
            win.draw(cx).clear(cx);
            let viewport = win.viewport_size();
            ensure!(
                (viewport.width - px(560.)).abs() <= px(2.)
                    && (viewport.height - px(410.)).abs() <= px(2.),
                "unexpected viewport {viewport:?}"
            );
            bounds("analysis-provider", 0, cx)?;
            let visible = root
                .read(cx)
                .appearance
                .observed_bounds("cliEnabled", 1)
                .is_some();
            ensure!(
                visible == (step != "preview"),
                "unexpected CLI control at {step}"
            );
        }
        "draft-on" | "draft-off" => {
            toggle(win, cx)?;
            ensure!(access(cx) == before);
        }
        "cancel-on" | "cancel-off" => {
            action(false, win, cx)?;
            ensure!(access(cx) == before);
        }
        "enable" | "disable" | "reenable" => {
            toggle(win, cx)?;
            ensure!(access(cx) == before);
            action(true, win, cx)?;
            ensure!(access(cx) == (step != "disable"));
        }
        "edit" => {
            root.update(cx, |app, cx| -> Result<()> {
                app.profile.library.update(ID, json!({"notes":"Перелёт"}))?;
                cx.notify();
                Ok(())
            })?;
            win.draw(cx).clear(cx);
        }
        _ => anyhow::bail!("unexpected step {step}"),
    }
    ensure!(!resona_platform::visible(win));
    ensure!(root.read(cx).error.is_none(), "app error at {step}");
    Ok(())
}

fn wait_for_clients(step: &str) -> Result<()> {
    println!("\nCLI_READY {step}");
    io::stdout().flush()?;
    let mut reply = String::new();
    io::stdin().read_line(&mut reply)?;
    ensure!(
        reply.trim() == step,
        "unexpected supervisor reply at {step}"
    );
    Ok(())
}

fn steps(pass: &str) -> &'static [&'static str] {
    match pass {
        "restart" => &["restart"],
        "preview" => &["preview"],
        _ => &[
            "initial",
            "draft-on",
            "cancel-on",
            "enable",
            "edit",
            "draft-off",
            "cancel-off",
            "disable",
            "reenable",
        ],
    }
}

#[cfg(windows)]
#[test]
#[ignore = "use node rust/parity/cli-gpui.mjs on Windows with D3D11"]
fn hidden_gpui() -> Result<()> {
    let pass = env::var("RESONA_CLI_TEST_PASS")?;
    let profile = fixture(&pass)?;
    let result = Rc::new(RefCell::new(None));
    let probe = result.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        crate::editor::init(cx);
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
                    app.open_settings(settings::Tab::Analysis, cx);
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            let output = async {
                let window: AnyWindowHandle = open.await?.into();
                window.update(cx, |_, win, _| win.resize(size(px(560.), px(410.))))?;
                for _ in 0..50 {
                    if window.update(cx, |_, win, _| {
                        (win.viewport_size().width - px(560.)).abs() < px(2.)
                            && (win.viewport_size().height - px(410.)).abs() < px(2.)
                    })? {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
                let app = window.update(cx, |root, _, _| {
                    root.downcast::<Resona>()
                        .ok()
                        .context("missing Resona root")
                })??;
                for &step in steps(&pass) {
                    window.update(cx, |_, win, cx| exercise(step, &app, win, cx))??;
                    cx.background_spawn(async move { wait_for_clients(step) })
                        .await?;
                    window.update(cx, |_, win, cx| -> Result<()> {
                        ensure!(!resona_platform::visible(win) && app.read(cx).current.is_none());
                        Ok(())
                    })??;
                }
                window.update(cx, |_, win, _| win.remove_window())?;
                Ok::<_, anyhow::Error>(())
            }
            .await;
            *probe.borrow_mut() = Some(output);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing GPUI result")?
}

#[cfg(target_os = "macos")]
#[gpui::test]
#[ignore = "use rust/parity/cli-mac.mjs with the GPUI settings test binary"]
fn hidden_gpui(cx: &mut gpui::TestAppContext) {
    let mut result = || -> Result<()> {
        let pass = env::var("RESONA_CLI_TEST_PASS")?;
        let profile = fixture(&pass)?;
        cx.update(crate::editor::init);
        let window = cx.open_window(size(px(560.), px(410.)), |win, cx| {
            let mut app = Resona::new(profile, win, cx);
            app.open_settings(settings::Tab::Analysis, cx);
            app
        });
        let app = cx.read(|cx| window.entity(cx))?;
        let window: AnyWindowHandle = window.into();
        for &step in steps(&pass) {
            cx.update(|cx| window.update(cx, |_, win, cx| exercise(step, &app, win, cx)))??;
            wait_for_clients(step)?;
        }
        cx.update(|cx| window.update(cx, |_, win, _| win.remove_window()))?;
        Ok(())
    };
    result().unwrap();
}
