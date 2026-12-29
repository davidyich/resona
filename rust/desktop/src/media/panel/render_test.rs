use crate::{
    Resona,
    compact::render_test::{click, hidden},
    media::{Active, Control, Update},
    style::{Language, Palette},
};
use anyhow::{Result, ensure};
use gpui::{App, Bounds, Context, Div, Entity, Pixels, Window, div, prelude::*, px};
use gpui::{IntoElement, RenderOnce, WeakEntity, size};
use resona_audio::{CaptureState, Channel, Kind, Track, encode};
use serde_json::json;
use std::cell::Cell;
use std::{
    cell::RefCell,
    sync::{Arc, atomic::Ordering},
};

thread_local! {
    static WORKSPACE: Cell<Option<f32>> = const { Cell::new(None) };
    static PANEL: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
}

#[derive(IntoElement)]
struct Workspace(WeakEntity<Resona>, f32);

impl RenderOnce for Workspace {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0
            .update(cx, |app, cx| {
                let frame = size(px(self.1), px(420.));
                app.profile.size = frame;
                app.workspace(frame, win, cx)
            })
            .unwrap()
    }
}

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    if let Some(width) = WORKSPACE.get() {
        return div()
            .w(px(width))
            .h(px(420.))
            .child(Workspace(cx.weak_entity(), width));
    }
    div()
        .w(px(196.))
        .flex()
        .flex_col()
        .items_start()
        .child(app.recorder_panel(cx))
        .on_children_prepainted(|bounds, _, _| {
            PANEL.replace(bounds);
        })
}

