//! Draft geometry and real GPUI input, with no microphone or user profile.
use crate::Resona;
#[cfg(target_os = "macos")]
use crate::{Phase, Profile, editor};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Entity, EntityInputHandler, Focusable, Keystroke, PlatformInput, ScrollDelta, ScrollEvent,
    Window, point, px,
};
#[cfg(target_os = "macos")]
use gpui::{Context, div, prelude::*, size};
use serde_json::json;

fn draw(win: &mut Window, cx: &mut App) {
    win.refresh();
    win.draw(cx).clear(cx);
    win.refresh();
    win.draw(cx).clear(cx);
}

fn exercise(root: &Entity<Resona>, win: &mut Window, cx: &mut App) -> Result<()> {
    let (title, notes, scroll) = {
        let session = root
            .read(cx)
            .compact
            .session
            .as_ref()
            .context("missing session")?;
        (
            session.title.clone(),
            session.notes.clone(),
            session.scroll.for_window(win),
        )
    };
    let heading = "Очень длинное название встречи и обсуждение нового выпуска. ".repeat(4);
    let heading = super::draft::prefix(&heading, 240).to_owned();
    let text = "Meeting notes and links — строка заметок 🚀\n".repeat(32) + "Final row";
    title.update(cx, |field, cx| field.set_value(heading, cx));
    notes.update(cx, |field, cx| {
        field.set_recording_notes(text.clone(), &json!([]), cx)
    });
    title.focus_handle(cx).focus(win, cx);
    title.update(cx, |field, cx| field.place_caret(0, win, cx));
    draw(win, cx);
    let viewport = scroll.bounds();
    let title_start = title
        .read(cx)
        .recording_geometry()
        .context("title layout")?;
    let notes_start = notes
        .read(cx)
        .recording_geometry()
        .context("notes layout")?;
    ensure!(
        viewport.size.height > px(32.),
        "draft collapsed: {viewport:?}"
    );
    ensure!(
        scroll.max_offset().y > px(300.),
        "no shared overflow: {:?}",
        scroll.max_offset()
    );
    ensure!(
        title_start.0.size.height >= px(46.),
        "long heading did not wrap"
    );
    ensure!(
        notes_start.0.top() >= title_start.0.bottom(),
        "draft fields overlap"
    );
    ensure!(
        title_start.2.y == px(0.) && notes_start.2.y == px(0.),
        "fields scroll internally"
    );

    win.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: viewport.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-72.))),
            ..Default::default()
        }),
        cx,
    );
    draw(win, cx);
    let title_scrolled = title
        .read(cx)
        .recording_geometry()
        .context("scrolled title")?;
    let notes_scrolled = notes
        .read(cx)
        .recording_geometry()
        .context("scrolled notes")?;
    let moved = title_scrolled.0.top() - title_start.0.top();
    ensure!(
        moved < px(-10.),
        "wheel did not move the common viewport: {moved:?}"
    );
    ensure!(
        (notes_scrolled.0.top() - notes_start.0.top() - moved).abs() < px(0.1),
        "title and notes moved independently"
    );
    ensure!(scroll.bounds() == viewport, "scroll moved fixed controls");
    ensure!(title_scrolled.2.y == px(0.) && notes_scrolled.2.y == px(0.));

    notes.focus_handle(cx).focus(win, cx);
    notes.update(cx, |field, cx| {
        field.place_caret(field.value().len(), win, cx)
    });
    draw(win, cx);
    let (_, caret, internal) = notes.read(cx).recording_geometry().context("final caret")?;
    ensure!(
        caret.bottom() <= viewport.bottom() + px(0.1) && caret.top() >= viewport.top() - px(0.1),
        "caret outside viewport: {caret:?} / {viewport:?}"
    );
    ensure!(internal.y == px(0.));
    ensure!(scroll.offset().y < px(-300.));
    let from = point(caret.left() - px(1.), caret.center().y);
    let to = point(viewport.left() + px(9.), caret.center().y);
    win.dispatch_event(
        PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: from,
            button: gpui::MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position: to,
            pressed_button: Some(gpui::MouseButton::Left),
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: to,
            button: gpui::MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    notes.update(cx, |field, cx| {
        ensure!(
            !field
                .selected_text_range(false, win, cx)
                .context("pointer selection")?
                .range
                .is_empty(),
            "pointer selection lost after scrolling"
        );
        field.place_caret(field.value().len(), win, cx);
        Ok::<_, anyhow::Error>(())
    })?;
    draw(win, cx);
    ensure!(win.dispatch_keystroke(Keystroke::parse("shift-up")?, cx));
    notes.update(cx, |field, cx| {
        let selected = field
            .selected_text_range(false, win, cx)
            .context("selection")?;
        ensure!(!selected.range.is_empty(), "selection lost across scroll");
        field.replace_text_in_range(None, "Edited final row", win, cx);
        Ok::<_, anyhow::Error>(())
    })?;
    draw(win, cx);
    ensure!(notes.read(cx).value().ends_with("Edited final row"));
    let (_, caret, _) = notes
        .read(cx)
        .recording_geometry()
        .context("edited caret")?;
    ensure!(caret.bottom() <= viewport.bottom() + px(0.1));

    title.focus_handle(cx).focus(win, cx);
    title.update(cx, |field, cx| field.place_caret(0, win, cx));
    draw(win, cx);
    ensure!(scroll.offset().y == px(0.), "title caret was not revealed");
    ensure!(scroll.bounds() == viewport);
    Ok(())
}

