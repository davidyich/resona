use super::{Channel, Entry, Language, Menu, Page, Palette, Resona, Transport, audio};
use crate::compact::render_test::{click, hidden_steps};
use anyhow::{Context as _, Result, ensure};
use gpui::{App, Context, Div, Entity, div, prelude::*, px};
use serde_json::json;

fn render(app: &Resona, cx: &Context<Resona>) -> Div {
    let mut surface = div().w(px(332.)).flex().flex_col().items_start();
    if app.current.is_some() {
        return surface.children(app.transport.clone());
    }
    for key in ["A", "B"] {
        if let Some(e) = app
            .profile
            .library
            .entries()
            .into_iter()
            .find(|e| e.title == key)
        {
            surface = surface.children(app.row_player(e, cx));
        }
    }
    surface
}

fn fixture(app: &mut Resona, title: &str, media: bool) -> Result<String> {
    let lib = &mut app.profile.library;
    let mut entry = Entry::new(if title == "B" { "dictation" } else { "meeting" }, title);
    let id = entry.id.clone();
    entry.status = "ready".into();
    lib.put(entry)?;
    let mut tracks = Vec::new();
    for (channel, amplitude) in [("mic", 301), ("system", 703)] {
        if channel == "system" && title == "B" {
            continue;
        }
        let name = format!("{channel}-000000.flac");
        if media {
            lib.write_audio(&id, &name, &audio::encode(&vec![amplitude; 16_000])?)?;
        }
        tracks.push(json!({"name":name,"channel":channel,"samples":16000,"start":0}));
    }
    lib.update(&id, json!({"tracks":tracks,"duration":1000}))?;
    Ok(id)
}

#[test]
#[ignore = "hidden GPUI host, synthetic FLAC and memory-only sink"]
fn hidden_list_and_detail_share_one_player() -> Result<()> {
    let mut step = 0;
    let mut first = String::new();
    let mut second = String::new();
    hidden_steps(render, move |root, win, cx| {
        let active = |cx: &App| root.read(cx).transport.clone().context("missing transport");
        let pcm = |view: &Entity<Transport>, cx: &App| {
            let mut out = [0; 320];
            view.read(cx).player.read_test_frames(&mut out);
            out[100]
        };
        match step {
            0 => {
                root.update(cx, |app, cx| -> Result<()> {
                    first = fixture(app, "A", true)?;
                    second = fixture(app, "B", true)?;
                    let missing = fixture(app, "missing", false)?;
                    let unavailable = app.profile.library.get(&missing).unwrap();
                    ensure!(app.row_player(unavailable, cx).is_none());
                    ensure!(app.missing_audio(unavailable).is_some());
                    app.page = Page::Library;
                    app.refresh_transport(cx);
                    ensure!(app.transport.is_none());
                    cx.notify();
                    Ok(())
                })?;
                win.refresh();
                win.draw(cx).clear(cx);
                click(26., 16., win, cx);
                let current = active(cx)?;
                ensure!(current.read(cx).id == first && current.read(cx).player.state().playing);
            }
            1 => {
                let prior = active(cx)?;
                let level = pcm(&prior, cx);
                if level == 0 {
                    return Ok(false);
                }
                ensure!((level - 1004).abs() <= 2, "wrong mix {level}");
                click(26., 16., win, cx);
                let state = prior.read(cx).player.state();
                ensure!(!state.playing && state.position == 20.);
                click(26., 16., win, cx);
                ensure!(prior.read(cx).player.state().playing);
                ensure!(prior.read(cx).player.state().position == 20.);
                click(26., 48., win, cx);
                ensure!(!prior.read(cx).player.state().playing);
                let current = active(cx)?;
                ensure!(current.read(cx).id == second && current.read(cx).player.state().playing);
            }
            2 => {
                let prior = active(cx)?;
                let level = pcm(&prior, cx);
                if level == 0 {
                    return Ok(false);
                }
                ensure!((level - 301).abs() <= 2);
                root.update(cx, |app, cx| {
                    app.current = Some(first.clone());
                    app.refresh_transport(cx);
                    app.seek_player(250., cx);
                    cx.notify();
                });
                ensure!(!prior.read(cx).player.state().playing);
                let detail = active(cx)?;
                ensure!(detail.read(cx).row.is_none());
                let state = detail.read(cx).player.state();
                ensure!(!state.playing && state.position == 250.);
                win.refresh();
                win.draw(cx).clear(cx);
                click(28., 28., win, cx);
                ensure!(detail.read(cx).player.state().playing);
            }
            3 => {
                let detail = active(cx)?;
                let level = pcm(&detail, cx);
                if level == 0 {
                    return Ok(false);
                }
                ensure!((level - 1004).abs() <= 2);
                let slider = detail.read(cx).slider.get();
                ensure!(slider.size.width > px(40.));
                click(
                    f32::from(slider.center().x),
                    f32::from(slider.center().y),
                    win,
                    cx,
                );
                ensure!(detail.read(cx).player.state().position == 500.);
                click(54., 65., win, cx);
                ensure!(
                    matches!(detail.read(cx).menu, Some((Menu::Track, 0))),
                    "track selector"
                );
                click(58., 135., win, cx);
                let state = detail.read(cx).player.state();
                ensure!(
                    state.channel == Some(Channel::Mic) && state.playing && state.position == 500.,
                    "channel {state:?}"
                );
            }
            4 => {
                let detail = active(cx)?;
                let level = pcm(&detail, cx);
                if level == 0 {
                    return Ok(false);
                }
                ensure!((level - 301).abs() <= 2, "wrong solo {level}");
                click(288., 65., win, cx);
                ensure!(
                    matches!(detail.read(cx).menu, Some((Menu::Speed, 1))),
                    "rate selector"
                );
                click(281., 199., win, cx);
                let state = detail.read(cx).player.state();
                ensure!(
                    state.rate == 1.5 && state.position == 520.,
                    "rate {state:?}"
                );
            }
            5 => {
                let detail = active(cx)?;
                if pcm(&detail, cx) == 0 {
                    return Ok(false);
                }
                ensure!(detail.read(cx).player.state().position == 550.);
                for lang in [Language::En, Language::Ru] {
                    for dark in [false, true] {
                        for glass in [false, true] {
                            root.update(cx, |app, cx| {
                                app.lang = lang;
                                let base = Palette::new(dark);
                                app.palette = if glass { base.with_glass() } else { base };
                                app.refresh_transport(cx);
                                let entry = app.profile.library.get(&first).unwrap();
                                let mut row = app.row_player(entry, cx).unwrap();
                                assert_eq!(
                                    row.style().background,
                                    Some(gpui::Fill::Color(app.palette.panel.into()))
                                );
                            });
                            win.refresh();
                            win.draw(cx).clear(cx);
                            let view = detail.read(cx);
                            ensure!(view.slider.get().size.width > px(40.));
                            ensure!(
                                view.palette.glass == glass
                                    && (view.palette.secondary.a < 1.) == glass
                            );
                            ensure!(
                                view.player.state().playing && view.player.state().position == 550.
                            );
                        }
                    }
                }
                root.update(cx, |app, cx| {
                    app.current = None;
                    app.refresh_transport(cx);
                });
                ensure!(!detail.read(cx).player.state().playing);
                ensure!(root.read(cx).transport.is_none());
                return Ok(true);
            }
            _ => unreachable!(),
        }
        step += 1;
        Ok(false)
    })
}
