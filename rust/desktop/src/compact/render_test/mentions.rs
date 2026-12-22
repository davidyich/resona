//! Two separate, never presented GPUI windows share the live editor. Input
//! goes directly to GPUI. No capture helper, desktop focus or clipboard.
use super::{Host, hidden_steps, modes};
use crate::{Resona, editor::Editor, style::Palette};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, EntityInputHandler, Focusable, Keystroke, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use resona_library::{Entry, Library};
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

const FIRST: &str = "First **line**\n@Alpha ";
const BOTH: &str = "First **line**\n@Alpha @Travel plan ";

fn draw(win: &mut Window, cx: &mut App) {
    win.refresh();
    win.draw(cx).clear(cx);
}

fn insert(field: &Entity<Editor>, text: &str, win: &mut Window, cx: &mut App) {
    field.update(cx, |editor, cx| {
        editor.replace_text_in_range(None, text, win, cx)
    });
    draw(win, cx);
    draw(win, cx);
}

fn key(name: &'static str, win: &mut Window, cx: &mut App) -> Result<()> {
    ensure!(
        win.dispatch_keystroke(Keystroke::parse(name)?, cx),
        "key {name}"
    );
    draw(win, cx);
    Ok(())
}

#[test]
#[ignore = "Two hidden Windows GPUI hosts with an isolated synthetic meeting"]
fn hidden_mentions_cross_recording_windows() -> Result<()> {
    let mut stage = 0;
    let mut id = String::new();
    let mut travel = Entry::new("note", "Travel plan");
    travel.status = "ready".into();
    let object = json!({"from":15, "to":21, "href":"#resona-object-project-alpha"});
    let marks = json!([object, {"from":22,"to":34,"href":format!("#resona-entry-{}",travel.id)}]);
    let opening = Rc::new(RefCell::new(None));
    let mut mini: Option<AnyWindowHandle> = None;
    hidden_steps(
        |app, cx| {
            div()
                .w(px(268.))
                .h_full()
                .children(app.recording_sidebar(cx))
        },
        move |owner, win, cx| {
            if stage == 0 {
                id = owner.update(cx, |app, cx| -> Result<_> {
                    app.palette = Palette::new(true).with_glass();
                    app.windows.glass = true;
                    let mut review = Entry::new("meeting", "Design review");
                    review.status = "ready".into();
                    review.objects = vec![json!({
                        "id":"project-alpha", "title":"Alpha", "type":"project",
                        "at":0, "aliases":["Roadmap"]
                    })];
                    app.profile.library.put(review)?;
                    app.synthetic_recording(cx)
                })?;
                draw(win, cx);
            }
            let app = owner.read(cx);
            let session = app.compact.session.as_ref().context("missing session")?;
            ensure!(
                session.error.is_none(),
                "stage {stage}: {:?}",
                session.error
            );
            let title = session.title.clone();
            let notes = session.notes.clone();
            match stage {
                0 => {
                    title.focus_handle(cx).focus(win, cx);
                    insert(&title, "Meeting mentions", win, cx);
                }
                1 => {
                    key("enter", win, cx)?;
                    ensure!(notes.focus_handle(cx).is_focused(win));
                    insert(&notes, "First **line**", win, cx);
                    key("enter", win, cx)?;
                    insert(&notes, "@", win, cx);
                }
                2 => {
                    let query = notes
                        .read(cx)
                        .reference_search_field()
                        .context("missing sidebar search field")?;
                    ensure!(query.focus_handle(cx).is_focused(win));
                    insert(&query, "Roadmap", win, cx);
                }
                3 => {
                    draw(win, cx);
                    ensure!(
                        notes.read(cx).reference_open(),
                        "sidebar picker did not open"
                    );
                    key("enter", win, cx)?;
                    ensure!(
                        notes.read(cx).value() == FIRST,
                        "sidebar text {:?}",
                        notes.read(cx).value()
                    );
                    ensure!(notes.read(cx).recording_mentions() == json!([object]));
                }
                4 => {
                    if session.scheduled || !session.dirty.is_empty() {
                        return Ok(false);
                    }
                    let saved = app.profile.library.get(&id).context("missing draft")?;
                    ensure!(saved.status == "recording" && saved.title == "Meeting mentions");
                    ensure!(saved.recording_notes.as_deref() == Some(FIRST));
                    ensure!(saved.extra.get("recordingMentions") == Some(&json!([object])));
                    owner.update(cx, |app, cx| -> Result<()> {
                        app.leave_recording_window(cx);
                        // The second target appears after the initial catalog was built.
                        app.profile.library.put(travel.clone())?;
                        Ok(())
                    })?;
                    let copy = owner.clone();
                    let bounds = Bounds::centered(None, size(px(362.), px(322.)), cx);
                    let handle = cx.open_window(
                        WindowOptions {
                            show: false,
                            focus: false,
                            titlebar: None,
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            ..Default::default()
                        },
                        move |_, cx| cx.new(|_| Host(copy, Resona::compact)),
                    );
                    let ready = opening.clone();
                    cx.spawn(async move |_| {
                        *ready.borrow_mut() = Some(handle.await);
                    })
                    .detach();
                }
                5 => {
                    let Some(opened) = opening.take() else {
                        return Ok(false);
                    };
                    let opened: AnyWindowHandle = opened?.into();
                    opened.update(cx, |_, win, _| win.resize(size(px(362.), px(322.))))?;
                    mini = Some(opened);
                }
                6 => {
                    let ready = mini.unwrap().update(cx, |_, win, cx| -> Result<_> {
                        if win.viewport_size() != size(px(362.), px(322.)) {
                            return Ok(false);
                        }
                        draw(win, cx);
                        ensure!(
                            notes.read(cx).value() == FIRST
                                && notes.read(cx).recording_mentions() == json!([object])
                        );
                        notes.focus_handle(cx).focus(win, cx);
                        draw(win, cx);
                        key("ctrl-end", win, cx)?;
                        insert(&notes, "@", win, cx);
                        Ok(true)
                    })??;
                    if !ready {
                        return Ok(false);
                    }
                }
                7 => {
                    // A tick in the hidden sidebar must not dismiss the compact popup.
                    draw(win, cx);
                    mini.unwrap().update(cx, |_, win, cx| -> Result<()> {
                        draw(win, cx);
                        ensure!(
                            notes.read(cx).reference_open(),
                            "compact picker did not stay open"
                        );
                        let panel = notes
                            .read(cx)
                            .reference_bounds()
                            .context("missing compact menu bounds")?;
                        ensure!(
                            panel.top() >= px(17.)
                                && panel.left() >= px(17.)
                                && panel.right() <= px(345.)
                                && panel.bottom() <= px(305.),
                            "compact picker {panel:?}"
                        );
                        eprintln!("compact picker {panel:?} in {:?}", win.viewport_size());
                        let query = notes
                            .read(cx)
                            .reference_search_field()
                            .context("missing compact search field")?;
                        ensure!(query.focus_handle(cx).is_focused(win));
                        insert(&query, "Travel", win, cx);
                        Ok(())
                    })??;
                }
                8 => {
                    mini.unwrap().update(cx, |_, win, cx| -> Result<()> {
                        draw(win, cx);
                        key("enter", win, cx)?;
                        ensure!(
                            notes.read(cx).value() == BOTH,
                            "compact text {:?}",
                            notes.read(cx).value()
                        );
                        ensure!(notes.read(cx).recording_mentions() == marks);
                        Ok(())
                    })??;
                }
                9 => {
                    owner.update(cx, Resona::leave_recording_window);
                    mini.take()
                        .unwrap()
                        .update(cx, |_, win, _| win.remove_window())?;
                    draw(win, cx);
                    let read = Library::open(owner.read(cx).profile.library.root())?;
                    let saved = read.get(&id).context("missing live draft on disk")?;
                    ensure!(saved.recording_notes.as_deref() == Some(BOTH));
                    ensure!(saved.extra.get("recordingMentions") == Some(&marks));
                }
                10 => {
                    for (lang, dark, glass) in modes() {
                        owner.update(cx, |app, _| {
                            app.lang = lang;
                            let p = Palette::new(dark);
                            app.palette = if glass { p.with_glass() } else { p };
                        });
                        draw(win, cx);
                        ensure!(
                            notes.read(cx).value() == BOTH
                                && notes.read(cx).recording_mentions() == marks
                        );
                    }
                    owner.update(cx, |app, cx| {
                        app.resume_after_attachments(&id, Ok(false), cx)
                    });
                    let app = owner.read(cx);
                    ensure!(!app.compact.is_recording());
                    let read = Library::open(app.profile.library.root())?;
                    let saved = read.get(&id).context("missing final entry on disk")?;
                    ensure!(saved.status == "pending" && saved.title == "Meeting mentions");
                    ensure!(saved.recording_notes.as_deref() == Some(BOTH));
                    ensure!(saved.extra.get("recordingMentions") == Some(&marks));
                    ensure!(saved.notes.is_empty() && saved.objects.is_empty());
                    return Ok(true);
                }
                _ => unreachable!(),
            }
            stage += 1;
            Ok(false)
        },
    )
}

