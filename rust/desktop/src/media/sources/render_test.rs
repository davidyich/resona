use super::{Application, Kind, Microphone, Picker, Selection};
use crate::{
    Resona,
    compact::render_test::{click, hidden, hidden_steps},
    media::Update,
    style::{Language, Palette},
};
use anyhow::{Context as _, Result, ensure};
use gpui::{App, Context, Div, Entity, Window, div, prelude::*, px};
use std::sync::atomic::Ordering;

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    div()
        .w(px(480.))
        .h(px(420.))
        .relative()
        .children(app.audio_sources(cx))
}

fn picker(app: &Resona) -> Result<&Picker> {
    app.media
        .sources
        .picker
        .as_ref()
        .context("missing source picker")
}

fn fill(
    app: &mut Resona,
    cx: &mut Context<Resona>,
    calls: &[Application],
    device: Option<Microphone>,
) -> Result<()> {
    app.open_sources(false, cx);
    let picker = app
        .media
        .sources
        .picker
        .as_mut()
        .context("cannot open picker")?;
    picker.apps = Some(calls.to_vec());
    picker.devices = Some(device.into_iter().collect());
    picker.loading = false;
    picker.loading_apps = false;
    cx.notify();
    Ok(())
}

#[test]
#[ignore = "hidden GPUI host with a simulated device inventory and recording"]
fn hidden_source_choices_survive_a_failed_and_a_one_off_live_switch() -> Result<()> {
    hidden(render, exercise)
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let calls = [10, 20].map(|pid| Application {
        pid,
        name: "Call".into(),
    });
    let usb = Microphone {
        id: "USB".into(),
        name: "Conference microphone".into(),
        ..Default::default()
    };
    let expected = Selection {
        apps: calls.to_vec(),
        mic: true,
        mic_id: usb.id.clone(),
    };
    let press = |x, y, win: &mut Window, cx: &mut App| {
        win.refresh();
        win.draw(cx).clear(cx);
        click(x, y, win, cx);
    };
    let choose_mic = |index, win: &mut Window, cx: &mut App| -> Result<()> {
        win.refresh();
        win.draw(cx).clear(cx);
        let list = &picker(root.read(cx))?.mic_scroll;
        let b = list
            .bounds_for_item(index)
            .with_context(|| format!("missing microphone option {index}"))?;
        ensure!(b.size.height == px(32.) && b.right() < px(480.));
        let point = b.center() + list.offset();
        click(point.x.into(), point.y.into(), win, cx);
        Ok(())
    };
    for (lang, dark, glass) in [
        (Language::En, false, false),
        (Language::Ru, true, true),
        (Language::En, true, false),
        (Language::Ru, false, true),
    ] {
        root.update(cx, |app, cx| {
            app.lang = lang;
            let p = Palette::new(dark);
            app.palette = if glass { p.with_glass() } else { p };
            fill(app, cx, &calls, Some(usb.clone()))
        })?;
        // Whole system, first Call, then both. Equal names must not alias PIDs.
        press(74., 202., win, cx);
        ensure!(picker(root.read(cx))?.next.apps.is_empty());
        press(74., 268., win, cx);
        ensure!(picker(root.read(cx))?.next.apps == calls[..1]);
        press(74., 300., win, cx);
        ensure!(picker(root.read(cx))?.next.apps == calls);
        press(64., 348., win, cx);
        ensure!(picker(root.read(cx))?.choosing_mic());
        ensure!(
            picker(root.read(cx))?
                .mic_options
                .iter()
                .any(|f| f.is_focused(win))
        );
        #[cfg(feature = "gpu-probe")]
        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
            let image = win.render_to_image()?;
            let scale = win.scale_factor();
            image::imageops::crop_imm(&image, 0, 0, (480. * scale) as u32, (420. * scale) as u32)
                .to_image()
                .save(std::path::PathBuf::from(dir).join(format!("mic-{glass}-{dark}.png")))?;
        }
        for (key, index) in [("end", 2), ("down", 0), ("up", 2), ("home", 0)] {
            win.dispatch_keystroke(gpui::Keystroke::parse(key)?, cx);
            win.draw(cx).clear(cx);
            ensure!(
                picker(root.read(cx))?.mic_options[index].is_focused(win),
                "{key}"
            );
        }
        win.dispatch_keystroke(gpui::Keystroke::parse("escape")?, cx);
        win.draw(cx).clear(cx);
        ensure!(
            !picker(root.read(cx))?.choosing_mic() && picker(root.read(cx))?.next.apps == calls
        );
        ensure!(picker(root.read(cx))?.mic_trigger.is_focused(win));
        win.dispatch_keystroke(gpui::Keystroke::parse("down")?, cx);
        win.draw(cx).clear(cx);
        ensure!(picker(root.read(cx))?.mic_options[0].is_focused(win));
        let keystroke = gpui::Keystroke::parse("enter")?;
        win.dispatch_keystroke(keystroke.clone(), cx);
        win.dispatch_event(
            gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
            cx,
        );
        win.draw(cx).clear(cx);
        ensure!(!picker(root.read(cx))?.choosing_mic());
        ensure!(picker(root.read(cx))?.next.mic_id.is_empty());
        press(64., 348., win, cx);
        ensure!(picker(root.read(cx))?.choosing_mic(), "reopen by click");
        choose_mic(2, win, cx)?;
        ensure!(!picker(root.read(cx))?.choosing_mic());
        ensure!(picker(root.read(cx))?.next == expected);
        press(245., 348., win, cx);
        ensure!(root.read(cx).media.sources.picker.is_none());
        ensure!(root.read(cx).preferred(Kind::Meeting) == expected);
        let note = root.read(cx).preferred(Kind::Note);
        ensure!(note.mic && note.mic_id == usb.id && note.apps.is_empty());

        let (id, control) = root.update(cx, |app, cx| -> Result<_> {
            let id = app.synthetic_recording(cx)?;
            let active = app.media.active.as_mut().context("capture missing")?;
            active.input = Some(expected.clone());
            let control = active.control.clone();
            control.ready.store(true, Ordering::Release);
            fill(app, cx, &calls, None)?;
            ensure!(picker(app)?.selected_device_missing());
            Ok((id, control))
        })?;
        press(74., 202., win, cx);
        press(64., 348., win, cx);
        // A tentative change to system default followed by "none" must
        // remember the confirmed device, not the uncommitted default.
        choose_mic(0, win, cx)?;
        ensure!(picker(root.read(cx))?.next.mic_id.is_empty());
        press(64., 348., win, cx);
        choose_mic(1, win, cx)?;
        let mut once = picker(root.read(cx))?.next.clone();
        once.mic_id = usb.id.clone();
        ensure!(!once.mic && once.apps.is_empty(), "{once:?}");
        press(245., 348., win, cx);
        ensure!(control.switching.load(Ordering::Acquire));
        ensure!(control.take_request() == Some(once.clone()));
        root.update(cx, |app, cx| -> Result<()> {
            app.receive(
                &id,
                false,
                Update::InputChanged(Err(resona_audio::Error::Device(
                    "mic: The chosen microphone is unavailable.".to_owned(),
                ))),
                cx,
            );
            ensure!(!picker(app)?.saving);
            ensure!(
                app.error.take().as_deref()
                    == Some(lang.t(
                        "Выбранный микрофон недоступен.",
                        "The chosen microphone is unavailable."
                    ))
            );
            ensure!(app.media.active.as_ref().and_then(|a| a.input.as_ref()) == Some(&expected));
            Ok(())
        })?;
        press(245., 348., win, cx);
        ensure!(control.switching.load(Ordering::Acquire));
        ensure!(control.take_request() == Some(once.clone()));
        root.update(cx, |app, cx| -> Result<()> {
            app.receive(&id, false, Update::InputChanged(Ok(once.clone())), cx);
            ensure!(!control.switching.load(Ordering::Acquire));
            let source = app
                .media
                .dictation_source(&usb.id, std::time::Instant::now())?;
            let crate::media::Source::Live(Kind::Dictation, mic) = source else {
                anyhow::bail!("a system-only meeting must not lend its stream to dictation");
            };
            ensure!(mic.input().args(false) == ["record", "mic", "0", "USB"]);
            ensure!(once.input().args(true)[1] == "system");
            ensure!(app.media.sources.picker.is_none());
            ensure!(app.media.active.as_ref().and_then(|a| a.input.as_ref()) == Some(&once));
            app.receive(
                &id,
                false,
                Update::Done(Err(resona_audio::Error::Canceled)),
                cx,
            );
            ensure!(app.preferred(Kind::Meeting) == expected);
            ensure!(app.preferred(Kind::Dictation).mic_id == usb.id);
            Ok(())
        })?;

        let (id, control) = root.update(cx, |app, cx| -> Result<_> {
            let id = app.synthetic_recording(cx)?;
            let active = app.media.active.as_mut().unwrap();
            active.kind = Kind::Note;
            active.input = Some(note.clone());
            let control = active.control.clone();
            control.ready.store(true, Ordering::Release);
            fill(app, cx, &[], Some(usb.clone()))?;
            Ok((id, control))
        })?;
        choose_mic(0, win, cx)?;
        ensure!(picker(root.read(cx))?.saving && picker(root.read(cx))?.next == note);
        ensure!(control.switching.load(Ordering::Acquire));
        ensure!(control.take_request() == Some(Selection::default()));
        root.update(cx, |app, cx| -> Result<()> {
            app.receive(
                &id,
                false,
                Update::InputChanged(Err(resona_audio::Error::Unavailable)),
                cx,
            );
            ensure!(app.error.is_none());
            ensure!(picker(app)?.failed && !picker(app)?.saving && picker(app)?.next == note);
            ensure!(app.media.active.as_ref().and_then(|a| a.input.as_ref()) == Some(&note));
            Ok(())
        })?;
        choose_mic(0, win, cx)?;
        ensure!(!picker(root.read(cx))?.failed && picker(root.read(cx))?.saving);
        ensure!(control.switching.load(Ordering::Acquire));
        let accepted = control.take_request().context("missing note retry")?;
        root.update(cx, |app, cx| -> Result<()> {
            app.receive(&id, false, Update::InputChanged(Ok(accepted)), cx);
            ensure!(app.media.sources.picker.is_none());
            fill(app, cx, &[], Some(usb.clone()))?;
            ensure!(picker(app)?.next == Selection::default());
            Ok(())
        })?;
        choose_mic(0, win, cx)?;
        ensure!(
            root.read(cx).media.sources.picker.is_none()
                && !control.switching.load(Ordering::Acquire)
        );
        root.update(cx, |app, cx| -> Result<()> {
            app.receive(
                &id,
                false,
                Update::Done(Err(resona_audio::Error::Canceled)),
                cx,
            );
            ensure!(app.preferred(Kind::Note) == note && app.preferred(Kind::Meeting) == expected);
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "hidden GPUI, synthetic application and recording identities"]
fn hidden_reused_pid_rejects_live_switch_then_revalidates_both_apps() -> Result<()> {
    let calls = [10, 20].map(|pid| Application {
        pid,
        name: "Call".into(),
    });
    let mut stage = 0;
    hidden_steps(render, move |root, win, cx| {
        if stage == 0 {
            root.update(cx, |app, cx| -> Result<()> {
                app.synthetic_recording(cx)?;
                let active = app.media.active.as_mut().unwrap();
                active.input = Some(Selection::default());
                active.control.ready.store(true, Ordering::Release);
                fill(app, cx, &calls, None)?;
                app.media.sources.applications = Some(vec![
                    calls[0].clone(),
                    Application {
                        pid: 20,
                        name: "Different app".into(),
                    },
                ]);
                Ok(())
            })?;
            for (x, y) in [(74., 268.), (74., 300.), (245., 348.)] {
                win.refresh();
                win.draw(cx).clear(cx);
                click(x, y, win, cx);
            }
            ensure!(picker(root.read(cx))?.saving);
            stage = 1;
            return Ok(false);
        }
        if stage == 1 {
            if picker(root.read(cx))?.saving {
                return Ok(false);
            }
            root.update(cx, |app, cx| -> Result<()> {
                ensure!(
                    app.error.take().as_deref()
                        == Some("An app is no longer available. Select audio sources again.")
                );
                let current = app.media.active.as_ref().unwrap();
                ensure!(
                    current.input == Some(Selection::default())
                        && current.control.take_request().is_none()
                );
                ensure!(picker(app)?.next.apps == calls);
                app.media.sources.applications = Some(calls.to_vec());
                app.tray_pause();
                cx.notify();
                Ok(())
            })?;
            win.refresh();
            win.draw(cx).clear(cx);
            click(245., 348., win, cx);
            stage = 2;
            return Ok(false);
        }
        root.update(cx, |app, cx| -> Result<bool> {
            let current = app.media.active.as_ref().context("lost recording")?;
            if !current.control.switching.load(Ordering::Acquire) {
                ensure!(app.error.is_none(), "retry failed: {:?}", app.error);
                return Ok(false);
            }
            let id = current.id.clone();
            let next = current.control.take_request().context("missing request")?;
            ensure!(next.input().args(true) == ["record", "both", "10,20"]);
            ensure!(current.input == Some(Selection::default()));
            app.receive(&id, false, Update::InputChanged(Ok(next.clone())), cx);
            ensure!(app.recording_state() == Some(true));
            ensure!(app.media.sources.picker.is_none());
            ensure!(app.media.active.as_ref().unwrap().input == Some(next));
            ensure!(app.preferred(Kind::Meeting).apps.is_empty());
            app.receive(
                &id,
                false,
                Update::Done(Err(resona_audio::Error::Canceled)),
                cx,
            );
            Ok(true)
        })
    })
}
