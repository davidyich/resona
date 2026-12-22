use super::*;
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, Entity, Keystroke, size};
#[cfg(windows)]
use gpui::{MouseUpEvent, PlatformInput, WindowBounds, WindowOptions};
#[cfg(windows)]
use std::{cell::RefCell, rc::Rc};

#[cfg(windows)]
mod links;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod tasks;

struct TestEditor(Entity<Editor>);

#[cfg(windows)]
fn pointer(win: &mut Window, cx: &mut App, position: gpui::Point<Pixels>) {
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
}

#[cfg(windows)]
fn paint(win: &mut Window, cx: &mut App) {
    // The second pass positions menus using the editor's last shaped lines.
    for _ in 0..2 {
        win.refresh();
        win.draw(cx).clear(cx);
    }
}

#[cfg(windows)]
struct ReferencePreview {
    scroll: gpui::ScrollHandle,
    refs: References,
    text: String,
    live: Option<serde_json::Value>,
    clicked: Rc<RefCell<Vec<EditorLink>>>,
}

#[cfg(windows)]
impl Render for ReferencePreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.refs.palette.unwrap();
        let clicked = self.clicked.clone();
        let callback = move |link: &EditorLink, _: &mut Window, _: &mut App| {
            clicked.borrow_mut().push(link.clone())
        };
        let body = if let Some(marks) = self.live.as_ref() {
            crate::markdown::recording(&self.text, marks, p, &self.refs, callback)
        } else {
            crate::markdown::linked(&self.text, p, &self.refs, callback)
        };
        div()
            .size_full()
            .font_family(crate::style::FONT)
            .id("reference-scroll")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(crate::markdown::view(
                &"## Resona\n\nShared workspace\n\n".repeat(12),
                p,
            ))
            .child(body)
            .child(div().child("Next paragraph"))
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn hidden_b2_reference_picker() -> Result<()> {
    use crate::style::{Language, Palette};
    use resona_library::{Entry, Library};
    use serde_json::json;
    run_hidden(|_, win, cx| {
        for (lang, dark, glass) in [Language::Ru, Language::En].into_iter().flat_map(|lang| {
            [false, true].into_iter().flat_map(move |dark| {
                [false, true]
                    .into_iter()
                    .map(move |glass| (lang, dark, glass))
            })
        }) {
            let dir = tempfile::tempdir()?;
            let mut lib = Library::open_writable(dir.path())?;
            let mut meeting = Entry::new("meeting", "Design review");
            meeting.status = "ready".into();
            meeting.objects = vec![
                json!({"id":"project-alpha","title":"Alpha","type":"project","at":0,"aliases":["Roadmap"]}),
            ];
            meeting.objects.extend((0..19).map(|id| json!({"id":format!("object-{id}"),"title":format!("Very long fixture title in both languages — очень длинное название {id}"),"type":"project","at":0})));
            let object_id = meeting.id.clone();
            lib.put(meeting)?;
            let mut travel = Entry::new("note", "Travel plan");
            travel.status = "ready".into();
            let travel_id = travel.id.clone();
            lib.put(travel)?;
            let mut hidden = Entry::new("dictation", "Excluded dictation");
            hidden.status = "ready".into();
            lib.put(hidden)?;
            let mut entry = Entry::new("note", "Current");
            entry.status = "ready".into();
            let id = entry.id.clone();
            lib.put(entry)?;
            let p = if glass {
                Palette::new(dark).with_glass()
            } else {
                Palette::new(dark)
            };
            let refs = References::new(&lib, lang, Some(&id), None).with_palette(p);
            ensure!(refs.find("Current").is_empty());
            ensure!(refs.find("Excluded dictation").is_empty());
            ensure!(refs.find("Roadmap").len() == 1 && refs.find("Travel").len() == 1);
            ensure!(
                References::new(&lib, lang, None, Some("project-alpha"))
                    .find("Roadmap")
                    .is_empty()
            );
            let note = win
                .replace_root(cx, |_, cx| {
                    TestEditor(cx.new(|cx| {
                        Editor::new(String::new(), "Note".into(), true, cx)
                            .markdown(lang)
                            .references(refs.clone())
                    }))
                })
                .read(cx)
                .0
                .clone();
            let focus = note.focus_handle(cx);
            focus.focus(win, cx);
            paint(win, cx);
            let insert = |editor: &Entity<Editor>, text: &str, win: &mut Window, cx: &mut App| {
                editor.update(cx, |e, cx| e.replace_text_in_range(None, text, win, cx));
                paint(win, cx);
            };
            insert(&note, "@", win, cx);
            let query = note
                .read(cx)
                .reference_search_field()
                .context("missing @ search")?;
            ensure!(query.focus_handle(cx).is_focused(win));
            key(win, cx, "up")?;
            paint(win, cx);
            {
                let menu = note
                    .read(cx)
                    .reference_popup
                    .as_ref()
                    .context("missing options")?;
                let panel = menu.bounds.get().context("missing bounds")?;
                let rows = (0..menu.scroll.children_count())
                    .filter_map(|i| menu.scroll.bounds_for_item(i))
                    .map(|r| Bounds::new(r.origin + menu.scroll.offset(), r.size))
                    .collect::<Vec<_>>();
                ensure!(
                    panel.top() >= px(8.)
                        && panel.bottom() <= win.viewport_size().height - px(8.)
                        && panel.left() >= px(8.)
                        && panel.right() <= win.viewport_size().width - px(8.),
                    "menu bounds {panel:?}"
                );
                ensure!(
                    query
                        .read(cx)
                        .layout
                        .as_ref()
                        .context("missing query layout")?
                        .dimensions()
                        .0
                        .size
                        .height
                        == px(36.),
                    "the search field must use the full row height"
                );
                ensure!(
                    rows.len() == 22
                        && menu.active == 21
                        && rows.iter().all(|row| row.size.height == px(48.)),
                    "rows {}, active {}, matches {}, first {:?}, last {:?}",
                    rows.len(),
                    menu.active,
                    menu.matches.len(),
                    rows.first(),
                    rows.last()
                );
                ensure!(
                    rows[21].top() >= panel.top() + px(48.) && rows[21].bottom() <= panel.bottom(),
                    "last option {:?} in {panel:?}, scroll {:?}",
                    rows[21],
                    menu.scroll.offset()
                );
            }
            key(win, cx, "down")?;
            paint(win, cx);
            ensure!(note.read(cx).reference_popup.as_ref().unwrap().active == 0);
            insert(&query, "Not in catalog", win, cx);
            key(win, cx, "enter")?;
            ensure!(note.read(cx).reference_open() && note.read(cx).value() == "@");
            key(win, cx, "ctrl-a")?;
            insert(&query, "Roadmap", win, cx);
            key(win, cx, "enter")?;
            paint(win, cx);
            ensure!(focus.is_focused(win) && !note.read(cx).reference_open());
            let object = "[@Alpha](#resona-object-project-alpha) ";
            ensure!(
                note.read(cx).value() == object,
                "object insertion {:?}",
                note.read(cx).value()
            );
            let field = note.read(cx);
            let layout = field.layout.as_ref().context("missing link layout")?;
            ensure!(field.doc.text == "@Alpha ", "display {:?}", field.doc.text);
            let first = layout.fragments(0..1)[0];
            ensure!(
                first.size.width > px(25.) && layout.hit(first.origin + point(px(7.), px(7.))) == 0,
                "icon hit geometry {first:?}"
            );
            for byte in 0..=field.doc.text.len() {
                ensure!(
                    layout.hit(layout.caret(byte).center()) == byte,
                    "caret mapping {byte}"
                );
            }
            key(win, cx, "ctrl-z")?;
            paint(win, cx);
            ensure!(note.read(cx).value() == "@" && note.read(cx).reference_open());
            key(win, cx, "escape")?;
            paint(win, cx);
            ensure!(focus.is_focused(win) && !note.read(cx).reference_open());
            key(win, cx, "ctrl-y")?;
            paint(win, cx);
            ensure!(note.read(cx).value() == object);
            insert(&note, "@", win, cx);
            let query = note
                .read(cx)
                .reference_search_field()
                .context("missing second search")?;
            insert(&query, "Travel", win, cx);
            key(win, cx, "enter")?;
            paint(win, cx);
            let expected = format!("{object}[@Travel plan](#resona-entry-{travel_id}) ");
            ensure!(
                note.read(cx).value() == expected,
                "second insertion {:?}",
                note.read(cx).value()
            );
            key(win, cx, "ctrl-a")?;
            key(win, cx, "ctrl-c")?;
            ensure!(
                note.read(cx)
                    .copied
                    .as_ref()
                    .and_then(ClipboardItem::text)
                    .as_deref()
                    == Some("@Alpha @Travel plan "),
                "copied text must not contain synthetic display padding or Markdown destinations"
            );
            lib.update(&id, json!({"notes":note.read(cx).value()}))?;
            drop(lib);
            let reopened = Library::open(dir.path())?;
            ensure!(reopened.get(&id).context("saved links")?.notes == expected);
            for value in [
                "name@site",
                "```\n@\n```",
                "[@Already](#resona-entry-missing)",
            ] {
                note.update(cx, |field, cx| {
                    field.set_value(value.to_owned(), cx);
                    field.place_caret(field.doc.text.find('@').unwrap() + 1, win, cx);
                });
                paint(win, cx);
                ensure!(
                    !note.read(cx).reference_open(),
                    "unexpected popup in {value}"
                );
            }
            note.update(cx, |field, cx| {
                field.set_value("|A|B|\n|-|-|\n|@|Keep|".into(), cx);
                field.place_caret(field.doc.text.find('@').unwrap() + 1, win, cx);
            });
            paint(win, cx);
            let query = note
                .read(cx)
                .reference_search_field()
                .context("table search")?;
            insert(&query, "Roadmap", win, cx);
            key(win, cx, "enter")?;
            paint(win, cx);
            ensure!(
                note.read(cx).value().contains(object.trim())
                    && note.read(cx).value().contains("Keep"),
                "table reference"
            );
            let clicked = Rc::new(RefCell::new(Vec::new()));
            let scroll_to_links =
                |scroll: &gpui::ScrollHandle, win: &mut Window, cx: &mut App| -> Result<_> {
                    paint(win, cx);
                    let initial = scroll.bounds_for_item(1).context("link body")?;
                    ensure!(
                        initial.top() > win.viewport_size().height,
                        "links start outside the viewport"
                    );
                    win.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: point(px(150.), px(130.)),
                            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-10_000.))),
                            ..Default::default()
                        }),
                        cx,
                    );
                    paint(win, cx);
                    let rect = scroll.bounds_for_item(1).context("visible link body")?;
                    let top = rect.top() + scroll.offset().y;
                    ensure!(
                        scroll.offset().y < px(-300.)
                            && top > px(0.)
                            && top < win.viewport_size().height,
                        "scroll {:?} top {top:?}",
                        scroll.offset()
                    );
                    Ok(top)
                };
            let scroll = gpui::ScrollHandle::default();
            win.replace_root(cx, |_, _| ReferencePreview {
                scroll: scroll.clone(),
                refs: refs.clone(),
                text: expected,
                live: None,
                clicked: clicked.clone(),
            });
            let top = scroll_to_links(&scroll, win, cx)?;
            pointer(win, cx, point(px(28.), top + px(23.)));
            ensure!(
                clicked.borrow().as_slice()
                    == [EditorLink {
                        entry: object_id,
                        topic: Some("project-alpha".into())
                    }],
                "object navigation {:?}",
                clicked.borrow()
            );
            let scroll = gpui::ScrollHandle::default();
            win.replace_root(cx, |_, _| ReferencePreview {
                scroll: scroll.clone(),
                refs,
                text: "@Travel plan".into(),
                live: Some(json!([{"from":0,"to":12,"href":format!("#resona-entry-{travel_id}")}])),
                clicked: clicked.clone(),
            });
            let top = scroll_to_links(&scroll, win, cx)?;
            pointer(win, cx, point(px(12.), top + px(9.)));
            ensure!(
                clicked.borrow().get(1)
                    == Some(&EditorLink {
                        entry: travel_id,
                        topic: None
                    }),
                "recording navigation {:?}",
                clicked.borrow()
            );
            win.blur(cx);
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
            win.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
            ensure!(
                clicked.borrow().len() == 3 && clicked.borrow()[1] == clicked.borrow()[2],
                "keyboard activation {:?}",
                clicked.borrow()
            );
            win.replace_root(cx, |_, _| TestEditor(note.clone()));
            note.update(cx, |e, cx| e.set_value("Anchor".into(), cx));
            focus.focus(win, cx);
            paint(win, cx);
            let appearance = format!(
                "{}-{}-{}",
                if lang == Language::En { "en" } else { "ru" },
                if dark { "dark" } else { "light" },
                if glass { "glass" } else { "solid" },
            );
            for action in ["cancel", "above", "below"] {
                note.update(cx, |editor, cx| {
                    editor.select(Selection { anchor: 6, head: 2 }, win, cx)
                });
                paint(win, cx);
                let selection = note.read(cx).doc.selected;
                pointer(win, cx, point(px(15.), px(22.)));
                paint(win, cx);
                let parent = note.read(cx).menu.rows.borrow().clone();
                ensure!(
                    parent.len() == 4 && note.read(cx).doc.selected == selection,
                    "block actions {action}"
                );
                if action == "cancel" {
                    menu_snapshot(win, cx, &appearance, "block")?;
                }
                if action == "below" {
                    key(win, cx, "down")?;
                }
                key(win, cx, "enter")?;
                paint(win, cx);
                ensure!(note.read(cx).value() == "Anchor");
                {
                    let rows = note.read(cx).menu.rows.borrow();
                    let nested_parent = note.read(cx).menu.parent_rows.borrow();
                    ensure!(
                        *nested_parent == parent,
                        "parent moved or disappeared with {action}: {parent:?} -> {nested_parent:?}"
                    );
                    ensure!(
                        rows.len() == 8
                            && rows.iter().all(|r| r.top() >= px(0.)
                                && r.left() >= px(0.)
                                && r.bottom() <= win.viewport_size().height
                                && r.right() <= win.viewport_size().width
                                && r.size.height == px(32.)
                                && parent.iter().all(|p| !p.intersects(r))),
                        "eight choices {rows:?}"
                    );
                }
                if action == "cancel" {
                    key(win, cx, "f2")?;
                    paint(win, cx);
                    ensure!(!focus.is_focused(win));
                    menu_snapshot(win, cx, &appearance, "insert")?;
                    key(win, cx, "escape")?;
                    paint(win, cx);
                    ensure!(*note.read(cx).menu.rows.borrow() == parent);
                    ensure!(note.read(cx).doc.selected == selection && !focus.is_focused(win));
                    key(win, cx, "enter")?;
                    paint(win, cx);
                    ensure!(note.read(cx).menu.rows.borrow().len() == 8);
                    pointer(win, cx, point(px(2.), px(2.)));
                    paint(win, cx);
                    ensure!(*note.read(cx).menu.rows.borrow() == parent);
                    key(win, cx, "escape")?;
                    paint(win, cx);
                    ensure!(note.read(cx).menu.rows.borrow().is_empty());
                    ensure!(note.read(cx).doc.selected == selection && !focus.is_focused(win));
                    focus.focus(win, cx);
                } else {
                    for _ in 0..5 {
                        key(win, cx, "down")?;
                    }
                    key(win, cx, "enter")?;
                    ensure!(
                        note.read(cx).value()
                            == if action == "above" {
                                "> \n\nAnchor"
                            } else {
                                "Anchor\n\n> "
                            },
                        "insert {action} {:?}",
                        note.read(cx).value()
                    );
                    key(win, cx, "ctrl-z")?;
                }
                paint(win, cx);
                ensure!(note.read(cx).value() == "Anchor" && focus.is_focused(win));
            }
            if lang == Language::En && !dark && !glass {
                for (choice, typed) in [
                    "X",
                    "## X",
                    "- X",
                    "1. X",
                    "- [ ] X",
                    "> X",
                    "```\nX\n```",
                    "| X |  |\n| --- | --- |\n|  |  |",
                ]
                .iter()
                .enumerate()
                {
                    pointer(win, cx, point(px(15.), px(22.)));
                    paint(win, cx);
                    let actions = Editor::revealed_block_rows(&note, win, cx);
                    ensure!(
                        actions.len() == 4,
                        "missing block actions for item {choice}"
                    );
                    let below = actions[1].center();
                    pointer(win, cx, below);
                    paint(win, cx);
                    let choices = Editor::revealed_block_rows(&note, win, cx);
                    ensure!(
                        choices.len() == 8,
                        "missing insertion choices for item {choice}"
                    );
                    let option = choices[choice].center();
                    pointer(win, cx, option);
                    paint(win, cx);
                    insert(&note, "X", win, cx);
                    ensure!(
                        note.read(cx).doc.value() == format!("Anchor\n\n{typed}"),
                        "typed into choice {choice}: {:?}",
                        note.read(cx).doc.value()
                    );
                    key(win, cx, "ctrl-z")?;
                    key(win, cx, "ctrl-z")?;
                    paint(win, cx);
                    ensure!(note.read(cx).value() == "Anchor");
                }
            }
            exercise_note_toolbars(&note, &appearance, win, cx)?;
            ensure!(!resona_platform::visible(win));
        }
        Ok(())
    })
}

