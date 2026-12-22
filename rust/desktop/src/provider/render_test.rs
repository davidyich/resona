use super::{
    Analysis, Chat, Editor, Language, Picker, Prompt, Provider, Resona, default_summary_prompt,
    json,
};
use crate::Page;
use crate::{
    Phase, Profile,
    settings::Tab,
    style::{FONT, Palette},
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Keystroke, MouseButton, MouseDownEvent,
    MouseUpEvent, PlatformInput, TextRun, Window, WindowBounds, WindowOptions, font, prelude::*,
    px, size, white,
};
use gpui::{Pixels, Point, ScrollDelta, ScrollEvent, point};
use resona_assistant::ChatRequest;
use serde_json::Value;
use std::{cell::RefCell, rc::Rc, time::Duration};

struct Fixture(&'static str, &'static str);
impl Provider for Fixture {
    fn send(&self, r: ChatRequest<'_>) -> resona_assistant::Result<Value> {
        assert_eq!(r.timeout, Duration::from_secs(30));
        assert_eq!(r.endpoint, self.0);
        assert_eq!(r.body["model"], self.1);
        assert!(!r.body.to_string().contains("PRIVATE"));
        Ok(json!({"choices":[{"message":{"content":"OK"}}]}))
    }
}

#[test]
#[ignore = "uses the system shaper and a hidden GPUI window with D3D11"]
fn native_providers() -> Result<()> {
    let temp = tempfile::Builder::new()
        .prefix("resona-providers-")
        .tempdir()?;
    let args = [
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
        "--size=1080x800".into(),
    ];
    let mut profile = Profile::load_with_args(args.clone())?;
    profile.library.update_settings(json!({
        "listen":false,"cliEnabled":false,"autoSync":false,"recipes":[],"schedules":{},"events":[],
        "meetingKeys":{},"modelsReviewed":true,"onboarded":true,"uiLanguage":"en","theme":"light",
        "assistantEnabled":true,"autoIndex":false,"assistantProvider":"openrouter",
        "assistantModel":"synthetic/private-chat","provider":"openai","models":{"openai":"gpt-6"},
        "effort":{"openai":"none"},"keys":{"openai":"PRIVATE_INITIAL","openrouter":"PRIVATE_ROUTER"},
        "analysisPrompt":"PRIVATE ANALYSIS","summaryPrompt":"PRIVATE SUMMARY"
    }))?;
    let result = Rc::new(RefCell::new(None));
    let out = result.clone();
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
                    app.phase = Phase::Library;
                    app.page = Page::Settings;
                    app.settings_tab = Tab::Analysis;
                    app
                })
            },
        );
        cx.spawn(async move |cx| {
            *out.borrow_mut() = Some(
                async {
                    let window: AnyWindowHandle = open.await?.into();
                    let root = window.update(cx, |v, _, _| {
                        v.downcast::<Resona>().ok().context("missing provider root")
                    })??;
                    for (width, height) in [(1080., 798.), (510., 798.), (560., 410.)] {
                        window.update(cx, |_, win, _| win.resize(size(px(width), px(height))))?;
                        for _ in 0..50 {
                            if window.update(cx, |_, win, _| {
                                (win.viewport_size().width - px(width)).abs() < px(2.)
                                    && (win.viewport_size().height - px(height)).abs() < px(2.)
                            })? {
                                break;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(10))
                                .await;
                        }
                        window.update(cx, |_, win, cx| measure(&root, win, cx))??;
                    }
                    window.update(cx, |_, win, cx| small_window(&root, win, cx))??;
                    window.update(cx, |_, win, cx| exercise(&root, win, cx))??;
                    for _ in 0..120 {
                        if window.update(cx, |_, _, cx| {
                            root.read(cx).provider.as_ref().unwrap().check.is_none()
                        })? {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(10))
                            .await;
                    }
                    window.update(cx, |_, win, cx| -> Result<()> {
                        root.update(cx, |app, cx| -> Result<()> {
                            let f = app.provider.as_ref().unwrap();
                            let p = app.profile.library.settings();
                            ensure!(
                                p["assistantModel"] == "synthetic/private-chat"
                                    && p["provider"] == "openai"
                                    && p["keys"]["openai"] == "PRIVATE_INITIAL"
                            );
                            let (target, ok, message) =
                                f.status.as_ref().context("missing check outcome")?;
                            ensure!(
                                *target == Chat
                                    && *ok
                                    && message.contains("openai/probe")
                                    && !message.contains("PRIVATE")
                            );
                            let before = app.profile.library.revision();
                            app.fixture_cleanup("openai", true, cx);
                            app.save_provider(cx);
                            ensure!(
                                app.error.take().is_some()
                                    && app.profile.library.revision() == before
                            );
                            app.fixture_cleanup("deepseek", true, cx);
                            app.save_provider(cx);
                            let prefs = app.profile.library.settings();
                            ensure!(
                                prefs["dictationCleanup"] == true
                                    && prefs["cleanupModel"] == "synthetic-cleanup"
                                    && prefs["keys"]["deepseek"] == "PRIVATE_DEEPSEEK"
                                    && prefs["cleanupProvider"] == "deepseek"
                                    && !app.cleanup_dirty(cx)
                            );
                            let after = app.profile.library.revision();
                            app.remove_provider_key(3, cx);
                            app.save_provider(cx);
                            ensure!(
                                app.error.take().is_some()
                                    && app.profile.library.revision() == after
                            );
                            app.fixture_cleanup("deepseek", false, cx);
                            app.save_provider(cx);
                            ensure!(
                                app.profile.library.settings()["dictationCleanup"] == false
                                    && app.profile.library.settings()["keys"]["deepseek"] == ""
                            );
                            app.provider.as_mut().unwrap().fixture_key(
                                "deepseek",
                                "PRIVATE_DEEPSEEK",
                                cx,
                            );
                            app.fixture_cleanup("deepseek", true, cx);
                            app.save_provider(cx);
                            ensure!(
                                app.notification.is_some()
                                    && !app.provider.as_ref().unwrap().dirty(cx)
                            );
                            Ok(())
                        })?;
                        win.remove_window();
                        Ok(())
                    })??;
                    Ok::<_, anyhow::Error>(())
                }
                .await,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result.take().context("missing provider test")??;
    let check = Profile::load_with_args(args)?;
    let p = check.library.settings();
    ensure!(
        p["assistantProvider"] == "polza"
            && p["assistantModel"] == "openai/probe"
            && p["assistantModels"]["openrouter"] == "synthetic/new-chat"
    );
    ensure!(
        p["provider"] == "deepseek"
            && p["models"]["openai"] == "gpt-6.1"
            && p["models"]["deepseek"] == "deepseek-v4-pro"
    );
    ensure!(p["effort"]["deepseek"] == "high" && p["assistantEffort"]["openrouter"] == "none");
    ensure!(p["analysisPrompt"] == "" && p["summaryPrompt"] == default_summary_prompt("ru"));
    ensure!(
        p["dictationCleanup"] == true
            && p["cleanupProvider"] == "deepseek"
            && p["cleanupModel"] == "synthetic-cleanup"
    );
    ensure!(
        p["keys"]["openai"] == ""
            && p["keys"]["polza"] == "PRIVATE_POLZA"
            && p["keys"]["openrouter"] == "PRIVATE_ROUTER"
    );
    Ok(())
}

fn measure(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    for l in [Language::En, Language::Ru] {
        let font = font(FONT);
        let ts = win.text_system();
        let id = ts.resolve_font(&font);
        let text = l.t(
            "Рассуждения · Ёж и чай · Проверяем…",
            "Reasoning · OpenRouter · Testing…",
        );
        let line = ts.layout_line(
            text,
            px(13.),
            &[TextRun {
                len: text.len(),
                font: font.clone(),
                color: white(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        );
        ensure!(
            ts.get_font_for_id(id)
                .is_some_and(|resolved| resolved.family.as_ref() == FONT)
                && !line.runs.is_empty()
                && line
                    .runs
                    .iter()
                    .all(|r| crate::style::typography::matches_face(ts, &font, r.font_id)),
            "unexpected fallback in {text}: expected {id:?} {:?}, got {:?}",
            ts.get_font_for_id(id),
            line.runs
                .iter()
                .map(|run| (run.font_id, ts.get_font_for_id(run.font_id)))
                .collect::<Vec<_>>()
        );
        for (dark, glass) in [(false, true), (false, false), (true, true), (true, false)] {
            root.update(cx, |app, cx| {
                app.lang = l;
                app.palette = Palette::new(dark);
                app.save_setting(
                    json!({"uiLanguage":l.code(),"theme":if dark{"dark"}else{"light"},"glass":glass}),
                    cx,
                );
            });
            win.draw(cx).clear(cx);
            let app = root.read(cx);
            ensure!(app.palette.glass == glass && (app.palette.secondary.a < 1.) == glass);
            let a = &app.appearance;
            let col = app.main_width() < px(560.);
            for keys in [
                [
                    "analysis-provider",
                    "analysis-model",
                    "analysis-effort",
                    "analysis-key",
                ],
                ["chat-provider", "chat-model", "chat-effort", "chat-key"],
            ] {
                for &k in &keys[..3] {
                    a.check_controls(k, win, 34., 1)?;
                }
                a.check_controls(keys[3], win, 34., 3)?;
                let bounds = keys.map(|k| a.observed_bounds(k, 0).unwrap());
                ensure!(
                    bounds[..3].windows(2).all(|pair| if col {
                        pair[0].bottom() <= pair[1].top()
                    } else {
                        pair[0].right() <= pair[1].left()
                            && (pair[0].top() - pair[1].top()).abs() <= px(1.)
                    }),
                    "fields overlap {bounds:?}"
                );
                ensure!(
                    bounds[2].bottom() <= bounds[3].top(),
                    "key overlaps input {bounds:?}"
                );
            }
            ensure!(!app.provider.as_ref().unwrap().dirty(cx));
        }
    }
    Ok(())
}

fn click(point: Point<Pixels>, win: &mut Window, cx: &mut App) {
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position: point,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position: point,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let trigger = root
        .read(cx)
        .appearance
        .observed_bounds("analysis-provider", 0)
        .context("missing provider control")?;
    let point = trigger.center();
    ensure!(point.y > px(0.) && point.y < win.viewport_size().height);
    click(point, win, cx);
    ensure!(
        root.read(cx).provider.as_ref().unwrap().picker == Some(Picker::Provider(Analysis)),
        "picker did not open"
    );
    let form = root.read(cx).provider.as_ref().unwrap();
    let initial = form.selected(Analysis);
    let list = form.cursor.scroll.bounds();
    let gap = (list.top() - trigger.bottom()).max(trigger.top() - list.bottom());
    ensure!(
        (gap - px(5.)).abs() <= px(1.) && list.size.width >= trigger.size.width,
        "analysis picker {list:?}, trigger {trigger:?}"
    );
    ensure!(win.dispatch_keystroke(Keystroke::parse("end")?, cx));
    win.draw(cx).clear(cx);
    let form = root.read(cx).provider.as_ref().unwrap();
    ensure!(form.cursor.index == super::PROVIDERS.len() - 1 && form.selected(Analysis) == initial);
    ensure!(win.dispatch_keystroke(Keystroke::parse("escape")?, cx));
    ensure!(
        root.read(cx)
            .provider
            .as_ref()
            .is_some_and(|p| p.picker.is_none()),
        "escape did not close the picker"
    );
    root.update(cx,|app,cx|->Result<()>{
        let form=app.provider.as_ref().unwrap();
        for secret in &form.keys {ensure!(secret.field.read(cx).value().is_empty());}
        let set=|field:&Entity<Editor>,value:&str,cx:&mut Context<Resona>|field.update(cx,|editor,cx|editor.set_value(value.into(),cx));
        set(&form.models[0][0],"gpt-6.1",cx);
        set(&form.models[1][2],"synthetic/new-chat",cx);
        app.change_provider(Picker::Effort(Chat),"none",cx);
        app.change_provider(Picker::Provider(Analysis),"deepseek",cx);
        app.change_provider(Picker::Provider(Chat),"deepseek",cx);
        let form=app.provider.as_ref().unwrap();
        set(&form.models[0][3],"deepseek-v4-pro",cx);
        set(&form.keys[3].field,"PRIVATE_DEEPSEEK",cx);
        app.change_provider(Picker::Effort(Analysis),"high",cx);
        app.profile.library.update_settings(json!({"models":{"polza":"background"},"assistantModels":{"deepseek":"background-chat"}}))?;
        app.refresh_provider(cx);
        let form=app.provider.as_ref().unwrap();
        ensure!(form.models[0][1].read(cx).value()=="background" && form.models[0][0].read(cx).value()=="gpt-6.1");
        ensure!(form.models[1][3].read(cx).value()=="background-chat" && form.models[1][2].read(cx).value()=="synthetic/new-chat");
        ensure!(form.probe(Analysis,app.profile.library.settings(),cx).unwrap().effort()=="high");
        ensure!(form.probe(Chat,app.profile.library.settings(),cx).unwrap().name()=="background-chat");
        app.test_provider(Analysis,Fixture("https://api.deepseek.com","deepseek-v4-pro"),cx);
        app.change_provider(Picker::Provider(Chat),"polza",cx);
        app.remove_provider_key(0,cx);
        app.reset_prompt(Prompt::Analysis,cx);
        app.reset_prompt(Prompt::Summary,cx);
        let f=app.provider.as_ref().unwrap();
        set(&f.models[1][1],"openai/probe",cx);
        set(&f.keys[1].field,"PRIVATE_POLZA",cx);
        let prefs=app.profile.library.settings();
        let mut scheduled=prefs.clone();
        scheduled["schedules"]["daily"]=json!({"enabled":true,"provider":"openai"});
        ensure!(f.validate(&scheduled,None,cx).is_err());
        set(&f.prompts[1],&"😀".repeat(3001),cx);
        ensure!(f.validate(prefs,None,cx).is_err());
        app.reset_prompt(Prompt::Summary,cx);
        app.test_provider(Chat,Fixture("https://polza.ai/api/v1","openai/probe"),cx);
        Ok(())
    })
}

fn scroll(win: &mut Window, cx: &mut App, position: Point<Pixels>, delta: Point<Pixels>) {
    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(delta),
            ..Default::default()
        }),
        cx,
    );
    win.draw(cx).clear(cx);
}

fn small_window(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    ensure!(
        (win.viewport_size().width - px(560.)).abs() <= px(2.)
            && (win.viewport_size().height - px(410.)).abs() <= px(2.)
    );
    let area = win.viewport_size();
    let bounds = |id, i, cx: &App| {
        root.read(cx)
            .appearance
            .observed_bounds(id, i)
            .with_context(|| format!("missing {id} #{i}"))
    };
    let up = point(px(0.), px(10_000.));
    let down = point(px(0.), px(-10_000.));
    // Inside the scrollport's 12 px left padding, clear of nested input fields.
    let wheel = point(crate::settings::inset(area.width) - px(6.), px(245.));
    for l in [Language::En, Language::Ru] {
        root.update(cx, |app, cx| {
            app.lang = l;
            app.save_setting(json!({"uiLanguage":l.code()}), cx);
        });
        win.draw(cx).clear(cx);
        for tab in [
            Tab::System,
            Tab::Appearance,
            Tab::Features,
            Tab::Voice,
            Tab::Data,
            #[cfg(feature = "test-channel")]
            Tab::Testing,
            Tab::Analysis,
        ] {
            let i = tab as usize;
            let mut b = bounds("settings-tabs", i, cx)?;
            if b.right() > area.width - px(16.) || b.left() < px(16.) {
                scroll(
                    win,
                    cx,
                    point(px(140.), b.center().y),
                    point(px(250.) - b.center().x, px(0.)),
                );
                b = bounds("settings-tabs", i, cx)?;
            }
            ensure!(
                b.left() >= px(15.)
                    && b.right() <= area.width - px(15.)
                    && (b.size.height - px(34.)).abs() <= px(1.),
                "tab {i} clipped at {b:?}"
            );
            click(b.center(), win, cx);
            ensure!(
                root.read(cx).settings_tab == tab,
                "tab {i} did not activate"
            );
            scroll(win, cx, wheel, down);
            let mut last = bounds("settings-content", 0, cx)?;
            for k in 1..16 {
                if let Some(b) = root
                    .read(cx)
                    .appearance
                    .observed_bounds("settings-content", k)
                {
                    last = b;
                } else {
                    break;
                }
            }
            ensure!(
                last.bottom() <= area.height - px(29.),
                "tab {i} failed to scroll to final group {last:?}"
            );
            scroll(win, cx, wheel, up);
            let first = bounds("settings-content", 0, cx)?;
            ensure!(
                first.top() >= b.bottom() && first.top() < area.height,
                "tab {i} failed to return to start {first:?}"
            );
        }
        root.update(cx, |app, cx| {
            let f = app.provider.as_mut().unwrap();
            f.models[0][0].update(cx, |e, cx| e.set_value("m".repeat(200), cx));
            f.prompts[1].update(cx, |e, cx| e.set_value("абв ".repeat(1_500), cx));
            f.choices["autoIndex"] = true.into();
            ensure!(f.validate(app.profile.library.settings(), None, cx).is_ok());
            Ok::<_, anyhow::Error>(())
        })?;
        win.draw(cx).clear(cx);
        let actions = [
            bounds("settings-actions", 0, cx)?,
            bounds("settings-actions", 1, cx)?,
        ];
        ensure!(actions[0].right() <= actions[1].left());
        for action in actions {
            ensure!(
                (action.size.height - px(34.)).abs() <= px(1.)
                    && (action.bottom() - area.height + px(42.)).abs() <= px(1.),
                "settings action not anchored above the status row: {action:?}"
            );
        }
        for id in [
            "analysis-model",
            "analysis-key",
            "chat-model",
            "chat-key",
            "objects-mode",
        ] {
            let field = bounds(id, 0, cx)?;
            scroll(win, cx, wheel, point(px(0.), px(224.) - field.center().y));
            let field = bounds(id, 0, cx)?;
            ensure!(
                actions[0] == bounds("settings-actions", 0, cx)?
                    && actions[1] == bounds("settings-actions", 1, cx)?,
                "settings actions moved"
            );
            ensure!(
                field.top() >= px(88.) && field.bottom() <= actions[0].top(),
                "cannot reach {id} {field:?}"
            );
        }
        scroll(win, cx, wheel, down);
        let revision = root.read(cx).profile.library.revision();
        let mic = root.read(cx).voice_mic_id().to_owned();
        root.update(cx, |app, cx| {
            app.stage_voice_mic("fixture-voice-device", cx);
            app.fixture_cleanup("openai", true, cx);
        });
        click(
            bounds("settings-tabs", Tab::Features as usize, cx)?.center(),
            win,
            cx,
        );
        let switch = bounds("meetingsEnabled", 1, cx)?;
        click(switch.center(), win, cx);
        ensure!(
            root.read(cx).appearance.dirty()
                && root.read(cx).voice_dirty()
                && root.read(cx).cleanup_dirty(cx)
                && root.read(cx).provider.as_ref().unwrap().dirty(cx)
        );
        click(actions[0].center(), win, cx);
        ensure!(
            !root.read(cx).settings_changed(cx)
                && root.read(cx).profile.library.revision() == revision
                && root.read(cx).voice_mic_id() == mic,
            "cancel left stale edits"
        );
        click(
            bounds("settings-tabs", Tab::Analysis as usize, cx)?.center(),
            win,
            cx,
        );
        scroll(win, cx, wheel, up);
        root.update(cx, |app, cx| {
            ensure!(app.profile.library.settings()["autoIndex"] == false);
            let prefs = app.profile.library.settings();
            let none = json!({"uiLanguage":l.code()});
            let fresh = super::ProviderForm::from_settings(&none, None, l, cx);
            ensure!(fresh.validate(&none, None, cx).is_ok() && !fresh.dirty(cx));
            ensure!(fresh.probe(Analysis, &none, cx).is_err());
            app.provider = Some(super::ProviderForm::from_settings(prefs, None, l, cx));
            cx.notify();
            Ok::<_, anyhow::Error>(())
        })?;
        win.draw(cx).clear(cx);
    }
    Ok(())
}
