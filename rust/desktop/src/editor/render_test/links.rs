//! Run with the pinned renderer via node rust/parity/editor-links.cjs --compare.
use super::{ReferencePreview, key, paint, pointer, run_hidden};
use crate::{
    editor::{Editor, EditorLink, References},
    style::{FONT, Language, Palette},
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, ClipboardItem, Context, Entity, EntityInputHandler, Focusable, KeyDownEvent, KeyUpEvent,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Render, Window,
    div, point, prelude::*, px,
};
use resona_library::{Entry, Library};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Narrow {
    field: Entity<Editor>,
    live: bool,
    width: Rc<Cell<f32>>,
}

impl Render for Narrow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .font_family(FONT)
            .w(px(self.width.get()))
            .h_full()
            .when(self.live, |d| {
                d.px(px(18.))
                    .py(px(15.))
                    .text_size(px(13.))
                    .line_height(px(20.))
            })
            .when(!self.live, |d| {
                d.p(px(3.)).text_size(px(16.)).line_height(px(26.))
            })
            .child(self.field.clone())
    }
}

fn click_label(
    field: &Entity<Editor>,
    at: usize,
    ctrl: bool,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let position = field
        .read(cx)
        .layout
        .as_ref()
        .context("missing link layout")?
        .caret(at)
        .center();
    let modifiers = Modifiers {
        control: ctrl,
        ..Default::default()
    };
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            modifiers,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            modifiers,
        }),
        cx,
    );
    paint(win, cx);
    ensure!(
        field.focus_handle(cx).is_focused(win) && field.read(cx).mention_caret() == Some(at),
        "editor click with ctrl={ctrl} must only move the caret"
    );
    Ok(())
}

fn compare(field: &Entity<Editor>, cx: &App, expected: &Value, live: bool) -> Result<()> {
    let field = field.read(cx);
    ensure!(
        field.value() == expected["value"],
        "expected {expected}, got {:?}",
        field.value()
    );
    if let Some(text) = expected["text"].as_str() {
        ensure!(
            field.doc.text == text,
            "display: {:?}, expected {text}",
            field.doc.text
        );
    }
    if live {
        ensure!(
            field.recording_mentions() == expected["marks"],
            "expected {expected}, got {}",
            field.recording_mentions()
        );
    }
    Ok(())
}