fn measure(win: &mut Window, cx: &mut App, height: f32) -> Result<()> {
    let start = std::time::Instant::now();
    loop {
        PANEL.take();
        win.refresh();
        win.draw(cx).clear(cx);
        let bounds = PANEL.take();
        if bounds.len() == 1 && bounds[0].size == size(px(196.), px(height)) {
            return Ok(());
        }
        ensure!(
            start.elapsed().as_millis() < 340,
            "expected {height} in sidebar, got {bounds:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
#[ignore = "hidden GPUI host with simulated capture events and no input devices"]
fn hidden_recorder_sidebar() -> Result<()> {
    hidden(render, exercise)
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    for lang in [Language::En, Language::Ru] {
        for dark in [true, false] {
            root.update(cx, |app, cx| {
                app.lang = lang;
                app.palette = Palette::new(dark);
                cx.notify();
            });
            measure(win, cx, 74.)?;
            click(143., 17., win, cx);
            ensure!(root.read(cx).source_kind() == Kind::Note);
            click(52., 17., win, cx);
            ensure!(root.read(cx).source_kind() == Kind::Meeting);
        }
    }
    for (meetings, notes, kind) in [(false, true, Kind::Note), (true, false, Kind::Meeting)] {
        root.update(cx, |app, cx| -> Result<()> {
            app.profile
                .library
                .update_settings(json!({"meetingsEnabled":meetings,"voiceNotesEnabled":notes}))?;
            ensure!(app.source_kind() == kind);
            ensure!(app.recorder_modes(false, cx).is_none());
            ensure!(app.recorder_modes(true, cx).is_none());
            cx.notify();
            Ok(())
        })?;
        measure(win, cx, 34.)?;
        click(17., 17., win, cx);
        ensure!(root.read(cx).source_menu_kind() == Some(kind));
        root.update(cx, |app, cx| app.close_audio_sources(cx));
    }
    let control = Arc::new(Control::default());
    root.update(cx, |app, cx| -> Result<()> {
        app.profile
            .library
            .update_settings(json!({"meetingsEnabled":true,"voiceNotesEnabled":true}))?;
        app.media.dictation = Some(Active {
            id: "dictation".into(),
            control: control.clone(),
            live: true,
            elapsed: 0.,
            submit: None,
            input: None,
            kind: Kind::Dictation,
        });
        app.dictation.start("dictation", true);
        cx.notify();
        Ok(())
    })?;
    measure(win, cx, 74.)?;
    click(138., 58., win, cx);
    ensure!(!control.pause.load(Ordering::Acquire));
    let state = CaptureState {
        kind: Kind::Dictation,
        elapsed: 3500.,
        has_mic: true,
        paused: false,
        mic: 0.23,
        system: 0.,
        quiet: None,
    };
    root.update(cx, |app, cx| {
        control.ready.store(true, Ordering::Release);
        app.dictation.tick("dictation", &state);
        cx.notify();
    });
    measure(win, cx, 74.)?;
    click(138., 58., win, cx);
    ensure!(control.pause.load(Ordering::Acquire));
    click(179., 58., win, cx);
    ensure!(control.stopped_at().is_some());
    let id = root.update(cx, |app, cx| {
        app.media.dictation = None;
        app.dictation.finish("dictation", true, false);
        app.synthetic_recording(cx)
    })?;
    for (screen, height) in [(480., 248.), (640., 280.), (1000., 382.)] {
        root.update(cx, |app, cx| {
            app.profile.size.height = px(screen);
            app.receive(
                &id,
                false,
                Update::Tick(CaptureState {
                    kind: Kind::Meeting,
                    elapsed: 3_601_000.,
                    quiet: Some(2),
                    ..state.clone()
                }),
                cx,
            );
            assert_eq!(app.quiet_prompt(), Some((id.as_str(), 2)));
            assert!(app.windows.quiet_notification().is_some());
        });
        measure(win, cx, height)?;
    }
    let meeting = root.read(cx).media.active.as_ref().unwrap().control.clone();
    meeting.ready.store(true, Ordering::Release);
    click(156., 312., win, cx);
    ensure!(
        meeting.keep.load(Ordering::Acquire),
        "continue without sound"
    );
    click(136., 357., win, cx);
    ensure!(meeting.pause.load(Ordering::Acquire), "pause");
    click(171., 357., win, cx);
    ensure!(meeting.stopped_at().is_some(), "stop");
    root.update(cx, |app, cx| {
        app.receive(&id, false, Update::Done(Ok(false)), cx);
        assert!(app.quiet_prompt().is_none());
        assert!(app.windows.quiet_notification().is_none());
    });
    for width in [780., 781.] {
        for close in [false, true] {
            workspace_cycle(root, win, cx, width, close)?;
        }
    }
    WORKSPACE.set(None);
    Ok(())
}

fn workspace_cycle(
    root: &Entity<Resona>,
    win: &mut Window,
    cx: &mut App,
    width: f32,
    close: bool,
) -> Result<()> {
    WORKSPACE.set(Some(width));
    let narrow = width <= 780.;
    let visible = |app: &Resona| if narrow { app.drawer } else { !app.collapsed };
    let draw = |win: &mut Window, cx: &mut App| {
        win.refresh();
        win.draw(cx).clear(cx);
    };
    root.update(cx, |app, cx| {
        app.drawer = false;
        app.collapsed = true;
        cx.notify();
    });
    draw(win, cx);
    ensure!(!visible(root.read(cx)));
    let id = root.update(cx, |app, cx| app.synthetic_recording(cx))?;
    draw(win, cx);
    ensure!(visible(root.read(cx)), "did not auto-open at {width}");
    if close {
        // The docked sidebar slides in over 245 ms. Its close button must be
        // clickable at its final position once the window has settled.
        std::thread::sleep(std::time::Duration::from_millis(265));
        draw(win, cx);
        if narrow {
            click(290., 90., win, cx);
        } else {
            click(190., 25., win, cx);
        }
        ensure!(!visible(root.read(cx)), "manual collapse at {width}");
    }
    for paused in [true, false] {
        root.update(cx, |app, cx| {
            let control = &app.media.active.as_ref().unwrap().control;
            control.ready.store(true, Ordering::Release);
            app.tray_pause();
            assert_eq!(app.recording_state(), Some(paused));
            app.receive(
                &id,
                false,
                Update::Tick(CaptureState {
                    kind: Kind::Meeting,
                    elapsed: 1000.,
                    has_mic: true,
                    paused,
                    mic: 0.1,
                    system: 0.1,
                    quiet: None,
                }),
                cx,
            );
        });
        draw(win, cx);
        ensure!(
            visible(root.read(cx)) != close,
            "visibility changed while paused={paused}, width={width}"
        );
    }
    root.update(cx, |app, cx| -> Result<()> {
        app.tray_stop();
        let data = [111i16; 160];
        let track = Track {
            channel: Channel::Mic,
            name: "mic-000000.flac".into(),
            start: 0.,
            samples: data.len(),
        };
        ensure!(!app.receive(&id, false, Update::Track(track, encode(&data)?), cx));
        ensure!(app.receive(&id, false, Update::Done(Ok(false)), cx));
        let entry = app.profile.library.get(&id).unwrap();
        ensure!(entry.status == "pending" && entry.duration == 10.);
        ensure!(
            entry
                .extra
                .get("endedAt")
                .and_then(serde_json::Value::as_i64)
                .is_some_and(|end| end >= entry.created_at)
        );
        Ok(())
    })?;
    draw(win, cx);
    ensure!(
        !visible(root.read(cx)) && root.read(cx).recording_panel.is_none(),
        "stop did not restore {width}"
    );
    Ok(())
}
