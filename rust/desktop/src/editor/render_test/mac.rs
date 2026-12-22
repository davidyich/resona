use super::*;
use crate::{Language, Profile, Resona, detail::Tab};
use resona_library::{Entry, Library};
use serde_json::json;
use std::time::Duration;

#[test]
fn keyboard_composition_undo_and_redo() -> Result<()> {
    run_hidden(|input, win, cx| {
        input.read(cx).focus.clone().focus(win, cx);
        win.draw(cx).clear(cx);
        input.update(cx, |editor, cx| editor.place_caret(2, win, cx));
        key(win, cx, "shift-right")?;
        ensure!(input.read(cx).doc.selected.range() == (2..6));
        input.update(cx, |editor, cx| {
            editor.replace_and_mark_text_in_range(None, "に🙂", Some(1..3), win, cx);
            ensure!(editor.marked_text_range(win, cx) == Some(1..4));
            ensure!(editor.doc.selected.range() == (5..9));
            editor.replace_text_in_range(None, "日", win, cx);
            ensure!(editor.marked_text_range(win, cx).is_none());
            Ok(())
        })?;
        ensure!(input.read(cx).value() == "Я日Z");
        key(win, cx, "cmd-z")?;
        ensure!(input.read(cx).value() == "Я🙂Z");
        ensure!(input.read(cx).doc.selected.range() == (2..6));
        key(win, cx, "cmd-shift-z")?;
        ensure!(input.read(cx).value() == "Я日Z");
        key(win, cx, "cmd-z")?;
        key(win, cx, "cmd-y")?;
        ensure!(input.read(cx).value() == "Я日Z");
        Ok(())
    })
}

#[test]
fn keyboard_blocks_and_reference_selection() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut library = Library::open_writable(temp.path())?;
    let mut note = Entry::new("note", "Roadmap");
    note.status = "ready".into();
    let link = format!("[@Roadmap](#resona-entry-{}) ", note.id);
    library.put(note)?;
    let mut dictation = Entry::new("dictation", "Roadmap dictation");
    dictation.status = "ready".into();
    library.put(dictation)?;
    let refs = References::new(&library, Language::En, None, None);
    run_hidden(|_, win, cx| {
        let value = "**First**\n\nSecond";
        let note = win
            .replace_root(cx, |_, cx| {
                TestEditor(cx.new(|cx| {
                    Editor::new(value.into(), "Note".into(), true, cx)
                        .markdown(Language::En)
                        .references(refs)
                }))
            })
            .read(cx)
            .0
            .clone();
        let focus = note.read(cx).focus.clone();
        focus.focus(win, cx);
        win.draw(cx).clear(cx);
        note.update(cx, |editor, cx| {
            editor.place_caret(editor.doc.text.len(), win, cx)
        });
        key(win, cx, "alt-up")?;
        ensure!(note.read(cx).value() == "Second\n\n**First**");
        key(win, cx, "cmd-z")?;
        ensure!(note.read(cx).value() == value);
        note.update(cx, |editor, cx| {
            editor.set_value(String::new(), cx);
            editor.replace_text_in_range(None, "/", win, cx);
        });
        for _ in 0..2 {
            win.draw(cx).clear(cx);
        }
        key(win, cx, "up")?;
        key(win, cx, "enter")?;
        ensure!(note.read(cx).value() == "|   |   |\n| - | - |\n|   |   |");
        key(win, cx, "cmd-z")?;
        ensure!(note.read(cx).value() == "/");
        note.update(cx, |editor, cx| {
            editor.set_value(String::new(), cx);
            editor.replace_text_in_range(None, "@", win, cx);
        });
        for _ in 0..2 {
            win.draw(cx).clear(cx);
        }
        let popup = note
            .read(cx)
            .reference_popup
            .as_ref()
            .context("missing @ popup")?;
        ensure!(popup.matches.len() == 1 && popup.field.focus_handle(cx).is_focused(win));
        let field = popup.field.clone();
        field.update(cx, |editor, cx| {
            editor.replace_text_in_range(None, "Absent", win, cx)
        });
        win.draw(cx).clear(cx);
        key(win, cx, "enter")?;
        ensure!(note.read(cx).reference_open() && note.read(cx).value() == "@");
        field.update(cx, |editor, cx| {
            editor.select_all_text(win, cx);
            editor.replace_text_in_range(None, "Road", win, cx);
        });
        win.draw(cx).clear(cx);
        key(win, cx, "enter")?;
        ensure!(note.read(cx).value() == link && focus.is_focused(win));
        key(win, cx, "cmd-z")?;
        for _ in 0..2 {
            win.draw(cx).clear(cx);
        }
        key(win, cx, "escape")?;
        ensure!(note.read(cx).value() == "@" && focus.is_focused(win));
        Ok(())
    })
}