#[cfg(windows)]
fn exercise_note_toolbars(
    note: &Entity<Editor>,
    appearance: &str,
    win: &mut Window,
    cx: &mut App,
) -> Result<()> {
    let source =
        "Read the sample\n\n| Fruit | Count |\n| --- | --- |\n| apple | 1 |\n\nAnother paragraph";
    note.update(cx, |editor, cx| {
        editor.set_value(source.into(), cx);
        editor.select(
            Selection {
                anchor: 15,
                head: 9,
            },
            win,
            cx,
        );
    });
    paint(win, cx);
    let selection = note.read(cx).doc.selected;
    key(win, cx, "f2")?;
    key(win, cx, "right")?;
    paint(win, cx);
    ensure!(note.read(cx).menu.rows.borrow().len() == 8);
    menu_snapshot(win, cx, appearance, "format")?;
    key(win, cx, "escape")?;
    paint(win, cx);
    ensure!(note.read(cx).focus.is_focused(win) && note.read(cx).doc.selected == selection);
    note.update(cx, |editor, cx| editor.select(selection, win, cx));
    paint(win, cx);
    key(win, cx, "f2")?;
    key(win, cx, "right")?;
    key(win, cx, "enter")?;
    ensure!(note.read(cx).value().starts_with("Read the *sample*"));
    ensure!(note.read(cx).focus.is_focused(win) && note.read(cx).doc.selected == selection);
    key(win, cx, "ctrl-z")?;
    ensure!(note.read(cx).value() == source);

    note.update(cx, |editor, cx| {
        let at = editor.doc.text.find("apple").unwrap();
        editor.move_to(at, false, win, cx);
    });
    paint(win, cx);
    key(win, cx, "f2")?;
    paint(win, cx);
    ensure!(note.read(cx).menu.rows.borrow().len() == 5);
    menu_snapshot(win, cx, appearance, "table")?;
    key(win, cx, "enter")?;
    let editor = note.read(cx);
    ensure!(editor.focus.is_focused(win));
    ensure!(editor.value() != source && editor.value().contains("| apple"));
    ensure!(editor.doc.text[editor.doc.selected.head..].starts_with("apple"));
    key(win, cx, "ctrl-z")?;
    ensure!(note.read(cx).value() == source);
    Ok(())
}

