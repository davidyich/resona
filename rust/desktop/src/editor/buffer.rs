use super::recording::{self, Mark, Marks};
use crate::markdown::{CellSelection, Patch, Source, TablePaste};
use std::{cell::OnceCell, collections::HashSet, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn range(self) -> Range<usize> {
        self.head.min(self.anchor)..self.head.max(self.anchor)
    }

    pub fn collapsed(index: usize) -> Self {
        Self {
            anchor: index,
            head: index,
        }
    }
}

struct Edit {
    start: usize,
    removed: String,
    inserted: String,
    before: Selection,
    after: Selection,
    cells_before: Option<CellSelection>,
    cells_after: Option<CellSelection>,
    live_before: Marks,
    live_after: Marks,
}

// All offsets internal to the editor are UTF-8 bytes. Only the OS input
// service uses UTF-16 offsets. Never slice in the middle of a surrogate pair.
pub(super) fn from_utf16(text: &str, range: Range<usize>) -> Range<usize> {
    fn byte(text: &str, units: usize) -> usize {
        let mut count = 0;
        for (i, ch) in text.char_indices() {
            if count >= units {
                return i;
            }
            count += ch.len_utf16();
        }
        text.len()
    }
    let start = byte(text, range.start);
    start..byte(text, range.end).max(start)
}