#[test]
fn saved_note_reopens_and_conflict_retains_draft() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let load = || {
        Profile::load_with_args([
            format!("--user-data-dir={}", temp.path().display()),
            "--lang=ru".into(),
        ])
    };
    let mut profile = load()?;
    profile.initialize(
        json!({
            "onboarded": true, "modelsReviewed": true, "listen": false,
            "autoSync": false, "autoTranscribe": false, "cliEnabled": false,
        }),
        Language::Ru,
    )?;
    let mut item = Entry::new("note", "Синтетическая заметка");
    item.status = "ready".into();
    item.notes = "## План 🚀\n\n**Решение**".into();
    let id = item.id.clone();
    profile.library.put(item)?;
    drop(profile);

    let draft = "## План 🚀\n\n**Решение**\n\n日本語";
    let conflict = "## Внешнее изменение";
    let staged = format!("{draft}\n\nТекст в редакторе");
    let mut cx = gpui::TestAppContext::single();
    cx.update(init);
    let profile = load()?;
    let window = cx.open_window(size(px(560.), px(410.)), |win, cx| {
        Resona::new(profile, win, cx)
    });
    cx.update(|cx| {
        window.update(cx, |app, win, cx| {
            app.current = Some(id.clone());
            app.tab = Tab::Note;
            app.edit_note(win, cx);
        })
    })?;
    let field = cx.read(|cx| {
        window
            .entity(cx)?
            .read(cx)
            .editing
            .clone()
            .context("missing note editor")
    })?;
    let win: gpui::AnyWindowHandle = window.into();
    let append = |value, cx: &mut gpui::TestAppContext| {
        cx.update(|cx| {
            win.update(cx, |_, win, cx| {
                field.update(cx, |editor, cx| {
                    editor.place_caret(editor.doc.text.len(), win, cx);
                    editor.replace_text_in_range(None, value, win, cx);
                });
            })
        })
    };
    append("\n\n日本語", &mut cx)?;
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(450));
    cx.run_until_parked();
    let reopened = resona_library::Library::open(temp.path().join("vault"))?;
    let saved = &reopened.get(&id).context("saved note absent")?.notes;
    ensure!(saved == draft, "unexpected saved Markdown: {saved:?}");
    append("\n\nТекст в редакторе", &mut cx)?;
    cx.update(|cx| {
        window.update(cx, |app, _, _| {
            app.profile.library.update(&id, json!({"notes":conflict}))
        })
    })??;
    cx.update(|cx| {
        win.update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            key(win, cx, "cmd-enter")
        })?
    })?;
    cx.read(|cx| -> Result<()> {
        let entity = window.entity(cx)?;
        let app = entity.read(cx);
        ensure!(app.editing.as_ref() == Some(&field) && app.error.is_some());
        ensure!(field.read(cx).value() == staged);
        ensure!(app.profile.library.get(&id).context("note lost")?.notes == conflict);
        Ok(())
    })?;
    cx.update(|cx| win.update(cx, |_, win, _| win.remove_window()))?;
    cx.quit();
    drop(cx);
    let reopened = load()?;
    ensure!(
        reopened
            .library
            .get(&id)
            .context("external note absent")?
            .notes
            == conflict
    );
    Ok(())
}

#[test]
fn compact_checklist_and_numbered_items_keep_every_character() -> Result<()> {
    run_hidden(|_, win, cx| {
        let field = win
            .replace_root(cx, |_, cx| {
                TestEditor(cx.new(|cx| {
                    Editor::new("- [ ] ".into(), "".into(), true, cx)
                        .markdown(Language::Ru)
                        .compact_markdown()
                }))
            })
            .read(cx)
            .0
            .clone();
        field.read(cx).focus.clone().focus(win, cx);
        win.draw(cx).clear(cx);
        let mut visible = String::new();
        for row in 0..4 {
            if row > 0 {
                key(win, cx, "enter")?;
                visible.push('\n');
            }
            for ch in "задача ё🙂".chars() {
                field.update(cx, |editor, cx| {
                    editor.replace_text_in_range(None, &ch.to_string(), win, cx)
                });
                win.draw(cx).clear(cx);
                visible.push(ch);
                ensure!(
                    field.read(cx).task_focus.len() == row + 1,
                    "checkboxes missing on input frame {row}"
                );
                let doc = &field.read(cx).doc;
                ensure!(
                    doc.text == visible && doc.selected.head == visible.len(),
                    "row {row}: {:?} at {:?}",
                    doc.value(),
                    doc.selected
                );
            }
        }
        ensure!(field.read(cx).value() == ["- [ ] задача ё🙂"; 4].join("\n"));
        field.update(cx, |editor, cx| {
            editor.set_value("1. Один".into(), cx);
            editor.place_caret(editor.doc.text.len(), win, cx);
        });
        win.draw(cx).clear(cx);
        for (key_name, word) in [("enter", "Два"), ("shift-enter", "Три")] {
            key(win, cx, key_name)?;
            field.update(cx, |editor, cx| {
                editor.replace_text_in_range(None, word, win, cx)
            });
            win.draw(cx).clear(cx);
        }
        ensure!(
            field.read(cx).value() == "1. Один\n2. Два\n3. Три",
            "{}",
            field.read(cx).value()
        );
        key(win, cx, "shift-left")?;
        key(win, cx, "cmd-b")?;
        ensure!(
            field.read(cx).value().ends_with("Тр**и**"),
            "{}",
            field.read(cx).value()
        );
        Ok(())
    })
}