#[cfg(windows)]
fn menu_snapshot(win: &mut Window, cx: &mut App, appearance: &str, state: &str) -> Result<()> {
    #[cfg(feature = "gpu-probe")]
    if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
        let dir = std::path::PathBuf::from(dir);
        for (delay, suffix) in [(0, "-opening"), (55, "-moving"), (195, "")] {
            if delay > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                win.draw(cx).clear(cx);
            }
            win.render_to_image()?
                .save(dir.join(format!("note-menu-{state}-{appearance}{suffix}.png")))?;
        }
    }
    let _ = (win, cx, appearance, state);
    Ok(())
}

impl Render for TestEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.0.read(cx).refs.as_ref().and_then(|refs| refs.palette);
        div()
            .size_full()
            .font_family(crate::style::FONT)
            .when_some(palette, |root, palette| {
                root.bg(palette.bg).text_color(palette.ink)
            })
            .child(self.0.clone())
    }
}

// Use the real platform shaper and dispatch tree. GPUI's Windows headless
// backend intentionally has neither windows nor a font system.
#[cfg(windows)]
#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn native_editor_render() -> Result<()> {
    run_hidden(exercise)
}

#[cfg(windows)]
#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn hidden_sensitive_editor_geometry() -> Result<()> {
    run_hidden(|_, win, cx| {
        let input = win
            .replace_root(cx, |_, cx| {
                TestEditor(cx.new(|cx| {
                    Editor::new("AЖ🙂界z".into(), "Password".into(), false, cx).sensitive()
                }))
            })
            .read(cx)
            .0
            .clone();
        input.read(cx).focus.clone().focus(win, cx);
        paint(win, cx);

        let bytes = [0, 1, 3, 7, 10, 11];
        let units = [0, 1, 2, 4, 5, 6];
        let carets = {
            let layout = input.read(cx).layout.as_ref().context("missing layout")?;
            ensure!(layout.edges(3) == (0..11));
            bytes.map(|byte| layout.caret(byte))
        };
        let pitch = carets[1].left() - carets[0].left();
        ensure!(pitch > px(2.));
        for (i, pair) in carets.windows(2).enumerate() {
            let advance = pair[1].left() - pair[0].left();
            ensure!((advance - pitch).abs() < px(0.5), "uneven bullet spacing");
            for (fraction, expected) in [(0.25, i), (0.75, i + 1)] {
                let pos = point(pair[0].left() + advance * fraction, pair[0].center().y);
                pointer(win, cx, pos);
                ensure!(input.read(cx).doc.selected.range() == (bytes[expected]..bytes[expected]));
                let index = input.update(cx, |editor, cx| {
                    editor.character_index_for_point(pos, win, cx)
                });
                ensure!(index == Some(units[expected]));
            }
        }

        input.update(cx, |editor, cx| -> Result<()> {
            let viewport = editor.layout.as_ref().unwrap().viewport_bounds();
            editor.set_selected_text_range(1..5, win, cx);
            ensure!(editor.doc.selected.range() == (1..10));
            let fragments = editor.selection_bounds_for_range(1..5, viewport, win, cx);
            ensure!(fragments.len() == 1);
            ensure!(fragments[0].left() == carets[1].left());
            ensure!(fragments[0].right() == carets[4].left());
            editor.replace_and_mark_text_in_range(None, "🙂Я", Some(2..2), win, cx);
            ensure!(editor.marked_text_range(win, cx) == Some(1..4));
            Ok(())
        })?;
        paint(win, cx);
        input.update(cx, |editor, cx| {
            let layout = editor.layout.as_ref().context("missing IME layout")?;
            ensure!(layout.caret(editor.doc.selected.head).origin == carets[2].origin);
            let bounds = layout.viewport_bounds();
            let marked = editor.selection_bounds_for_range(1..4, bounds, win, cx);
            ensure!(marked.len() == 1 && marked[0].right() == carets[3].left());
            ensure!(editor.text_for_range(1..4, &mut None, win, cx).is_none());
            Ok(())
        })
    })
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop with D3D11"]
fn hidden_block_drag() -> Result<()> {
    run_hidden(|_, win, cx| {
        let source = "**Первый**\n\nSecond\n\nThird";
        let note = win
            .replace_root(cx, |_, cx| {
                TestEditor(cx.new(|cx| {
                    Editor::new(source.into(), "Заметка".into(), true, cx)
                        .markdown(crate::style::Language::Ru)
                }))
            })
            .read(cx)
            .0
            .clone();
        note.read(cx).focus.clone().focus(win, cx);
        paint(win, cx);
        let layout = note.read(cx).layout.as_ref().context("missing layout")?;
        let handle = layout.caret(0).origin + point(px(-16.), px(10.));
        let end = layout.caret(note.read(cx).doc.text.len()).origin + point(px(0.), px(25.));
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position: handle,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: end,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
        paint(win, cx);
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position: end,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        paint(win, cx);
        ensure!(
            note.read(cx).value() == "Second\n\nThird\n\n**Первый**",
            "drop failed: {}",
            note.read(cx).value()
        );
        key(win, cx, "ctrl-z")?;
        ensure!(note.read(cx).value() == source);
        Ok(())
    })
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop with D3D11"]
fn hidden_table_resize() -> Result<()> {
    run_hidden(|_, win, cx| {
        let source = "| Фрукт | Штук |\n| --- | ---: |\n| Зелёное яблоко | 3 |\n| | 2 |";
        let note = win
            .replace_root(cx, |_, cx| {
                TestEditor(cx.new(|cx| {
                    Editor::new(source.into(), "Заметка".into(), true, cx)
                        .markdown(crate::style::Language::Ru)
                }))
            })
            .read(cx)
            .0
            .clone();
        note.read(cx).focus.clone().focus(win, cx);
        paint(win, cx);
        let layout = note.read(cx).layout.as_ref().context("missing grid")?;
        let first = layout.caret(note.read(cx).doc.text.find("Фрукт").unwrap());
        let auto = ((f32::from(layout.dimensions().0.size.width) - 6.) / 2.).floor();
        let boundary = first.origin + point(px(auto - 9.), px(7.));
        ensure!(
            layout.resize_at(boundary).is_some(),
            "missing column edge at {boundary:?}"
        );
        let drag = |dx, win: &mut Window, cx: &mut App| {
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position: boundary,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            let position = boundary + point(px(dx), px(0.));
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }),
                cx,
            );
            paint(win, cx);
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            paint(win, cx);
        };
        for dx in [-75., 60.] {
            drag(dx, win, cx);
            let editor = note.read(cx);
            let grid = editor
                .doc
                .source
                .as_ref()
                .unwrap()
                .grids()
                .next()
                .context("lost table")?;
            ensure!(
                grid.widths == [(auto + dx) as u16, (auto - dx) as u16],
                "drag {dx}: {:?}",
                grid.widths
            );
            let layout = editor.layout.as_ref().context("missing resized grid")?;
            let cell = grid.cells[1].clone();
            ensure!(layout.hit(layout.caret(cell.start).origin) == cell.start);
            ensure!(layout.resize_at(boundary + point(px(dx), px(0.))).is_some());
            if dx < 0. {
                ensure!(
                    layout.fragments(grid.cells[2].clone()).len() > 1,
                    "cell must wrap"
                );
            }
            #[cfg(feature = "gpu-probe")]
            if let Some(dir) = std::env::var_os("RESONA_UI_ARTIFACTS") {
                win.render_to_image()?
                    .save(std::path::PathBuf::from(dir).join(format!("grid-{dx}.png")))?;
            }
            key(win, cx, "ctrl-z")?;
            paint(win, cx);
            ensure!(
                note.read(cx).value() == source,
                "resize should undo as one edit"
            );
        }
        Ok(())
    })
}