#[derive(Default)]
pub(super) struct Buffer {
    pub text: String,
    pub source: Option<Source>,
    original_tables: HashSet<String>,
    formatted: OnceCell<Option<String>>,
    pub selected: Selection,
    pub cells: Option<CellSelection>,
    pub marked: Option<Range<usize>>,
    composition_target: Option<Range<usize>>,
    pub(super) typing_mark: Option<(usize, &'static str)>,
    pub live: Marks,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl Buffer {
    pub fn new(text: String, cursor_at_end: bool) -> Self {
        Self {
            selected: Selection::collapsed(if cursor_at_end { text.len() } else { 0 }),
            text,
            ..Self::default()
        }
    }

    pub fn utf16(&self, range: Range<usize>) -> Range<usize> {
        let start = self.text[..range.start].encode_utf16().count();
        start..start + self.text[range].encode_utf16().count()
    }

    pub fn markdown(&mut self) {
        let (source, text) = Source::parse(std::mem::take(&mut self.text));
        self.original_tables = source.original_tables();
        self.formatted.take();
        self.selected = Selection::collapsed(source.visible(self.selected.head));
        self.text = text;
        self.source = Some(source);
    }

    pub fn value(&self) -> &str {
        self.source.as_ref().map_or(&self.text, |md| &md.raw)
    }

    // Keep byte offsets for IME, undo and the caret relative to the editable
    // source. Padding is only part of the serialized note.
    pub fn serialized(&self) -> &str {
        let Some(md) = &self.source else {
            return &self.text;
        };
        self.formatted
            .get_or_init(|| md.format_edited_tables(&self.original_tables))
            .as_deref()
            .unwrap_or(&md.raw)
    }

    fn apply(&mut self, bytes: Range<usize>, inserted: &str) {
        if let Some(mut md) = self.source.take() {
            self.formatted.take();
            md.raw.replace_range(bytes, inserted);
            let (source, text) = Source::parse(md.raw);
            self.text = text;
            self.source = Some(source);
        } else {
            self.text.replace_range(bytes, inserted);
        }
    }

    pub fn patch(&mut self, patch: Patch, caret: Option<usize>) {
        self.apply_patch(patch, caret, None);
    }

    pub fn apply_patch(&mut self, patch: Patch, caret: Option<usize>, mark: Option<Mark>) {
        let start = patch.bytes.start;
        let before = self.selected;
        let removed = self.value()[patch.bytes.clone()].to_owned();
        let live_before = self.live.clone();
        self.live = recording::shifted(
            &self.live,
            patch.bytes.clone(),
            &patch.inserted,
            mark,
            false,
        );
        self.apply(patch.bytes, &patch.inserted);
        if let Some(pos) = caret {
            self.selected =
                Selection::collapsed(self.source.as_ref().map_or(pos, |s| s.visible(pos)));
        } else {
            // Toggling formatting normally keeps the visible text identical.
            self.selected.anchor = self
                .text
                .floor_char_boundary(before.anchor.min(self.text.len()));
            self.selected.head = self
                .text
                .floor_char_boundary(before.head.min(self.text.len()));
        }
        self.marked = None;
        self.typing_mark = None;
        self.undo.push(Edit {
            start,
            before,
            removed,
            after: self.selected,
            cells_before: self.cells.take(),
            cells_after: None,
            live_before,
            live_after: self.live.clone(),
            inserted: patch.inserted,
        });
        self.redo.clear();
    }

    pub fn paste_table(&mut self, input: TablePaste<'_>) -> bool {
        let Some(md) = self.source.as_ref() else {
            return false;
        };
        let Some((patch, rect)) = md.paste_table(self.selected.range(), self.cells, input) else {
            return false;
        };
        let start = patch.bytes.start;
        self.patch(patch, Some(start));
        if let Some(last) = self
            .source
            .as_ref()
            .and_then(|md| md.cell_ranges(rect).last())
        {
            // ProseMirror puts the active end in the bottom-right cell.
            self.selected = Selection::collapsed(last.start);
            self.cells = Some(rect);
            if let Some(edit) = self.undo.last_mut() {
                edit.after = self.selected;
                edit.cells_after = self.cells;
            }
        }
        true
    }

    pub fn toggle_mark(&mut self, token: &'static str) -> bool {
        let Some(md) = &self.source else { return false };
        let selection = self.selected.range();
        if let Some(patch) = md.format(selection.clone(), token) {
            self.patch(patch, None);
            return true;
        }
        // Keep the command outside the document until there is text to
        // format. Saving an empty field must never persist empty delimiters.
        if selection.is_empty() {
            let mark = (selection.start, token);
            self.typing_mark = (self.typing_mark != Some(mark)).then_some(mark);
        }
        false
    }

    pub fn replace(
        &mut self,
        range: Option<Range<usize>>,
        inserted: &str,
        composing: bool,
        relative_utf16: Option<Range<usize>>,
    ) {
        let mut target = range
            .map(|r| from_utf16(&self.text, r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.range());
        let pending = self.typing_mark.take();
        // A candidate can itself introduce invisible Markdown (e.g. a
        // checkbox or a closing delimiter). Replacing its projected range
        // would leave those bytes behind and corrupt the undo range.
        if self.marked.as_ref() == Some(&target)
            && let Some(original) = self.composition_target.take()
            && self.history(false)
        {
            target = original;
        }
        self.composition_target = composing.then(|| target.clone());
        if composing {
            self.typing_mark = pending;
        }
        let patch = self.source.as_ref().map(|s| {
            if let Some((pos, token)) = pending
                && !composing
                && target == (pos..pos)
                && let Some(patch) = s.type_with_mark(pos, inserted, token)
            {
                return patch;
            }
            s.replace(target.clone(), inserted)
        });
        let (bytes, inserted) = patch.as_ref().map_or_else(
            || (target.clone(), inserted),
            |p| (p.bytes.clone(), p.inserted.as_str()),
        );
        let start = bytes.start;
        let removed = self.value()[bytes.clone()].to_owned();
        let live_before = self.live.clone();
        self.live = recording::shifted(&self.live, bytes.clone(), inserted, None, true);
        self.apply(bytes, inserted);
        let visible = |at| self.source.as_ref().map_or(at, |s| s.visible(at));
        let visible_start = visible(start);
        let end = visible(start + inserted.len());
        // The IME selects visible UTF-16 units. Markdown can contain extra
        // bytes for escapes or CRLFs inside that same selection.
        let after = relative_utf16
            .map(|r| from_utf16(&self.text[visible_start..end], r))
            .map(|r| Selection {
                anchor: visible_start + r.start,
                head: visible_start + r.end,
            })
            .unwrap_or_else(|| Selection::collapsed(end));
        self.undo.push(Edit {
            start,
            removed,
            inserted: inserted.to_owned(),
            before: self.selected,
            after,
            cells_before: self.cells.take(),
            cells_after: None,
            live_before,
            live_after: self.live.clone(),
        });
        self.redo.clear();
        self.selected = after;
        self.marked = (composing && !inserted.is_empty()).then_some(visible_start..end);
        if self.marked.is_none()
            && self
                .undo
                .last()
                .is_some_and(|e| e.removed == e.inserted && e.live_before == e.live_after)
        {
            self.undo.pop();
        }
    }

    pub fn history_keeps_task_layout(&self, redo: bool) -> bool {
        let edits = if redo { &self.redo } else { &self.undo };
        let Some(edit) = edits.last() else {
            return false;
        };
        matches!(
            (edit.removed.as_str(), edit.inserted.as_str()),
            (" ", "x") | ("x" | "X", " ")
        ) && self
            .source
            .as_ref()
            .and_then(|md| md.task_checked(edit.start))
            .is_some()
    }

    pub fn history(&mut self, redo: bool) -> bool {
        let Some(edit) = (if redo { &mut self.redo } else { &mut self.undo }).pop() else {
            return false;
        };
        self.marked = None;
        self.typing_mark = None;
        if redo {
            self.apply(edit.start..edit.start + edit.removed.len(), &edit.inserted);
            self.selected = edit.after;
            self.cells = edit.cells_after;
            self.live = edit.live_after.clone();
            self.undo.push(edit);
        } else {
            self.apply(edit.start..edit.start + edit.inserted.len(), &edit.removed);
            self.selected = edit.before;
            self.cells = edit.cells_before;
            self.live = edit.live_before.clone();
            self.redo.push(edit);
        }
        true
    }

    pub fn step(&self, forward: bool, word: bool) -> usize {
        let pos = self.selected.head;
        if forward {
            let right = &self.text[pos..];
            let width = if word {
                right
                    .unicode_word_indices()
                    .next()
                    .map(|(i, s)| i + s.len())
            } else {
                right.graphemes(true).next().map(str::len)
            };
            pos + width.unwrap_or(right.len())
        } else if word {
            self.text[..pos]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(start, _)| start)
        } else {
            self.text[..pos]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(start, _)| start)
        }
    }

    pub fn word_at(&self, offset: usize) -> Range<usize> {
        self.text
            .split_word_bound_indices()
            .find(|(i, s)| i + s.len() > offset)
            .map_or(offset..offset, |(i, s)| i..i + s.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_sizes_survive_reopen_and_structural_edits() {
        use crate::markdown::Command;
        let text =
            "Before\r\n\r\n| Fruit | Count |\r\n| :--- | ---: |\r\n| яблоко | 2 |\r\n\r\nAfter";
        let mut doc = Buffer::new(text.into(), false);
        doc.markdown();
        let visible = doc.text.clone();
        let patch = doc
            .source
            .as_ref()
            .unwrap()
            .resize_columns(0, &[184, 96])
            .unwrap();
        doc.patch(patch, None);
        assert_eq!(doc.text, visible);
        let saved = doc.serialized().to_owned();
        assert!(saved.contains("<!-- resona-columns: 184,96 -->\r\n| Fruit"));
        assert!(doc.history(false));
        assert_eq!(doc.serialized(), text);
        assert!(doc.history(true));
        assert_eq!(doc.serialized(), saved);
        let mut doc = Buffer::new(saved, false);
        doc.markdown();
        for (command, expected) in [
            (Command::AddColumn, &[184, 184, 96][..]),
            (Command::DeleteColumn, &[184, 96][..]),
        ] {
            let pos = if command == Command::DeleteColumn {
                doc.text.find("|  |").unwrap() + 2
            } else {
                doc.text.find("яблоко").unwrap()
            };
            let (patch, caret) = doc
                .source
                .as_ref()
                .unwrap()
                .command(pos..pos, command)
                .unwrap();
            doc.patch(patch, caret);
            assert_eq!(
                doc.source.as_ref().unwrap().grids().next().unwrap().widths,
                expected
            );
        }
        let pos = doc.text.find("яблоко").unwrap();
        let (patch, caret) = doc.source.as_ref().unwrap().move_block(pos, true).unwrap();
        doc.patch(patch, Some(caret));
        assert!(
            doc.serialized()
                .contains("After\r\n\r\n<!-- resona-columns: 184,96 -->")
        );
        let pos = doc.text.find("яблоко").unwrap();
        let (patch, caret) = doc
            .source
            .as_ref()
            .unwrap()
            .command(pos..pos, Command::DeleteTable)
            .unwrap();
        doc.patch(patch, caret);
        assert!(!doc.serialized().contains("resona-columns"));
    }

    #[test]
    fn recording_ranges_track_utf16_composition_and_undo() {
        use serde_json::json;
        let mut doc = Buffer::new("🌱 @Роза @Lily".into(), false);
        let mentions = json!([{"from":3,"to":8,"href":"#resona-object-rose"},
            {"from":9,"to":14,"href":"#resona-entry-lily"}]);
        let spans = |doc: &Buffer| {
            doc.live
                .as_deref()
                .unwrap()
                .iter()
                .map(|m| {
                    (
                        doc.utf16(m.range.clone()),
                        doc.text[m.range.clone()].to_owned(),
                    )
                })
                .collect::<Vec<_>>()
        };
        doc.live = Some(recording::reference_marks(&doc.text, &mentions).into());
        let before = spans(&doc);
        assert_eq!(before, [(3..8, "@Роза".into()), (9..14, "@Lily".into())]);
        doc.replace(Some(5..5), "a", true, None);
        doc.replace(None, "🌷", false, None);
        assert_eq!(
            spans(&doc),
            [(3..10, "@Р🌷оза".into()), (11..16, "@Lily".into())]
        );
        assert!(doc.history(false));
        assert_eq!(spans(&doc), before);
        assert!(doc.history(true));
        doc.replace(Some(5..7), "\n", false, None);
        assert_eq!(
            spans(&doc),
            [
                (3..5, "@Р".into()),
                (6..9, "оза".into()),
                (10..15, "@Lily".into())
            ]
        );
        doc.replace(Some(3..10), "", false, None);
        assert_eq!(spans(&doc), [(3..8, "@Lily".into())]);
        for invalid in [
            json!([{"from":1,"to":2,"href":"#resona-entry-half-surrogate"}]),
            json!([{"from":3,"to":7,"href":"https://example.invalid"}]),
            json!([{"from":3,"to":8,"href":"#resona-object-rose"},{"from":6,"to":7,"href":"#resona-object-rose"}]),
            json!([{"from":0,"to":80,"href":"#resona-object-rose"}]),
        ] {
            assert!(recording::reference_marks(&doc.text, &invalid).is_empty());
        }
    }

    #[test]
    fn reference_in_table_keeps_gfm_and_offsets_across_save() {
        let mut doc = Buffer::new("|A|B|\n|-|-|\n|@|Keep|".into(), false);
        doc.markdown();
        let at = doc.text.find('@').unwrap();
        let md = doc.source.as_ref().unwrap();
        assert!(md.cell(at).is_some());
        let patch = md.insert_reference(at..at + 1, "Pipe|[A]", "#resona-object-project");
        let caret = patch.bytes.start + patch.inserted.len();
        doc.patch(patch, Some(caret));
        assert!(
            doc.serialized()
                .contains(r"[@Pipe\|\[A\]](#resona-object-project)")
        );
        let saved = doc.serialized().to_owned();
        let mut read = Buffer::new(saved.clone(), false);
        read.markdown();
        let (range, href) = read
            .source
            .as_ref()
            .unwrap()
            .reference_links()
            .next()
            .unwrap();
        assert_eq!(href, "#resona-object-project");
        assert_eq!(&read.text[range], "@Pipe|[A]");
        assert!(read.text.contains("Keep"));
        assert!(doc.history(false));
        assert_eq!(doc.serialized(), "|A|B|\n|-|-|\n|@|Keep|");
        assert!(doc.history(true));
        assert_eq!(doc.serialized(), saved);
    }

    #[test]
    fn markdown_roundtrip_matches_beta16_and_survives_reopen() -> anyhow::Result<()> {
        use resona_library::{Entry, Library};
        use serde_json::{Value, json};
        let cases: Vec<Value> = serde_json::from_str(include_str!("../markdown/reference.json"))?;
        let dir = tempfile::tempdir()?;
        for case in cases {
            let source = case["source"].as_str().unwrap();
            let expected = case["expected"].as_str().unwrap();
            let find = case["find"].as_str().unwrap();
            let mut doc = Buffer::new(source.to_owned(), false);
            doc.markdown();
            assert_eq!(doc.value(), source);
            let pos = doc.text.find(find).unwrap();
            doc.selected = Selection::collapsed(pos);
            if let Some(paste) = case["paste"].as_str() {
                doc.selected.head = pos + find.len();
                doc.replace(None, paste, false, None);
            } else if let Some(prefix) = case["prefix"].as_str() {
                doc.replace(None, prefix, false, None);
            } else {
                doc.selected.head = pos + find.len();
                let marker = match case["format"].as_str().unwrap() {
                    "bold" => "**",
                    "italic" => "*",
                    "code" => "`",
                    _ => unreachable!(),
                };
                let edit = doc
                    .source
                    .as_ref()
                    .unwrap()
                    .format(doc.selected.range(), marker)
                    .unwrap();
                doc.patch(edit, None);
            }
            if let Some(paste) = case["paste"].as_str() {
                let text = paste.replace("\r\n", " ").replace('\n', " ");
                let end = pos + text.len();
                assert_eq!(doc.selected, Selection::collapsed(end));
                assert_eq!(&doc.text[pos..end], text);
            }
            assert_eq!(decoded(doc.value()), decoded(expected));
            assert_eq!(doc.serialized(), expected);
            assert!(doc.history(false));
            assert_eq!(doc.serialized(), source);
            assert!(doc.history(true));
            assert_eq!(doc.serialized(), expected);
            let mut library = Library::open_writable(dir.path())?;
            let entry = Entry::new("note", "Markdown fixture");
            let id = entry.id.clone();
            library.put(entry)?;
            library.update(&id, json!({"notes":doc.serialized()}))?;
            drop(library);
            let reopened = Library::open(dir.path())?;
            assert_eq!(reopened.get(&id).unwrap().notes, expected);
        }
        Ok(())
    }

    fn decoded(text: &str) -> Vec<pulldown_cmark::Event<'_>> {
        use pulldown_cmark::{Options, Parser};
        Parser::new_ext(text, Options::ENABLE_TABLES).collect()
    }

    #[test]
    fn formatted_selection_undo_block_move_and_table_navigation() {
        let source = "## Original\n\n**Marked** and [@Fixture target](#resona-entry-TARGET).\n\n| Fruit | Count |\n| --- | ---: |\n| apple | 1 |\n\nLast.";
        let mut doc = Buffer::new(source.to_owned(), false);
        doc.markdown();
        assert!(
            doc.text
                .starts_with("Original\n\nMarked and @Fixture target.")
        );
        let md = doc.source.as_ref().unwrap();
        let cell = md
            .next_cell(doc.text.find("apple").unwrap(), false)
            .unwrap();
        assert_eq!(&doc.text[cell], "1");
        let (patch, caret) = md
            .move_block(doc.text.find("Last.").unwrap(), false)
            .unwrap();
        doc.patch(patch, Some(caret));
        assert!(doc.value().contains("Last.\n\n| Fruit | Count |"));
        assert_eq!(&doc.text[doc.selected.head..][..5], "Last.");
        assert!(doc.history(false));
        assert_eq!(doc.value(), source);
        let start = doc.text.find("Marked").unwrap();
        doc.selected = Selection {
            anchor: start,
            head: start + 6,
        };
        doc.replace(None, "Замена", false, None);
        assert_eq!(doc.value(), source.replace("Marked", "Замена"));
        assert!(doc.history(false));
        doc.replace(None, "", false, None);
        assert_eq!(doc.value(), source.replace("**Marked**", ""));
    }

    #[test]
    fn structured_paste_rejects_bad_grids_and_leaves_links_inert() {
        let source = "| Kind | Count |\n| --- | --- |\n| replace | 4 |\n\nOutside.";
        let mut doc = Buffer::new(source.to_owned(), false);
        doc.markdown();
        doc.selected = Selection::collapsed(doc.text.find("replace").unwrap());
        for html in [
            "<p>text</p>",
            "<table><tr><td rowspan='999999999'>a</td></tr></table>",
            "<table><tr><td><table><tr><td>b</td></tr></table></td></tr></table>",
            "<table><tr><td>a</td></tr></table><table><tr><td>b</td></tr></table>",
        ] {
            assert!(!doc.paste_table(TablePaste::Html(html)));
            assert_eq!(doc.serialized(), source);
            assert!(!doc.history(false));
        }
        let html = r#"<table><tr><td><a href="javascript:alert(1)">safe</a><script>hidden</script></td><td><a href="https://user@example.test/">4</a></td></tr></table>"#;
        assert!(doc.paste_table(TablePaste::Html(html)));
        assert!(doc.text.contains("safe"));
        assert!(!doc.value().contains("hidden"));
        assert!(!doc.value().contains("javascript:"));
        assert!(!doc.value().contains("user@"));
        assert!(doc.history(false));
        doc.selected = Selection::collapsed(doc.text.find("Outside").unwrap());
        assert!(!doc.paste_table(TablePaste::Html(html)));
        assert_eq!(doc.serialized(), source);
    }

    #[test]
    fn escaped_table_text_keeps_visible_offsets_and_literal_code() {
        let source = "| A | B |\r\n| --- | --- |\r\n|  | `a\\|b` |\r\n\r\nAfter";
        let mut doc = Buffer::new(source.to_owned(), false);
        doc.markdown();
        let start = doc.text.find("|  |").unwrap() + 2;
        doc.selected = Selection::collapsed(start);
        doc.replace(None, "|🙂", true, Some(1..3));
        assert_eq!(&doc.text[doc.selected.range()], "🙂");
        doc.replace(None, "|🙂\\file", false, None);
        assert_eq!(&doc.text[start..doc.selected.head], "|🙂\\file");
        let code = doc
            .source
            .as_ref()
            .unwrap()
            .next_cell(doc.selected.head, false)
            .unwrap();
        assert_eq!(&doc.text[code.clone()], "a|b");
        doc.selected = Selection {
            anchor: code.start,
            head: code.end,
        };
        doc.replace(None, "π\\x|b\r\nZ", false, None);
        assert!(doc.value().contains("`π\\x\\|b Z`"));
        assert!(doc.text.contains("π\\x|b Z"));
        doc.selected = Selection {
            anchor: start,
            head: start + 1,
        };
        doc.replace(None, "", false, None);
        assert!(doc.value().contains("| 🙂\\\\file |"));
        assert!(doc.history(false) && doc.history(false) && doc.history(false));
        assert_eq!(doc.value(), source);
        doc.selected = Selection::collapsed(doc.text.len());
        doc.replace(None, " |\nNext", false, None);
        assert!(doc.value().ends_with("After |\r\nNext"));
    }

    #[test]
    fn table_save_preserves_unparsed_cells_and_source_offsets() {
        let value = "|X|Y|\n|-|-|\n|a|b|keep me|\n\n|A|B|\n|-|-:|\n|apple|🍏|";
        let mut doc = Buffer::new(value.into(), false);
        doc.markdown();
        doc.selected = Selection::collapsed(doc.text.find("a|b").unwrap());
        doc.replace(None, "edit ", false, None);
        let first = value.replace("a|b", "edit a|b");
        assert_eq!(doc.serialized(), first);
        let after = doc.text.find("apple").unwrap() + 5;
        doc.selected = Selection::collapsed(after);
        doc.replace(None, " juice", false, None);
        assert!(doc.serialized().ends_with("| apple juice | 🍏 |"));
        doc.replace(None, "!", false, None);
        assert!(doc.serialized().ends_with("| apple juice! | 🍏 |"));
        assert!(doc.serialized().contains("edit a|b|keep me"));
        assert_eq!(doc.selected, Selection::collapsed(after + 7));
        assert!(doc.history(false) && doc.history(false));
        assert_eq!(doc.serialized(), first);
        assert!(doc.history(false));
        assert_eq!(doc.serialized(), value);
    }

    #[test]
    fn table_commands_preserve_alignment_and_content_across_undo() {
        use crate::markdown::Command::*;
        let value = "\u{feff}Title\r\n\r\n| Item | Total |\r\n| :--- | ---: |\r\n| café | **1** |\r\n\r\nLast";
        let mut doc = Buffer::new(value.to_owned(), false);
        doc.markdown();
        doc.selected = Selection::collapsed(doc.text.find("café").unwrap());
        for action in [AddRow, AddColumn] {
            let (edit, caret) = doc
                .source
                .as_ref()
                .unwrap()
                .command(doc.selected.range(), action)
                .unwrap();
            doc.patch(edit, caret);
        }
        assert!(doc.value().starts_with("\u{feff}Title\r\n\r\n"));
        assert!(
            doc.value()
                .contains("| :--- | --- | ---: |\r\n| café |  | **1** |\r\n|  |  |  |")
        );
        assert!(doc.value().ends_with("\r\n\r\nLast"));
        let before = doc.value().to_owned();
        for action in [DeleteRow, DeleteColumn, DeleteTable] {
            let (edit, caret) = doc
                .source
                .as_ref()
                .unwrap()
                .command(doc.selected.range(), action)
                .unwrap();
            doc.patch(edit, caret);
            assert!(!doc.value().contains("café"));
            assert!(doc.history(false));
            assert_eq!(doc.value(), before);
        }
        assert!(doc.history(false) && doc.history(false));
        assert_eq!(doc.value(), value);
    }

    #[test]
    fn block_commands_roundtrip_and_keep_formatted_text() {
        use crate::markdown::Command::*;
        let source = "First\n\nLast.";
        let mut doc = Buffer::new(source.to_owned(), false);
        doc.markdown();
        doc.selected = Selection {
            anchor: 7,
            head: 12,
        };
        for (command, expected) in [
            (
                Adjacent {
                    above: true,
                    template: "> ",
                },
                "First\n\n> \n\nLast.",
            ),
            (
                Adjacent {
                    above: false,
                    template: "> ",
                },
                "First\n\nLast.\n\n> ",
            ),
            (Duplicate, "First\n\nLast.\n\nLast."),
            (Delete, "First"),
            (Heading(1), "First\n\n# Last."),
        ] {
            let (edit, caret) = doc
                .source
                .as_ref()
                .unwrap()
                .command(doc.selected.range(), command)
                .unwrap();
            doc.patch(edit, caret);
            assert_eq!(doc.value(), expected);
            assert!(doc.history(false));
            assert_eq!(doc.value(), source);
        }
        for command in [Heading(1), Mark("**"), Mark("*"), Mark("`")] {
            let (edit, caret) = doc
                .source
                .as_ref()
                .unwrap()
                .command(doc.selected.range(), command)
                .unwrap();
            doc.patch(edit, caret);
            assert_eq!(doc.text, source);
        }
        assert_eq!(doc.value(), "First\n\n# ***`Last.`***");
    }

    #[test]
    fn composition_replaces_emoji_and_undo_restores_reversed_selection() {
        let mut doc = Buffer::new("Я🙂Z".into(), true);
        doc.selected = Selection { anchor: 6, head: 2 };
        doc.replace(Some(1..3), "é🙂", true, Some(1..3));
        assert_eq!(doc.text, "Яé🙂Z");
        assert_eq!(doc.utf16(doc.selected.range()), 2..4);
        doc.replace(None, "に", true, Some(1..1));
        doc.replace(None, "日", false, None);
        assert_eq!(doc.text, "Я日Z");
        assert!(doc.history(false));
        assert_eq!(doc.text, "Я🙂Z");
        assert_eq!(doc.selected, Selection { anchor: 6, head: 2 });
        assert!(!doc.history(false));
        assert!(doc.history(true));
        assert_eq!(doc.text, "Я日Z");
        assert_eq!(doc.selected, Selection::collapsed(5));
    }

    #[test]
    fn paragraph_after_inline_formatting_preserves_both_blocks() {
        for last in [
            "**Решение**",
            "*Решение*",
            "~~Решение~~",
            "**_Решение_**",
            "[Решение](https://example.test)",
            "`Решение`",
        ] {
            let original = format!("\u{feff}## План 🚀\r\n\r\n{last}");
            let mut doc = Buffer::new(original.clone(), false);
            doc.markdown();
            let at = doc.text.len();
            doc.selected = Selection::collapsed(at);
            let inserted = "\n\n日本語 **важно**\n\n- [ ] Следом";
            let expected = format!("{original}{}", inserted.replace('\n', "\r\n"));
            doc.replace(None, inserted, false, None);
            assert_eq!(doc.value(), expected);
            assert_eq!(doc.text, "План 🚀\n\nРешение\n\n日本語 важно\n\nСледом");
            assert!(doc.history(false));
            assert_eq!(doc.value(), original);
            assert!(doc.history(true));
            assert_eq!(doc.value(), expected);
        }

        let mut doc = Buffer::new("One **two** three".into(), false);
        doc.markdown();
        doc.selected = Selection::collapsed("One t".len());
        doc.replace(None, "ä", false, None);
        assert_eq!(doc.value(), "One **täwo** three");
        doc.selected = Selection::collapsed(doc.text.len());
        doc.replace(None, "\n\n## Four", false, None);
        assert_eq!(doc.value(), "One **täwo** three\n\n## Four");
    }

    #[test]
    fn offset_conversion_clamps_and_backspace_keeps_graphemes_whole() {
        assert_eq!(from_utf16("X🙂!", 2..usize::MAX), 5..6);
        let mut doc = Buffer::new("яе\u{301}👩‍💻".into(), true);
        doc.selected.anchor = doc.step(false, false);
        doc.replace(None, "", false, None);
        assert_eq!(doc.text, "яе\u{301}");
        assert_eq!(doc.step(false, false), 2);
    }
    #[test]
    fn task_toggle_is_a_single_source_edit() {
        let raw = "\u{feff}- [X] **Я🙂**\r\n  - [ ] Child\r\n\r\n```md\r\n- [ ] Code\r\n```";
        let mut doc = Buffer::new(raw.into(), false);
        doc.markdown();
        assert!(doc.text.starts_with("Я🙂\n"));
        assert!(doc.text.contains("\n- [ ] Code\n"));
        let first = doc.source.as_ref().unwrap().tasks().next().unwrap();
        assert!(first.checked);
        let child = doc.source.as_ref().unwrap().tasks().nth(1).unwrap();
        assert_eq!(&doc.text[child.body], "Child");
        assert_eq!(doc.source.as_ref().unwrap().tasks().count(), 2);
        let selected = Selection {
            anchor: "Я🙂".len(),
            head: 0,
        };
        doc.selected = selected;
        let patch = doc.source.as_ref().unwrap().toggle_task(first.id).unwrap();
        doc.patch(patch, None);
        assert_eq!(doc.serialized(), raw.replacen("[X]", "[ ]", 1));
        assert_eq!(doc.selected, selected);
        assert!(doc.history(false));
        assert_eq!(doc.serialized(), raw);
        assert!(doc.history(true));
        let mut reopened = Buffer::new(doc.serialized().into(), false);
        reopened.markdown();
        assert!(!reopened.source.unwrap().tasks().next().unwrap().checked);
    }

    #[test]
    fn task_enter_splits_and_leaves_an_empty_item() {
        let raw = "- [x] **ab**\r\n- [ ] next";
        let mut doc = Buffer::new(raw.into(), false);
        doc.markdown();
        doc.selected = Selection::collapsed(1);
        let (patch, caret) = doc.source.as_ref().unwrap().split_task(1).unwrap();
        doc.patch(patch, Some(caret));
        assert_eq!(doc.serialized(), "- [x] **a**\r\n- [ ] **b**\r\n- [ ] next");
        assert_eq!(doc.selected.head, 2);
        assert!(doc.history(false));
        assert_eq!(doc.serialized(), raw);

        let (patch, caret) = doc.source.as_ref().unwrap().split_task(2).unwrap();
        doc.patch(patch, Some(caret));
        assert_eq!(doc.serialized(), "- [x] **ab**\r\n- [ ] \r\n- [ ] next");
        let (patch, caret) = doc
            .source
            .as_ref()
            .unwrap()
            .split_task(doc.selected.head)
            .unwrap();
        doc.patch(patch, Some(caret));
        assert_eq!(doc.serialized(), "- [x] **ab**\r\n\r\n- [ ] next");
    }

    #[test]
    fn formats_a_selection_as_task_and_toggles_the_list_kind() {
        use crate::markdown::Command;

        let mut doc = Buffer::new("Label\n- Other".into(), false);
        doc.markdown();
        doc.selected = Selection { anchor: 5, head: 0 };
        let (patch, caret) = doc
            .source
            .as_ref()
            .unwrap()
            .command(doc.selected.range(), Command::TaskList)
            .unwrap();
        doc.patch(patch, caret);
        assert_eq!(doc.serialized(), "- [ ] Label\n- Other");
        assert_eq!(doc.selected, Selection { anchor: 5, head: 0 });

        let (patch, caret) = doc
            .source
            .as_ref()
            .unwrap()
            .command(9..9, Command::TaskList)
            .unwrap();
        doc.patch(patch, caret);
        assert_eq!(doc.serialized(), "- [ ] Label\n- [ ] Other");
        let (patch, caret) = doc
            .source
            .as_ref()
            .unwrap()
            .command(doc.selected.range(), Command::TaskList)
            .unwrap();
        doc.patch(patch, caret);
        assert_eq!(doc.serialized(), "- [ ] Label\n- Other");
    }

    #[test]
    fn empty_task_at_eof_accepts_text_and_can_be_unwrapped() {
        let mut doc = Buffer::new("- [ ]".into(), false);
        doc.markdown();
        assert!(doc.text.is_empty());
        doc.replace(None, "hello", false, None);
        assert_eq!(doc.serialized(), "- [ ] hello");
        let (patch, caret) = doc.source.as_ref().unwrap().unwrap_task(0).unwrap();
        doc.patch(patch, Some(caret));
        assert_eq!(doc.serialized(), "hello");
        assert!(doc.history(false));
        assert_eq!(doc.serialized(), "- [ ] hello");
    }
}

#[cfg(test)]
mod rich_tests {
    use super::*;
    fn buffer(raw: &str) -> Buffer {
        let mut b = Buffer::new(raw.into(), true);
        b.markdown();
        b
    }
    fn enter(b: &mut Buffer) {
        let (patch, caret) = b
            .source
            .as_ref()
            .unwrap()
            .split_list(b.selected.head)
            .expect("list split");
        b.patch(patch, Some(caret));
    }

    #[test]
    fn ordered_list_and_unicode_siblings_are_one_undo_unit() {
        let raw = "9. **слово**\r\n10. Дальше\r\n\r\nКонец";
        let mut b = buffer(raw);
        b.selected = Selection::collapsed("9. сл".len());
        enter(&mut b);
        assert_eq!(
            b.value(),
            "9. **сл**\r\n10. **ово**\r\n11. Дальше\r\n\r\nКонец"
        );
        b.replace(None, "Я🚀", false, None);
        assert_eq!(
            b.value(),
            "9. **сл**\r\n10. **Я🚀ово**\r\n11. Дальше\r\n\r\nКонец"
        );
        assert!(b.history(false) && b.history(false));
        assert_eq!(b.value(), raw);
        assert!(b.history(true));
        assert_eq!(b.selected.head, "9. сл\n10. ".len());
    }

    #[test]
    fn lists_continue_at_the_end_and_leave_an_empty_item() {
        for (start, marker) in [
            ("1. One", "2. "),
            ("8) Текст", "9) "),
            ("* Word", "* "),
            ("  - Text", "  - "),
            ("- [x] сделано", "- [ ] "),
        ] {
            let mut b = buffer(start);
            enter(&mut b);
            assert_eq!(b.value(), format!("{start}\n{marker}"));
            enter(&mut b);
            assert_eq!(b.value().trim_end(), start);
            assert!(!b.value().ends_with(marker));
        }
        let plain = buffer("```\n1. example\n```");
        assert!(
            plain
                .source
                .as_ref()
                .unwrap()
                .split_list(plain.text.find("example").unwrap())
                .is_none()
        );
    }

    #[test]
    fn composed_markdown_replaces_the_original_and_undo_restores_it() {
        let original = "- [ ] 🙂 старое";
        let mut b = buffer(original);
        b.selected = Selection {
            anchor: "🙂 ".len(),
            head: b.text.len(),
        };
        b.replace(None, "**проба**", true, None);
        assert_eq!(b.text, "🙂 проба");
        b.replace(None, "задача", false, None);
        assert_eq!(b.value(), "- [ ] 🙂 задача");
        assert!(b.history(false));
        assert_eq!(b.value(), original);
        assert!(!b.history(false));
        assert!(b.history(true));
        assert_eq!(b.value(), "- [ ] 🙂 задача");
        let mut b = buffer("");
        b.replace(None, "- [ ] ", true, None);
        b.replace(None, "слово", false, None);
        assert_eq!(b.value(), "слово");
        assert!(b.history(false));
        assert_eq!(b.value(), "");
    }

    #[test]
    fn format_before_typing_and_return_to_plain_text() {
        let mut b = buffer("- [ ] ");
        assert!(!b.toggle_mark("**"));
        assert_eq!(b.value(), "- [ ] ");
        b.replace(None, "пи", true, None);
        b.replace(None, "пи", false, None);
        b.replace(None, "сьмо", false, None);
        assert_eq!(b.value(), "- [ ] **письмо**");
        assert!(!b.toggle_mark("**"));
        b.replace(None, "!", false, None);
        assert_eq!(b.value(), "- [ ] **письмо**!");
        assert_eq!(b.text, "письмо!");
        assert!(b.history(false));
        assert_eq!(b.value(), "- [ ] **письмо**");
        let mut empty = buffer("");
        empty.toggle_mark("*");
        empty.toggle_mark("*");
        empty.replace(None, "текст", false, None);
        assert_eq!(empty.value(), "текст");
    }

    #[test]
    fn typing_a_space_after_a_mark_keeps_the_delimiters_hidden() {
        let mut b = buffer("- [ ] **слово**");
        b.replace(None, " ", false, None);
        b.replace(None, "дальше", false, None);
        assert_eq!(b.value(), "- [ ] **слово** дальше");
        assert_eq!(b.text, "слово дальше");
    }

    #[test]
    fn checklist_preserves_each_letter_spaces_and_every_caret() {
        let mut b = buffer("- [ ] ");
        for i in 0..4 {
            if i > 0 {
                enter(&mut b);
            }
            for c in " задача я🙂".chars() {
                let mut expected = b.text.clone();
                expected.push(c);
                b.replace(None, &c.to_string(), false, None);
                assert_eq!(b.text, expected, "source: {:?}", b.value());
                assert_eq!(b.selected.head, expected.len());
            }
        }
        let mut reopened = buffer(b.serialized());
        assert_eq!(reopened.text, b.text);
        reopened.selected = Selection::collapsed(" з".len());
        reopened.replace(None, "🚀", false, None);
        assert!(reopened.value().starts_with("- [ ]  з🚀адача"));
    }

    #[test]
    fn mixed_selection_sets_a_consistent_mark_without_eating_numbers() {
        let mut b = buffer("1. **один**\n2. два");
        let text = b.text.clone();
        let selection = 0..text.len();
        for expected in ["1. **один**\n2. **два**", "1. один\n2. два"] {
            let patch = b
                .source
                .as_ref()
                .unwrap()
                .format(selection.clone(), "**")
                .unwrap();
            b.patch(patch, None);
            assert_eq!(b.value(), expected);
            assert_eq!(b.text, text);
        }
    }

    #[test]
    fn selection_in_tasks_keeps_whitespace_and_accepts_repeated_formatting() {
        let mut b = buffer("- [ ] один \n- [x] два\n\n[@Имя](#resona-object-x)");
        let original = b.value().to_owned();
        let visible = b.text.clone();
        let span = 0.."один \nдва".len();
        for expected in [
            "- [ ] **один** \n- [x] **два**\n\n[@Имя](#resona-object-x)",
            original.as_str(),
        ] {
            let patch = b
                .source
                .as_ref()
                .unwrap()
                .format(span.clone(), "**")
                .unwrap();
            b.patch(patch, None);
            assert_eq!(b.value(), expected);
            assert_eq!(b.text, visible);
        }
        let p = "од".len();
        let patch = b.source.as_ref().unwrap().format(p..p, "*").unwrap();
        b.patch(patch, None);
        assert!(b.value().starts_with("- [ ] *один* "));
    }
}