#[cfg(target_os = "macos")]
fn layout(floating: bool, extent: gpui::Size<gpui::Pixels>) -> Result<()> {
    struct DraftHost(Entity<Resona>, bool, gpui::Size<gpui::Pixels>);
    impl Render for DraftHost {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |app, cx| {
                div()
                    .size_full()
                    .font_family(crate::style::FONT)
                    .text_color(app.palette.ink)
                    .child(if self.1 {
                        app.compact_frame(app.compact_layout(), None, cx)
                    } else {
                        app.recording_workspace(app.compact.session.as_ref().unwrap(), false, cx)
                            .w(self.2.width)
                            .h(self.2.height)
                    })
            })
        }
    }
    let temp = tempfile::tempdir().context("create synthetic profile directory")?;
    let mut profile = Profile::load_with_args([
        format!("--user-data-dir={}", temp.path().display()),
        "--lang=en".into(),
    ])
    .context("open synthetic profile")?;
    profile.library.update_settings(
        json!({"onboarded":true,"modelsReviewed":true,"listen":false,
        "autoTranscribe":false,"autoSync":false,"autoIndex":false,"assistantEnabled":false,
        "cliEnabled":false,"dictationCleanup":false,"schedules":{},"recipes":[],"meetingKeys":{}}),
    )?;
    let mut test = gpui::TestAppContext::single();
    test.update(editor::init);
    let window = test.open_window(extent, |win, cx| {
        let owner = cx.new(|cx| {
            let mut app = Resona::new(profile, win, cx);
            app.phase = Phase::Library;
            app.windows.recording_size = extent;
            app.synthetic_recording(cx).unwrap();
            app
        });
        DraftHost(owner, floating, extent)
    });
    let window: gpui::AnyWindowHandle = window.into();
    test.update(|cx| {
        window.update(cx, |host, win, cx| {
            let owner = host.downcast::<DraftHost>().unwrap().read(cx).0.clone();
            draw(win, cx);
            exercise(&owner, win, cx)
        })
    })??;
    let owner = test.update(|cx| {
        window.update(cx, |host, _, cx| {
            host.downcast::<DraftHost>().unwrap().read(cx).0.clone()
        })
    })?;
    let other_extent = size(px(196.), px(248.));
    let sibling = test.open_window(other_extent, |_, _| {
        DraftHost(owner.clone(), false, other_extent)
    });
    let sibling: gpui::AnyWindowHandle = sibling.into();
    let first = test.update(|cx| {
        window.update(cx, |_, win, cx| {
            owner
                .read(cx)
                .compact
                .session
                .as_ref()
                .unwrap()
                .scroll
                .for_window(win)
        })
    })?;
    let second = test.update(|cx| {
        sibling.update(cx, |_, win, cx| {
            draw(win, cx);
            let session = owner.read(cx).compact.session.as_ref().unwrap();
            let scroll = session.scroll.for_window(win);
            let title = session.title.clone();
            title.focus_handle(cx).focus(win, cx);
            title.update(cx, |field, cx| field.place_caret(0, win, cx));
            draw(win, cx);
            scroll.set_offset(point(px(0.), px(-92.)));
            draw(win, cx);
            scroll
        })
    })?;
    ensure!(
        first.offset().y == px(0.) && second.offset().y < px(-80.),
        "shared editors overwrote independent window scroll offsets"
    );
    test.update(|cx| {
        window.update(cx, |_, win, cx| {
            let notes = owner
                .read(cx)
                .compact
                .session
                .as_ref()
                .unwrap()
                .notes
                .clone();
            notes.focus_handle(cx).focus(win, cx);
            notes.update(cx, |field, cx| {
                field.place_caret(field.value().len(), win, cx)
            });
        })
    })?;
    // Let the other window paint first: it must neither consume this
    // window's caret request nor move its own manually scrolled viewport.
    test.update(|cx| sibling.update(cx, |_, win, cx| draw(win, cx)))?;
    test.update(|cx| window.update(cx, |_, win, cx| draw(win, cx)))?;
    ensure!(
        first.offset().y < px(-300.) && second.offset().y == px(-92.),
        "caret reveal used another native window's viewport: first {:?}, sibling {:?}",
        first.offset(),
        second.offset()
    );
    let caret = test.update(|cx| {
        window.update(cx, |_, _, cx| {
            owner
                .read(cx)
                .compact
                .session
                .as_ref()
                .unwrap()
                .notes
                .read(cx)
                .recording_geometry()
                .unwrap()
                .1
        })
    })?;
    test.update(|cx| sibling.update(cx, |_, win, cx| draw(win, cx)))?;
    test.update(|cx| {
        window.update(cx, |_, win, cx| {
            let notes = owner
                .read(cx)
                .compact
                .session
                .as_ref()
                .unwrap()
                .notes
                .clone();
            notes.update(cx, |field, cx| {
                let hit = field.character_index_for_point(
                    point(caret.left() + px(1.), caret.center().y),
                    win,
                    cx,
                );
                ensure!(
                    hit == Some(field.value().encode_utf16().count()),
                    "point input used another window's last layout: {hit:?}"
                );
                Ok::<_, anyhow::Error>(())
            })
        })
    })??;
    if floating {
        let before = first.bounds().size;
        let resized = if extent.width > px(400.) {
            size(px(362.), px(322.))
        } else {
            size(px(620.), px(510.))
        };
        test.simulate_window_resize(window, resized);
        test.update(|cx| {
            window.update(cx, |_, win, cx| {
                owner.update(cx, |app, cx| {
                    app.windows.recording_size = resized;
                    cx.notify();
                });
                draw(win, cx);
                let notes = &owner.read(cx).compact.session.as_ref().unwrap().notes;
                let (_, caret, internal) = notes
                    .read(cx)
                    .recording_geometry()
                    .context("resized caret")?;
                ensure!(
                    first.bounds().size != before,
                    "resize did not reach the draft"
                );
                ensure!(
                    caret.bottom() <= first.bounds().bottom() + px(0.1)
                        && caret.top() >= first.bounds().top() - px(0.1),
                    "resize hid the active caret: {caret:?} / {:?}",
                    first.bounds()
                );
                ensure!(internal.y == px(0.));
                ensure!(
                    second.offset().y == px(-92.),
                    "resize moved another window's draft"
                );
                Ok::<_, anyhow::Error>(())
            })
        })??;
    }
    test.update(|cx| {
        window.update(cx, |_, win, cx| -> Result<()> {
            let session = owner.read(cx).compact.session.as_ref().unwrap();
            let id = session.id.clone();
            let notes = session.notes.clone();
            let keep = session.keep_focus.clone();
            let before = notes.read(cx).value().to_owned();
            let mut sample = resona_audio::CaptureState {
                kind: resona_audio::Kind::Meeting,
                has_mic: false,
                elapsed: 300_000.,
                paused: false,
                mic: 0.,
                system: 0.,
                quiet: Some(5),
            };
            for lang in [crate::Language::En, crate::Language::Ru] {
                for dark in [true, false] {
                    owner.update(cx, |app, cx| {
                        app.lang = lang;
                        app.palette = crate::Palette::new(dark);
                        app.compact.tick(&id, &sample);
                        cx.notify();
                    });
                    draw(win, cx);
                    ensure!(owner.read(cx).quiet_prompt() == Some((id.as_str(), 5)));
                    keep.focus(win, cx);
                    draw(win, cx);
                    let key = Keystroke::parse_with_os("enter", cx.platform_info().os).unwrap();
                    win.dispatch_keystroke(key.clone(), cx);
                    win.dispatch_event(
                        PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: key }),
                        cx,
                    );
                    draw(win, cx);
                    ensure!(
                        owner.read(cx).quiet_prompt().is_none(),
                        "Continue did not dismiss the prompt"
                    );
                    ensure!(notes.focus_handle(cx).is_focused(win), "Lost draft focus");
                    owner.update(cx, |app, cx| {
                        app.keep_recording(&id, cx);
                        app.compact.tick(&id, &sample);
                        assert!(
                            app.quiet_prompt().is_none(),
                            "late tick restored the prompt"
                        );
                        sample.quiet = None;
                        app.compact.tick(&id, &sample);
                        sample.quiet = Some(5);
                        assert!(app.recording_state().is_some());
                    });
                    ensure!(notes.read(cx).value() == before);
                }
            }
            Ok(())
        })
    })??;
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn recording_shared_viewport_sidebar() -> Result<()> {
    layout(false, size(px(196.), px(248.)))
}

#[cfg(target_os = "macos")]
#[test]
fn recording_shared_viewport_compact() -> Result<()> {
    layout(true, size(px(362.), px(322.)))
}

#[cfg(target_os = "macos")]
#[test]
fn recording_shared_viewport_enlarged() -> Result<()> {
    layout(true, size(px(620.), px(510.)))
}

#[cfg(windows)]
#[test]
#[ignore = "hidden GPUI input and a synthetic meeting"]
fn hidden_recording_shared_viewport() -> Result<()> {
    super::render_test::hidden(
        |app, cx| app.compact(cx),
        |root, win, cx| {
            root.update(cx, |app, cx| app.synthetic_recording(cx))?;
            draw(win, cx);
            exercise(root, win, cx)
        },
    )
}
