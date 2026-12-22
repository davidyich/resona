use super::{Channel, Entry, Menu, Resona, audio};
use crate::compact::render_test::{click, hidden};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Context, Div, KeyDownEvent, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PlatformInput, Window, div, point, prelude::*, px,
};
use serde_json::json;

fn surface(app: &Resona, _: &Context<Resona>) -> Div {
    div().w(px(332.)).children(app.transport.clone())
}

fn key(name: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
    let keystroke = Keystroke::parse(name)?;
    win.dispatch_event(
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        }),
        cx,
    );
    win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    win.draw(cx).clear(cx);
    Ok(())
}

#[test]
#[ignore = "hidden GPUI host with a temporary library and memory-only audio output"]
fn hidden_scrub_and_picker_keyboard() -> Result<()> {
    hidden(surface, |root, win, cx| {
        let transport = root.update(cx, |app, cx| -> Result<_> {
            let library = &mut app.profile.library;
            let mut entry = Entry::new("meeting", "Keyboard playback");
            entry.status = "ready".into();
            let id = entry.id.clone();
            library.put(entry)?;
            let pcm = audio::encode(&[100; 16_000])?;
            for name in ["mic-000000.flac", "system-000000.flac"] {
                library.write_audio(&id, name, &pcm)?;
            }
            library.update(
                &id,
                json!({"duration":1000,"tracks":[
                    {"name":"mic-000000.flac","channel":"mic","samples":16000,"start":0},
                    {"name":"system-000000.flac","channel":"system","samples":16000,"start":0}
                ]}),
            )?;
            app.current = Some(id);
            app.refresh_transport(cx);
            cx.notify();
            app.transport.clone().context("missing transport")
        })?;
        win.draw(cx).clear(cx);

        let slider = transport.read(cx).slider.get();
        let center = slider.center();
        click(f32::from(center.x), f32::from(center.y), win, cx);
        win.draw(cx).clear(cx);
        ensure!(transport.read(cx).player.state().position == 500.);
        key("right", win, cx)?;
        ensure!(transport.read(cx).player.state().position == 501.);
        key("home", win, cx)?;
        ensure!(transport.read(cx).player.state().position == 0.);

        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position: center,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(slider.right() + px(25.), center.y + px(40.)),
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
        ensure!(transport.read(cx).scrub.get() == Some(1000.));
        ensure!(transport.read(cx).player.state().position == 0.);
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position: point(center.x, center.y + px(40.)),
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        ensure!(transport.read(cx).scrub.get().is_none());
        ensure!(transport.read(cx).player.state().position == 500.);

        transport.read(cx).track_focus[0].clone().focus(win, cx);
        win.draw(cx).clear(cx);
        key("space", win, cx)?;
        ensure!(transport.read(cx).track_focus[1].is_focused(win));
        key("end", win, cx)?;
        ensure!(transport.read(cx).track_focus[3].is_focused(win));
        key("escape", win, cx)?;
        ensure!(transport.read(cx).menu.is_none());
        ensure!(transport.read(cx).track_focus[0].is_focused(win));
        ensure!(transport.read(cx).player.state().channel.is_none());
        key("down", win, cx)?;
        key("down", win, cx)?;
        key("enter", win, cx)?;
        ensure!(transport.read(cx).player.state().channel == Some(Channel::Mic));
        ensure!(transport.read(cx).track_focus[0].is_focused(win));

        key("space", win, cx)?;
        key("tab", win, cx)?;
        ensure!(transport.read(cx).menu.is_none());
        ensure!(transport.read(cx).rate_focus[0].is_focused(win));
        key("space", win, cx)?;
        key("shift-tab", win, cx)?;
        ensure!(transport.read(cx).menu.is_none());
        ensure!(transport.read(cx).track_focus[0].is_focused(win));

        click(288., 65., win, cx);
        win.draw(cx).clear(cx);
        ensure!(matches!(transport.read(cx).menu, Some((Menu::Speed, 1))));
        click(288., 65., win, cx);
        win.draw(cx).clear(cx);
        ensure!(transport.read(cx).menu.is_none());
        ensure!(transport.read(cx).rate_focus[0].is_focused(win));
        key("end", win, cx)?;
        ensure!(matches!(transport.read(cx).menu, Some((Menu::Speed, 4))));
        key("enter", win, cx)?;
        let state = transport.read(cx).player.state();
        ensure!(state.rate == 2. && state.position == 500. && !state.playing);
        ensure!(transport.read(cx).rate_focus[0].is_focused(win));
        Ok(())
    })
}