#[test]
#[ignore = "Hidden GPUI draft with a synthetic capture failure before the first track"]
fn hidden_interrupted_mentions_preserve_last_edit() -> Result<()> {
    super::hidden(Resona::compact, |owner, win, cx| {
        let marks = json!([{"from":3,"to":9,"href":"#resona-object-project-alpha"},
                         {"from":10,"to":15,"href":"#resona-entry-plan"}]);
        let id = owner.update(cx, |app, cx| -> Result<_> {
            let id = app.synthetic_recording(cx)?;
            app.profile.library.update(
                &id,
                json!({
                    "title":"Restored","titleSource":"manual",
                    "recordingNotes":"🚀\n@Alpha @Plan ", "recordingMentions":marks
                }),
            )?;
            app.start_recording_draft(&id, resona_audio::Kind::Meeting, cx);
            Ok(id)
        })?;
        draw(win, cx);
        let session = owner.read(cx).compact.session.as_ref().unwrap();
        ensure!(session.title.read(cx).value() == "Restored");
        let field = session.notes.clone();
        ensure!(field.read(cx).recording_mentions() == marks);
        let remaining = json!([{"from":9,"to":14,"href":"#resona-entry-plan"}]);
        // A catalog change from another window removed the first mention.
        owner.update(cx, |app, _| {
            app.profile.library.update(
                &id,
                json!({
                    "recordingNotes":"🚀\nAlpha @Plan ", "recordingMentions":remaining
                }),
            )
        })?;
        draw(win, cx);
        ensure!(field.read(cx).value() == "🚀\nAlpha @Plan ");
        ensure!(field.read(cx).recording_mentions() == remaining);
        owner.update(cx, |app, cx| {
            app.append_recording_notes("Last **literal** line", cx);
            app.resume_after_attachments(&id, Err(resona_audio::Error::Interrupted), cx);
        });
        let read = Library::open(owner.read(cx).profile.library.root())?;
        let saved = read.get(&id).context("interruption lost the draft")?;
        ensure!(saved.status == "failed" && saved.tracks.is_empty());
        ensure!(
            saved.recording_notes.as_deref() == Some("🚀\nAlpha @Plan \nLast **literal** line")
        );
        ensure!(saved.extra.get("recordingMentions") == Some(&remaining));
        Ok(())
    })
}