#[cfg(windows)]
struct NoteFlow {
    editor: Entity<Editor>,
    scroll: gpui::ScrollHandle,
}

#[cfg(windows)]
impl Render for NoteFlow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("note-flow")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .text_size(px(16.))
            .line_height(px(26.))
            .child(self.editor.clone())
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop with D3D11"]
fn hidden_note_table_viewport() -> Result<()> {
    run_hidden(|_, win, cx| {
        let source = concat!(
            "Above\n\n",
            "| Alpha | Bravo | Charlie |\n| --- | --- | --- |\n| Delta | Echo | Foxtrot |\n\n",
            "Between\n\n",
            "<!-- resona-columns: 210,210 -->\n",
            "| First | Second |\n| --- | --- |\n| Third | Fourth |\n\n",
        )
        .to_owned()
            + &"Long note paragraph\n\n".repeat(12)
            + "End of note";
        let scroll = gpui::ScrollHandle::default();
        let note = win
            .replace_root(cx, |_, cx| {
                let scroll_to_caret = scroll.clone();
                NoteFlow {
                    editor: cx.new(|cx| {
                        Editor::new(source, "Note".into(), true, cx)
                            .markdown(crate::style::Language::En)
                            .document_flow(move |_| Some((scroll_to_caret.clone(), px(0.), px(0.))))
                    }),
                    scroll: scroll.clone(),
                }
            })
            .read(cx)
            .editor
            .clone();
        note.read(cx).focus.clone().focus(win, cx);
        paint(win, cx);
        let byte = |word, cx: &App| note.read(cx).doc.text.find(word).unwrap();
        let caret = |word, cx: &App| note.read(cx).layout.as_ref().unwrap().caret(byte(word, cx));
        let center = |word, cx: &App| caret(word, cx).origin + point(px(3.), px(7.));
        let send_scroll = |delta, position, win: &mut Window, cx: &mut App| {
            win.dispatch_event(
                PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: gpui::ScrollDelta::Pixels(point(px(delta), px(0.))),
                    ..Default::default()
                }),
                cx,
            );
            paint(win, cx);
        };
        let first = caret("Alpha", cx);
        send_scroll(-100., center("Alpha", cx), win, cx);
        ensure!(
            caret("Alpha", cx) == first,
            "a fitting table scrolled from {first:?} to {:?}, parent {:?}",
            caret("Alpha", cx),
            scroll.offset(),
        );
        let start = center("Foxtrot", cx);
        let end = center("Bravo", cx);
        win.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                position: start,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: end,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
        win.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                position: end,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        key(win, cx, "ctrl-c")?;
        ensure!(
            note.read(cx)
                .copied
                .as_ref()
                .and_then(ClipboardItem::text)
                .as_deref()
                == Some("Bravo\tCharlie\nEcho\tFoxtrot"),
            "reverse cell drag must select just the rectangle"
        );
        let pos = byte("Third", cx);
        note.update(cx, |editor, cx| editor.move_to(pos, false, win, cx));
        paint(win, cx);
        ensure!(
            scroll.offset().y < px(0.),
            "the scroll parent must reveal the table caret"
        );
        let paragraph = caret("Between", cx);
        let first = caret("First", cx);
        let position = center("Third", cx);
        let editor = note.read(cx);
        let layout = editor.layout.as_ref().unwrap();
        ensure!(
            scroll.bounds().contains(&position),
            "scroll position {position:?} outside {:?}",
            scroll.bounds()
        );
        ensure!(
            layout
                .scroll_table(position, px(-100.), &editor.table_scroll)
                .is_some(),
            "wide table cannot scroll at {position:?}, viewport {:?}, widths {:?}",
            layout.dimensions().0,
            editor
                .doc
                .source
                .as_ref()
                .unwrap()
                .grids()
                .map(|grid| grid.widths)
                .collect::<Vec<_>>(),
        );
        send_scroll(-100., position, win, cx);
        ensure!(caret("Between", cx) == paragraph);
        ensure!(
            caret("First", cx).left() < first.left() - px(25.),
            "scroll at {position:?} moved the first cell from {first:?} to {:?}, table offsets {:?}",
            caret("First", cx),
            note.read(cx).table_scroll,
        );
        ensure!(
            note.read(cx).scroll.x == px(0.),
            "only the table may scroll sideways"
        );
        #[cfg(feature = "gpu-probe")]
        if let Some(dir) = std::env::var_os("RESONA_PROBE_OUTPUT") {
            win.render_to_image()?
                .save(std::path::PathBuf::from(dir).join("wide-note-table.png"))?;
        }
        key(win, cx, "shift-tab")?;
        paint(win, cx);
        ensure!(note.read(cx).doc.selected.range().start == byte("Second", cx));
        key(win, cx, "shift-tab")?;
        ensure!(note.read(cx).doc.selected.range().start == byte("First", cx));
        key(win, cx, "tab")?;
        ensure!(note.read(cx).doc.selected.range().start == byte("Second", cx));
        key(win, cx, "ctrl-end")?;
        paint(win, cx);
        let before = caret("End of note", cx);
        ensure!(before.bottom() <= scroll.bounds().bottom());
        key(win, cx, "enter")?;
        paint(win, cx);
        let editor = note.read(cx);
        let layout = editor.layout.as_ref().unwrap();
        ensure!(layout.caret(editor.doc.selected.head).bottom() <= scroll.bounds().bottom());
        ensure!(
            layout.max_scroll.y == px(0.),
            "vertical scrolling belongs to the note card"
        );
        ensure!(editor.value().ends_with("End of note\n"));
        Ok(())
    })
}

