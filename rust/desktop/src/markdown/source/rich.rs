//! Apply rich-text commands locally. Keep GPUI's visible byte offsets and
//! Resona's original Markdown outside the edited block, including CRLFs,
//! attachments, table metadata and internal reference destinations.
use super::{Boundary, Patch, Source};
use markdown_editor_core::{
    doc::{Container, Flag, Pos},
    markdown,
};
use std::ops::Range;

struct Item<'a> {
    indent: &'a str,
    marker: &'a str,
    start: usize,
    body: Range<usize>,
}

impl Source {
    fn item_on_line(&self, at: usize) -> Option<Item<'_>> {
        let start = self.raw[..at]
            .rfind('\n')
            .map_or(0, |lf| lf + 1)
            .max(usize::from(self.raw.starts_with('\u{feff}')) * 3);
        let index = self
            .list_items
            .partition_point(|&i| i <= at)
            .checked_sub(1)?;
        let item = self.list_items[index];
        if item < start || self.code_blocks.iter().any(|r| r.contains(&at)) {
            return None;
        }
        let line = self.raw[item..].split('\n').next()?.trim_end_matches('\r');
        let trimmed = line.trim_start_matches([' ', '\t']);
        let offset = item + line.len() - trimmed.len();
        let marker = trimmed.split_ascii_whitespace().next()?;
        let body = trimmed[marker.len()..].trim_start_matches([' ', '\t']);
        let end = item + line.len();
        let mut content = end - body.len();
        if let Some(task) = self.tasks.iter().find(|t| t.prefix.start == item) {
            content = task.prefix.end;
        }
        Some(Item {
            indent: &self.raw[start..offset],
            marker,
            start: offset,
            body: content..end,
        })
    }

    pub fn split_list(&self, pos: usize) -> Option<(Patch, usize)> {
        let at = self.cursor(pos);
        let item = self.item_on_line(at)?;
        if at < item.body.start {
            return None;
        }
        if item.body.is_empty() {
            return Some((
                Patch {
                    bytes: item.start..item.body.end,
                    inserted: String::new(),
                },
                item.start,
            ));
        }

        // Let the CommonMark editor split the item, including its style spans
        // and task state. Project the split back as one reversible source edit.
        let mut doc = markdown::parse(&self.raw[item.start..item.body.end]);
        let [block] = doc.blocks.as_slice() else {
            return None;
        };
        let Container::Item { list, .. } = *block.inner()? else {
            return None;
        };
        let visible = Self::parse(self.raw[item.body.clone()].to_owned()).1;
        let offset = pos.checked_sub(self.visible(item.body.start))?;
        let cut = visible.get(..offset)?.chars().count();
        let new_item = doc.split_block(Pos::new(0, cut.min(block.len())));
        let next = doc.blocks[new_item.block].inner()?;
        let separator = item.marker.chars().last()?;
        let next_number = list.start.checked_add(1)?.min(999_999_999);
        let mut prefix = if next.list()?.ordered {
            format!("{next_number}{separator} ")
        } else {
            format!("{separator} ")
        };
        if next.task().is_some() {
            prefix.push_str("[ ] ");
        }
        let eol = self.eol();
        let (split, mut inserted, caret) = if pos == self.visible(item.body.end) {
            let inserted = format!("{eol}{}{prefix}", item.indent);
            (
                item.body.end,
                inserted.clone(),
                item.body.end + inserted.len(),
            )
        } else {
            let mut split = self.offset(pos, false).max(item.body.start);
            for h in self
                .hidden
                .iter()
                .filter(|h| h.at == pos && h.boundary == Boundary::Close)
            {
                split = split.max(h.raw.end);
            }
            let inside = self.wrappers.iter().filter(|w| {
                w.content.start < split && split < w.content.end && w.raw.end <= item.body.end
            });
            let mut inserted = String::new();
            for w in inside.clone().rev() {
                inserted.push_str(&self.raw[w.content.end..w.raw.end]);
            }
            inserted.push_str(eol);
            inserted.push_str(item.indent);
            inserted.push_str(&prefix);
            let caret = split + inserted.len();
            for w in inside {
                inserted.push_str(&self.raw[w.raw.start..w.content.start]);
            }
            (split, inserted, caret)
        };
        let mut end = split;
        if list.ordered {
            // Renumber only the contiguous siblings, never text containing
            // numbers, code, a different delimiter, or a separately started list.
            let mut number = next_number;
            let mut line_end = item.body.end;
            while let Some(rest) = self.raw[line_end..].strip_prefix(eol) {
                let start = line_end + eol.len();
                let line = rest.split('\n').next()?.trim_end_matches('\r');
                let Some(tail) = line.strip_prefix(item.indent) else {
                    break;
                };
                let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
                if digits == 0
                    || digits > 9
                    || !tail[digits..].starts_with(separator)
                    || self
                        .list_items
                        .binary_search(&(start + item.indent.len()))
                        .is_err()
                        && self.list_items.binary_search(&start).is_err()
                {
                    break;
                }
                let index = start + item.indent.len();
                inserted.push_str(&self.raw[end..index]);
                number = (number + 1).min(999_999_999);
                inserted.push_str(&number.to_string());
                end = index + digits;
                line_end = start + line.len();
            }
        }
        Some((
            Patch {
                bytes: split..end,
                inserted,
            },
            caret,
        ))
    }

    pub fn unwrap_list(&self, pos: usize) -> Option<(Patch, usize)> {
        let at = self.cursor(pos);
        let item = self.item_on_line(at)?;
        if pos != self.visible(item.body.start) {
            return None;
        }
        Some((
            Patch {
                bytes: item.start..item.body.start,
                inserted: String::new(),
            },
            item.start,
        ))
    }

    pub fn type_with_mark(&self, pos: usize, input: &str, token: &str) -> Option<Patch> {
        if input.trim().is_empty()
            || input.contains(['\n', '\r'])
            || self.cell(pos).is_some()
            || self
                .code_blocks
                .iter()
                .any(|r| r.contains(&self.cursor(pos)))
        {
            return None;
        }
        // The source cursor normally inherits a mark at its right edge.
        // Toggling it there explicitly moves past its closing delimiter.
        if let Some(mark) = self.wrappers.iter().find(|w| {
            self.visible(w.content.end) == pos && &self.raw[w.raw.start..w.content.start] == token
        }) {
            return Some(Patch {
                bytes: mark.raw.end..mark.raw.end,
                inserted: input.to_owned(),
            });
        }
        let marked = format!("{token}{input}{token}");
        if Self::parse(marked.clone()).1 != input {
            return None;
        }
        Some(self.replace(pos..pos, &marked))
    }

    pub fn format(&self, selection: Range<usize>, token: &str) -> Option<Patch> {
        let flag = match token {
            "**" => Flag::Bold,
            "*" => Flag::Italic,
            "~~" => Flag::Strike,
            "`" => Flag::Code,
            _ => return None,
        };
        let raw = self.raw_range(selection.clone());
        let start = self.raw[..raw.start].rfind('\n').map_or(0, |i| i + 1);
        let mut changes = vec![];
        let mut at = start;
        loop {
            let line = self.raw[at..].split('\n').next()?.trim_end_matches('\r');
            let end = at + line.len();
            let body_start = self.item_on_line(end).map_or(at, |item| item.body.start);
            let mut body = &self.raw[body_start..end];
            let mut pos = body_start;
            let first = self.hidden.partition_point(|h| h.raw.start < pos);
            for h in &self.hidden[first..] {
                if h.raw.start != pos
                    || h.boundary != Boundary::Open
                    || h.raw.end > end
                    || self.wrappers.iter().any(|w| w.raw.start == pos)
                {
                    break;
                }
                pos = h.raw.end;
                body = &self.raw[pos..end];
            }
            if !body.trim().is_empty() && !self.code_blocks.iter().any(|r| r.contains(&pos)) {
                let start = self.visible(pos);
                let last = self.visible(end);
                let selected = selection.start.max(start)..selection.end.min(last);
                if (selected.start < selected.end
                    || selection.is_empty() && (start..=last).contains(&selection.start))
                    && let Some(edit) = self.format_line(pos..end, selected, flag, token)
                {
                    changes.push(edit);
                }
            }
            if end >= raw.end || end >= self.raw.len() {
                break;
            }
            at = end
                + if self.raw[end..].starts_with("\r\n") {
                    2
                } else {
                    1
                };
            if at >= self.raw.len() {
                break;
            }
        }
        // A mixed selection enables the mark on every row. Only a
        // uniformly marked selection should remove it.
        if changes.iter().any(|(_, enable)| *enable) {
            changes.retain(|(_, enable)| *enable);
        }
        let start = changes.first()?.0.bytes.start;
        let mut end = start;
        let mut inserted = String::new();
        for (change, _) in changes {
            inserted.push_str(&self.raw[end..change.bytes.start]);
            inserted.push_str(&change.inserted);
            end = change.bytes.end;
        }
        Some(Patch {
            bytes: start..end,
            inserted,
        })
    }

    fn format_line(
        &self,
        line: Range<usize>,
        selection: Range<usize>,
        flag: Flag,
        token: &str,
    ) -> Option<(Patch, bool)> {
        let source = &self.raw[line.clone()];
        let visible = Self::parse(source.to_owned()).1;
        let origin = self.visible(line.start);
        let mut local = selection.start.checked_sub(origin)?..selection.end.checked_sub(origin)?;
        // CommonMark discards trailing spaces when parsing a standalone
        // paragraph. Keep them outside the serialized edit.
        let core = source.trim_end_matches([' ', '\t']);
        let mut doc = markdown::parse(core);
        let single =
            doc.blocks.len() == 1 && doc.blocks[0].text() == visible.trim_end_matches([' ', '\t']);
        if local.is_empty() {
            if !single {
                return None;
            }
            let pos = Pos::new(0, visible.get(..local.start)?.chars().count());
            let (a, b) = doc.word_at(pos);
            if !(a < pos && pos < b) {
                return None;
            }
            local = byte_at(&visible, a.offset)..byte_at(&visible, b.offset);
        }
        let covered = visible.get(local.clone())?;
        let text = covered.trim();
        if text.is_empty() {
            return None;
        }
        local.start += covered.len() - covered.trim_start().len();
        local.end = local.start + text.len();
        if single
            && !source.contains(['[', ']', '<', '>', '|', '\\', '`'])
            && self.cell(origin).is_none()
        {
            let a = Pos::new(0, visible[..local.start].chars().count());
            let b = Pos::new(0, a.offset + text.chars().count());
            let value = !doc.all_have(a, b, flag);
            doc.set_flag(a, b, flag, value);
            let next = markdown::serialize(&doc);
            let next = format!(
                "{}{}",
                next.strip_suffix('\n').unwrap_or(&next),
                &source[core.len()..]
            );
            // Reject serializer fallbacks (e.g. inline HTML) that the live
            // source projection cannot round-trip without changing text.
            if !next.contains('\n') && Self::parse(next.to_owned()).1 == visible && next != source {
                return Some((
                    Patch {
                        bytes: line,
                        inserted: next,
                    },
                    value,
                ));
            }
        }
        let edit = self.format_fragment(origin + local.start..origin + local.end, token)?;
        let enable = edit.inserted.len() > edit.bytes.len();
        Some((edit, enable))
    }
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}