#[test]
#[ignore = "hidden D3D11 renderer, no clipboard or input devices"]
fn hidden_b3_editor_links() -> Result<()> {
    run_hidden(|_, win, cx| {
        let root = tempfile::tempdir()?;
        let mut library = Library::open_writable(root.path())?;
        let mut note = Entry::new("note", "Travel plan");
        note.status = "ready".into();
        let travel = note.id.clone();
        let href = format!("#resona-entry-{travel}");
        library.put(note)?;
        let mut source = Entry::new("meeting", "Current");
        source.status = "ready".into();
        let entry = source.id.clone();
        source.objects = vec![
            json!({"id":"alpha","type":"project","title":"Alpha","aliases":["Roadmap"],"at":0}),
        ];
        library.put(source)?;
        let fixture = std::env::var("RESONA_EDITOR_LINKS_FIXTURE_JSON")
            .ok()
            .map(|s| serde_json::from_str::<Value>(&s.replace("#resona-entry-travel", &href)))
            .transpose()?;
        if let Some(data) = &fixture {
            ensure!(
                matches!(
                    data["revision"].as_str(),
                    Some(
                        "acf59cc0d9807c772b09e6432e91be26bdb5a30873088f930abe3518e861deeb"
                            | "fb818582c90aa32e8eb3a87be67068a17156b9a6b99c3fb9e7e32241300d24ad"
                    )
                ) && data["cases"].as_array().is_some_and(|c| c.len() == 2)
            );
        }
        for live in [false, true] {
            let case = fixture
                .as_ref()
                .map(|data| &data["cases"][usize::from(live)]);
            if let Some(c) = case {
                ensure!(
                    c["live"] == live
                        && c["editingClicks"] == json!([["SPAN", false], ["SPAN", true]])
                );
            }
            let refs = |lang| {
                References::new(&library, lang, Some(&entry), None)
                    .with_palette(Palette::new(false))
            };
            let text = if live {
                "@Alpha @Travel plan".to_string()
            } else {
                format!("[@Alpha](#resona-object-alpha) [@Travel plan]({href})")
            };
            let marks = |n: usize| json!([{"from":n,"to":n+6,"href":"#resona-object-alpha"},{"from":n+7,"to":n+19,"href":href}]);
            let width = Rc::new(Cell::new(300.));
            let mount =
                |text: &str, marks: &Value, lang: Language, win: &mut Window, cx: &mut App| {
                    let field = cx.new(|cx| {
                        let e = Editor::new(text.to_owned(), "Note".into(), true, cx);
                        if live {
                            e.recording_notes(refs(lang), marks)
                        } else {
                            e.markdown(lang).references(refs(lang))
                        }
                    });
                    win.replace_root(cx, |_, _| Narrow {
                        field: field.clone(),
                        live,
                        width: width.clone(),
                    });
                    field.focus_handle(cx).focus(win, cx);
                    paint(win, cx);
                    field
                };
            let field = mount(&text, &marks(0), Language::En, win, cx);
            click_label(&field, 3, false, win, cx)?;
            click_label(&field, 11, true, win, cx)?;
            ensure!(field.read(cx).value() == text);
            click_label(&field, 3, false, win, cx)?;
            key(win, cx, "enter")?;
            paint(win, cx);
            if let Some(c) = case {
                compare(&field, cx, &c["enter"], live)?;
            }
            ensure!(field.read(cx).resolved_links().count() == 3);
            key(win, cx, "ctrl-z")?;
            for (i, pos) in [0, 3, 6].into_iter().enumerate() {
                field.update(cx, |e, cx| {
                    e.place_caret(pos, win, cx);
                    e.paste(ClipboardItem::new_string("X".into()), win, cx);
                });
                paint(win, cx);
                if let Some(c) = case {
                    compare(&field, cx, &c["insertion"][i], live)?;
                }
                let e = field.read(cx);
                let labels = e
                    .resolved_links()
                    .map(|(r, _)| &e.doc.text[r])
                    .collect::<Vec<_>>();
                ensure!(
                    labels
                        == if pos != 3 {
                            vec!["@Alpha", "@Travel plan"]
                        } else if live {
                            vec!["@Al", "pha", "@Travel plan"]
                        } else {
                            vec!["@AlXpha", "@Travel plan"]
                        },
                    "paste {pos}: {labels:?}"
                );
                key(win, cx, "ctrl-z")?;
                paint(win, cx);
                ensure!(field.read(cx).value() == text);
                if live {
                    ensure!(field.read(cx).recording_mentions() == marks(0));
                }
            }
            for (i, lang) in [Language::Ru, Language::En].into_iter().enumerate() {
                let field = mount("Last.", &json!([]), lang, win, cx);
                field.update(cx, |e, cx| e.replace_text_in_range(None, "@", win, cx));
                paint(win, cx);
                let query = field
                    .read(cx)
                    .reference_search_field()
                    .context("combobox")?;
                ensure!(query.focus_handle(cx).is_focused(win));
                query.update(cx, |e, cx| {
                    e.replace_text_in_range(None, "Roadmap", win, cx)
                });
                paint(win, cx);
                let menu = field.read(cx).reference_popup.as_ref().context("list")?;
                ensure!(menu.matches.len() == 1);
                if i == 0 {
                    key(win, cx, "enter")?;
                } else {
                    let position = menu.scroll.bounds_for_item(0).context("option")?.center();
                    pointer(win, cx, position);
                }
                paint(win, cx);
                if let Some(c) = case {
                    compare(&field, cx, &c["selected"][i], live)?;
                }
                ensure!(
                    field.focus_handle(cx).is_focused(win)
                        && field.read(cx).doc.text == "@Alpha Last."
                );
            }
            let clicked = Rc::new(RefCell::new(Vec::new()));
            let scroll = gpui::ScrollHandle::default();
            win.replace_root(cx, |_, _| ReferencePreview {
                scroll: scroll.clone(),
                refs: refs(Language::En),
                text: text.clone(),
                live: live.then(|| marks(0)),
                clicked: clicked.clone(),
            });
            paint(win, cx);
            scroll.scroll_to_item(1);
            paint(win, cx);
            let top = scroll.bounds_for_item(1).context("preview")?.top() + scroll.offset().y;
            pointer(
                win,
                cx,
                point(px(28.), top + px(if live { 10. } else { 23. })),
            );
            win.blur(cx);
            win.focus_next(cx);
            win.focus_next(cx);
            paint(win, cx);
            let keystroke = Keystroke::parse("enter")?;
            win.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            win.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            ensure!(
                clicked.borrow().as_slice()
                    == [
                        EditorLink {
                            entry: entry.clone(),
                            topic: Some("alpha".into())
                        },
                        EditorLink {
                            entry: travel.clone(),
                            topic: None
                        }
                    ],
                "preview click + Enter: {:?}",
                clicked.borrow()
            );
            if let Some(c) = case {
                ensure!(c["preview"] == json!([["source", "alpha"], ["travel"]]));
            }
            let field = mount(&format!("Short {text}"), &marks(6), Language::En, win, cx);
            for w in [
                218., 230., 243., 254., 266., 275., 286., 300., 312., 324., 336.,
            ] {
                width.set(w);
                paint(win, cx);
                let e = field.read(cx);
                let l = e.layout.as_ref().context("narrow layout")?;
                ensure!(
                    l.dimensions().0.size.width == px(w - if live { 36. } else { 53. }),
                    "actual text width {:?}",
                    l.dimensions().0.size.width
                );
                let mut top = Vec::new();
                for (span, item) in e.resolved_links() {
                    let fragments = l.fragments(span.clone());
                    ensure!(
                        fragments.len() == 1,
                        "width {w}, live {live}, {} split: {fragments:?}",
                        item.title
                    );
                    let rect = fragments[0];
                    let icon = point(rect.left() + px(12.), rect.center().y);
                    ensure!(
                        l.hit(icon) == span.start
                            && l.caret(span.start + 1).center().y == rect.center().y,
                        "icon drift at {w} {live} {rect:?}"
                    );
                    top.push(rect.top());
                }
                if w == 218. {
                    ensure!(
                        top.len() == 2 && top[0] < top[1],
                        "reference narrow positions {top:?}"
                    );
                }
                if let Some(c) = case {
                    let row = &c["positions"][format!("{w}")];
                    ensure!(
                        row.is_array()
                            && top.len() == 2
                            && top
                                .iter()
                                .enumerate()
                                .all(|(i, y)| row[i].as_f64() == Some(f32::from(*y) as f64)),
                        "row mismatch width {w}, live {live}, reference {row}, GPUI {top:?}"
                    );
                }
            }
            ensure!(!resona_platform::visible(win));
        }
        Ok(())
    })
}
