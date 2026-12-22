use super::*;
use crate::style::Language;

#[test]
#[ignore = "requires an interactive Windows session with D3D11"]
fn hidden_markdown_tasks() -> Result<()> {
    run_hidden(|_, win, cx| {
        let source = "- [ ] Read **this**\n- [x] Next";
        let note = win
            .replace_root(cx, |_, cx| {
                TestEditor(cx.new(|cx| {
                    Editor::new(source.into(), "Note".into(), true, cx).markdown(Language::En)
                }))
            })
            .read(cx)
            .0
            .clone();
        let focus = note.read(cx).focus.clone();
        focus.focus(win, cx);
        paint(win, cx);

        let (first, bounds) = {
            let editor = note.read(cx);
            let layout = editor.layout.as_ref().context("missing task layout")?;
            let rows = layout
                .task_controls(layout.viewport_bounds())
                .collect::<Vec<_>>();
            ensure!(rows.len() == 2 && !rows[0].0.checked && rows[1].0.checked);
            ensure!(rows[0].1.right() <= layout.caret(0).left());
            (rows[0].0.id, rows[0].1)
        };
        let selected = Selection { anchor: 4, head: 1 };
        note.update(cx, |editor, cx| editor.select(selected, win, cx));
        paint(win, cx);
        pointer(win, cx, bounds.center());
        paint(win, cx);
        ensure!(note.read(cx).value() == "- [x] Read **this**\n- [x] Next");
        ensure!(note.read(cx).doc.selected == selected);

        key(win, cx, "ctrl-z")?;
        paint(win, cx);
        ensure!(note.read(cx).value() == source);
        ensure!(note.read(cx).doc.selected == selected);
        key(win, cx, "ctrl-y")?;
        paint(win, cx);
        ensure!(note.read(cx).value().starts_with("- [x] "));

        win.focus_next(cx);
        paint(win, cx);
        ensure!(note.read(cx).task_focus[&first].is_focused(win));
        for (name, checked) in [("space", false), ("enter", true)] {
            let keystroke = Keystroke::parse(name)?;
            win.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            win.dispatch_event(PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
            paint(win, cx);
            ensure!(
                note.read(cx)
                    .doc
                    .source
                    .as_ref()
                    .unwrap()
                    .task_checked(first)
                    == Some(checked)
            );
            ensure!(note.read(cx).task_focus[&first].is_focused(win));
        }
        key(win, cx, "escape")?;
        ensure!(focus.is_focused(win));

        note.update(cx, |editor, cx| {
            editor.place_caret("Read this".len(), win, cx)
        });
        key(win, cx, "ctrl-space")?;
        key(win, cx, "enter")?;
        ensure!(note.read(cx).value() == "- [ ] Read **this**\n- [ ] \n- [x] Next");
        key(win, cx, "enter")?;
        ensure!(note.read(cx).value() == "- [ ] Read **this**\n\n- [x] Next");
        key(win, cx, "ctrl-z")?;
        ensure!(note.read(cx).value() == "- [ ] Read **this**\n- [ ] \n- [x] Next");
        Ok(())
    })
}