#[cfg(windows)]
fn run_hidden(exercise: fn(&Entity<Editor>, &mut Window, &mut App) -> Result<()>) -> Result<()> {
    let result = Rc::new(RefCell::new(None));
    let probe = result.clone();
    gpui_platform::application().run(move |cx| {
        crate::style::init_fonts(cx);
        init(cx);
        let open = cx.open_window(
            WindowOptions {
                show: false,
                focus: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(360.), px(240.)),
                    cx,
                ))),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| {
                    TestEditor(
                        cx.new(|cx| Editor::new("Я🙂Z".into(), "Поиск".into(), false, cx).search()),
                    )
                })
            },
        );
        cx.spawn(async move |cx| {
            let opened = open.await;
            if let Ok(handle) = &opened {
                // A never-shown HWND retains CW_USEDEFAULT until WM_SIZE.
                let window: AnyWindowHandle = (*handle).into();
                let _ = window.update(cx, |_, win, _| win.resize(size(px(360.), px(240.))));
                for _ in 0..50 {
                    if window
                        .update(cx, |_, win, _| win.viewport_size().width > px(100.))
                        .unwrap_or(false)
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
            }
            let outcome = opened.and_then(|handle| {
                let window: AnyWindowHandle = handle.into();
                window.update(cx, |root, win, cx| {
                    let input = root
                        .downcast::<TestEditor>()
                        .ok()
                        .context("missing input")?
                        .read(cx)
                        .0
                        .clone();
                    win.draw(cx).clear(cx);
                    ensure!(!resona_platform::visible(win));
                    let run = exercise(&input, win, cx);
                    ensure!(!resona_platform::visible(win));
                    win.remove_window();
                    run
                })?
            });
            *probe.borrow_mut() = Some(outcome);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    result
        .take()
        .context("GPUI exited before the render probe ran")?
}

#[cfg(target_os = "macos")]
fn run_hidden(
    exercise: impl FnOnce(&Entity<Editor>, &mut Window, &mut App) -> Result<()>,
) -> Result<()> {
    let mut cx = gpui::TestAppContext::single();
    cx.update(init);
    let window = cx.open_window(size(px(360.), px(240.)), |_, cx| {
        TestEditor(cx.new(|cx| Editor::new("Я🙂Z".into(), "Поиск".into(), false, cx).search()))
    });
    let window: AnyWindowHandle = window.into();
    cx.update(|cx| {
        window.update(cx, |root, win, cx| {
            let input = root.downcast::<TestEditor>().unwrap().read(cx).0.clone();
            win.draw(cx).clear(cx);
            exercise(&input, win, cx)
        })
    })?
}

fn key(win: &mut Window, cx: &mut App, name: &'static str) -> Result<()> {
    #[cfg(target_os = "macos")]
    let name = match name {
        "ctrl-b" => "cmd-b",
        "ctrl-v" => "cmd-v",
        "ctrl-shift-v" => "cmd-shift-v",
        "ctrl-z" => "cmd-z",
        "ctrl-y" => "cmd-shift-z",
        name => name,
    };
    ensure!(
        win.dispatch_keystroke(Keystroke::parse(name)?, cx),
        "unhandled {name}"
    );
    Ok(())
}

#[cfg(windows)]
fn exercise(input: &gpui::Entity<Editor>, win: &mut Window, cx: &mut App) -> Result<()> {
    let bounds = |input: &gpui::Entity<Editor>, cx: &App, range| {
        input
            .read(cx)
            .layout
            .as_ref()
            .map(|l| l.fragments(range))
            .context("missing painted layout")
    };
    let focus = input.read(cx).focus.clone();
    let glyph = bounds(input, cx, 0..2)?[0];
    ensure!(
        glyph.size.width > px(2.) && glyph.size.height > px(5.),
        "unshaped first glyph"
    );
    let position = glyph.origin + point(px(1.), px(4.));
    win.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    win.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    ensure!(
        focus.is_focused(win),
        "pointer focus at {position:?} in {:?}",
        win.viewport_size()
    );
    ensure!(input.read(cx).doc.selected.head == 0, "pointer hit test");
    win.blur(cx);
    win.focus_next(cx);
    ensure!(focus.is_focused(win), "tab focus");
    win.draw(cx).clear(cx);
    key(win, cx, "right")?;
    ensure!(input.read(cx).at_query_edge(true) && input.read(cx).at_query_edge(false));
    key(win, cx, "shift-right")?;
    ensure!(
        input.read(cx).doc.selected.range() == (2..6),
        "grapheme selection"
    );
    ensure!(!input.read(cx).at_query_edge(true) && !input.read(cx).at_query_edge(false));
    input.update(cx, |editor, cx| {
        editor.replace_and_mark_text_in_range(None, "に🙂", Some(1..3), win, cx);
    });
    win.draw(cx).clear(cx);
    ensure!(input.read(cx).doc.marked == Some(2..9), "IME mark");
    ensure!(!input.read(cx).at_query_edge(true) && !input.read(cx).at_query_edge(false));
    ensure!(
        input.read(cx).doc.selected.range() == (5..9),
        "IME selection"
    );
    input.update(cx, |editor, cx| {
        editor.replace_text_in_range(None, "日", win, cx)
    });
    ensure!(input.read(cx).value() == "Я日Z", "IME commit");
    key(win, cx, "ctrl-z")?;
    ensure!(input.read(cx).value() == "Я🙂Z", "undo IME");
    key(win, cx, "ctrl-a")?;
    key(win, cx, "x")?;
    key(win, cx, "shift-enter")?;
    key(win, cx, "y")?;
    key(win, cx, "enter")?;
    ensure!(input.read(cx).value() == "x\ny", "search line breaks");
    win.draw(cx).clear(cx);
    let fragments = bounds(input, cx, 0..3)?;
    ensure!(
        fragments.len() == 2 && fragments[0].top() < fragments[1].top(),
        "row bounds"
    );
    input.update(cx, |editor, cx| {
        editor.set_value("Перенос ".repeat(120), cx);
    });
    win.draw(cx).clear(cx);
    ensure!(
        bounds(input, cx, 0..input.read(cx).value().len())?.len() > 5,
        "soft wrapping"
    );
    ensure!(!input.read(cx).at_query_edge(true) && input.read(cx).at_query_edge(false));
    key(win, cx, "left")?;
    ensure!(!input.read(cx).at_query_edge(true) && !input.read(cx).at_query_edge(false));
    input.update(cx, |editor, cx| editor.place_caret(0, win, cx));
    ensure!(input.read(cx).at_query_edge(true) && !input.read(cx).at_query_edge(false));
    let source = "## Заголовок\n\n**Жирный** и [ссылка](https://example.test/)\n\n| Fruit | Count |\n| --- | ---: |\n| apple | 1 |\n\n- [x] `код`";
    let note = win
        .replace_root(cx, |_, cx| {
            TestEditor(cx.new(|cx| {
                Editor::new(source.into(), "Заметка".into(), true, cx)
                    .markdown(crate::style::Language::Ru)
            }))
        })
        .read(cx)
        .0
        .clone();
    note.read(cx).focus.clone().focus(win, cx);
    win.draw(cx).clear(cx);
    ensure!(
        note.read(cx)
            .doc
            .text
            .starts_with("Заголовок\n\nЖирный и ссылка"),
        "projected Markdown"
    );
    ensure!(
        bounds(&note, cx, 0..18)?[0].size.width > px(28.),
        "heading width"
    );
    key(win, cx, "shift-end")?;
    win.draw(cx).clear(cx);
    key(win, cx, "f2")?;
    win.draw(cx).clear(cx);
    ensure!(
        !note.read(cx).focus.is_focused(win),
        "F2 moves focus to the formatting menu"
    );
    key(win, cx, "escape")?;
    ensure!(
        note.read(cx).focus.is_focused(win),
        "Escape restores focus to note"
    );
    key(win, cx, "ctrl-b")?;
    win.draw(cx).clear(cx);
    ensure!(
        note.read(cx).value().starts_with("## **Заголовок**"),
        "mark selected heading"
    );
    key(win, cx, "ctrl-z")?;
    ensure!(note.read(cx).value() == source, "undo formatted selection");
    let table = note.read(cx).doc.text.find("apple").unwrap();
    note.update(cx, |editor, cx| editor.move_to(table, false, win, cx));
    key(win, cx, "tab")?;
    let field = note.read(cx);
    ensure!(
        &field.doc.text[field.doc.selected.range()] == "1",
        "Tab into next table cell"
    );
    key(win, cx, "2")?;
    // Both serialized tables below come from beta.16 readNoteMarkdown().write().
    ensure!(
        note.read(cx).value()
            == source.replace(
                "| --- | ---: |\n| apple | 1 |",
                "| ----- | ----: |\n| apple |     2 |"
            ),
        "replace table cell"
    );
    let text = note.read(cx).value().to_owned();
    note.update(cx, |editor, cx| {
        editor.set_value(String::new(), cx);
        editor.replace_text_in_range(None, "/", win, cx);
    });
    win.draw(cx).clear(cx);
    #[cfg(windows)]
    ensure!(
        note.read(cx).block_menu_rows().len() == 8,
        "all slash choices must be visible after the first draw"
    );
    key(win, cx, "up")?;
    key(win, cx, "enter")?;
    ensure!(
        note.read(cx).value() == "|   |   |\n| - | - |\n|   |   |",
        "slash command inserts table"
    );
    let preview = win.replace_root(cx, |_, _| Preview {
        text,
        height: Default::default(),
    });
    win.draw(cx).clear(cx);
    ensure!(
        preview.read(cx).height.get() > px(120.),
        "Markdown preview has no layout"
    );
    Ok(())
}

#[test]
#[cfg_attr(windows, ignore = "requires an interactive Windows session with D3D11")]
fn hidden_markdown_cells() -> Result<()> {
    use crate::style::Language;
    use resona_library::{Entry, Library};
    use serde_json::{Value, json};

    run_hidden(|_, win, cx| {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../markdown/reference.json"))?;
        for lang in [Language::Ru, Language::En] {
            let old = lang.t("прежнее", "previous");
            let case = cases
                .iter()
                .find(|c| c["find"] == old)
                .context("paste fixture")?;
            let source = case["source"].as_str().context("Markdown source")?;
            let pasted = case["paste"].as_str().context("clipboard text")?;
            let flat = lang.t("Роза|Лилия Лето 🌷", "Rose|Lily Summer 🌷");
            let expected = case["expected"].as_str().context("beta table paste")?;
            let label = lang.t("Заметка", "Note");
            let note = win
                .replace_root(cx, |_, cx| {
                    TestEditor(cx.new(|cx| {
                        Editor::new(source.into(), label.into(), true, cx).markdown(lang)
                    }))
                })
                .read(cx)
                .0
                .clone();
            let focus = note.read(cx).focus.clone();
            focus.focus(win, cx);
            win.draw(cx).clear(cx);
            let first = note
                .read(cx)
                .doc
                .text
                .rfind(lang.t("А", "A"))
                .context("first cell")?;
            note.update(cx, |editor, cx| editor.place_caret(first, win, cx));
            let selected = |cx: &App, text: &str| {
                let doc = &note.read(cx).doc;
                &doc.text[doc.selected.range()] == text
            };
            key(win, cx, "tab")?;
            ensure!(selected(cx, old), "Tab did not select the target cell");
            // Use the actual GPUI input handler with an in-memory item.
            note.update(cx, |editor, cx| {
                editor.paste(ClipboardItem::new_string(pasted.to_owned()), win, cx)
            });
            win.draw(cx).clear(cx);
            ensure!(
                note.read(cx).value() == expected,
                "damaged table after paste"
            );
            ensure!(focus.is_focused(win) && note.read(cx).mention_caret().is_some());
            key(win, cx, "ctrl-z")?;
            ensure!(note.read(cx).value() == source && selected(cx, old));
            key(win, cx, "ctrl-y")?;
            ensure!(note.read(cx).value() == expected);
            key(win, cx, "tab")?;
            ensure!(selected(cx, "2"), "formatted neighbor was not preserved");
            key(win, cx, "shift-tab")?;
            ensure!(selected(cx, flat), "escaped text shown or wrong selection");
            win.draw(cx).clear(cx);
            key(win, cx, "f2")?;
            win.draw(cx).clear(cx);
            ensure!(!focus.is_focused(win));
            key(win, cx, "escape")?;
            ensure!(focus.is_focused(win) && selected(cx, flat));
            key(win, cx, "ctrl-b")?;
            win.draw(cx).clear(cx);
            let formatted = case["expectedBold"]
                .as_str()
                .context("beta formatted table")?;
            ensure!(note.read(cx).value() == formatted && selected(cx, flat));
            ensure!(!resona_platform::visible(win));
            let dir = tempfile::tempdir()?;
            let mut library = Library::open_writable(dir.path())?;
            let entry = Entry::new("note", label);
            let id = entry.id.clone();
            library.put(entry)?;
            library.update(&id, json!({"notes":note.read(cx).value()}))?;
            drop(library);
            let reopened = Library::open(dir.path())?;
            ensure!(reopened.get(&id).context("saved note")?.notes == formatted);
        }
        Ok(())
    })
}

#[test]
#[cfg_attr(windows, ignore = "requires an interactive Windows session with D3D11")]
fn hidden_html_table_paste() -> Result<()> {
    use crate::style::Language;
    use resona_library::{Entry, Library};
    use serde_json::{Value, json};
    run_hidden(|_, win, cx| {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../markdown/table-paste.json"))?;
        for case in cases {
            let lang = if case["lang"] == "ru" {
                Language::Ru
            } else {
                Language::En
            };
            let label = lang.t("Заметка", "Note");
            let source = case["source"].as_str().context("Markdown")?;
            let find = case["find"].as_str().context("target")?;
            let html = case["html"].as_str().context("HTML")?;
            let expected = case["expected"].as_str().context("beta.16 bytes")?;
            let note = win
                .replace_root(cx, |_, cx| {
                    TestEditor(cx.new(|cx| {
                        Editor::new(source.into(), label.into(), true, cx).markdown(lang)
                    }))
                })
                .read(cx)
                .0
                .clone();
            let focus = note.read(cx).focus.clone();
            focus.focus(win, cx);
            win.draw(cx).clear(cx);
            let start = note.read(cx).doc.text.find(find).context("target cell")?;
            let before = if let Some(offset) = case["offset"].as_u64() {
                Selection::collapsed(start + offset as usize)
            } else {
                Selection {
                    anchor: start,
                    head: start + find.len(),
                }
            };
            note.update(cx, |editor, cx| editor.select(before, win, cx));
            let paste = |html: &str, shortcut, win: &mut Window, cx: &mut App| -> Result<()> {
                let fallback = ClipboardItem::new_string("fallback only".into());
                note.update(cx, |editor, _| {
                    editor.paste_fixture = (Some(fallback), Some(html.to_owned()));
                });
                key(win, cx, shortcut)?;
                win.draw(cx).clear(cx);
                Ok(())
            };
            paste(html, "ctrl-v", win, cx)?;
            ensure!(
                note.read(cx).value() == expected,
                "{find}: expected {expected:?}; got {:?}",
                note.read(cx).value()
            );
            ensure!(note.read(cx).doc.cells.is_some() && focus.is_focused(win));
            key(win, cx, "ctrl-z")?;
            ensure!(note.read(cx).value() == source && note.read(cx).doc.selected == before);
            ensure!(note.read(cx).doc.cells.is_none());
            key(win, cx, "ctrl-y")?;
            ensure!(note.read(cx).value() == expected && note.read(cx).doc.cells.is_some());
            if let Some(repeat) = case["repeat"].as_str() {
                paste(repeat, "ctrl-v", win, cx)?;
                ensure!(
                    case["expectedRepeat"] == note.read(cx).value(),
                    "repeat/clip"
                );
                note.update(cx, |editor, cx| {
                    editor.paste(ClipboardItem::new_string("x|y".into()), win, cx)
                });
                ensure!(case["expectedPlain"] == note.read(cx).value(), "plain fill");
                key(win, cx, "delete")?;
                ensure!(
                    case["expectedDelete"] == note.read(cx).value(),
                    "clear cells"
                );
                key(win, cx, "ctrl-z")?;
                ensure!(case["expectedPlain"] == note.read(cx).value());
                key(win, cx, "ctrl-z")?;
                ensure!(case["expectedRepeat"] == note.read(cx).value());
                key(win, cx, "ctrl-z")?;
                ensure!(note.read(cx).value() == expected && note.read(cx).doc.cells.is_some());
            }
            let dir = tempfile::tempdir()?;
            let mut library = Library::open_writable(dir.path())?;
            let entry = Entry::new("note", label);
            let id = entry.id.clone();
            library.put(entry)?;
            library.update(&id, json!({"notes":note.read(cx).value()}))?;
            drop(library);
            let reopened = Library::open(dir.path())?;
            ensure!(reopened.get(&id).context("saved note")?.notes == expected);
            ensure!(!resona_platform::visible(win));
            key(win, cx, "ctrl-z")?;
            paste("<p>not a table</p>", "ctrl-v", win, cx)?;
            ensure!(note.read(cx).value().contains("fallback only"));
            key(win, cx, "ctrl-z")?;
            paste(html, "ctrl-shift-v", win, cx)?;
            ensure!(note.read(cx).value().contains("fallback only"));
        }
        Ok(())
    })
}

#[cfg(windows)]
struct Preview {
    text: String,
    height: Rc<std::cell::Cell<Pixels>>,
}

#[cfg(windows)]
impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let height = self.height.clone();
        crate::markdown::view(&self.text, crate::style::Palette::new(false))
            .font_family(crate::style::FONT)
            .on_children_prepainted(move |children, _, _| {
                if let Some(first) = children.first() {
                    height.set(first.size.height);
                }
            })
    }
}
