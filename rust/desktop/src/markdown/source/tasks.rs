use super::{Boundary, Patch, Source};
use std::ops::Range;

pub(super) struct Marker {
    pub(super) prefix: Range<usize>,
    mark: usize,
    end: usize,
    checked: bool,
}

pub(crate) struct Task {
    pub id: usize,
    pub body: Range<usize>,
    pub checked: bool,
}

impl Source {
    pub(super) fn task_at_eof(&mut self, raw: &str, start: usize) {
        let tail = raw[start..].trim_start_matches([' ', '\t']);
        let Some(list) = tail.split_ascii_whitespace().next() else {
            return;
        };
        let marker = tail[list.len()..].trim_start_matches([' ', '\t']);
        if matches!(marker, "[ ]" | "[x]" | "[X]") {
            self.add_task(raw, start, raw.len() - 3, marker != "[ ]");
        }
    }

    pub(super) fn add_task(&mut self, raw: &str, start: usize, bracket: usize, checked: bool) {
        let tail = &raw[bracket + 3..];
        let line = tail
            .split('\n')
            .next()
            .unwrap_or(tail)
            .trim_end_matches('\r');
        let content = line.strip_prefix([' ', '\t']).unwrap_or(line);
        let end = bracket + 3 + line.len();
        let prefix = start..end - content.len();
        self.hide(prefix.clone(), Boundary::Open);
        self.tasks.push(Marker {
            prefix,
            mark: bracket + 1,
            end,
            checked,
        });
    }

    pub fn tasks(&self) -> impl Iterator<Item = Task> + '_ {
        self.tasks.iter().map(|marker| self.task(marker))
    }

    fn task(&self, marker: &Marker) -> Task {
        Task {
            id: marker.mark,
            body: self.visible(marker.prefix.end)..self.visible(marker.end),
            checked: marker.checked,
        }
    }

    fn marker_at(&self, pos: usize) -> Option<&Marker> {
        let n = self
            .tasks
            .partition_point(|m| self.visible(m.prefix.end) <= pos);
        let marker = self.tasks.get(n.checked_sub(1)?)?;
        (pos <= self.visible(marker.end)).then_some(marker)
    }

    pub fn task_id_at(&self, pos: usize) -> Option<usize> {
        self.marker_at(pos).map(|marker| marker.mark)
    }

    pub fn task_checked(&self, id: usize) -> Option<bool> {
        let index = self
            .tasks
            .binary_search_by_key(&id, |marker| marker.mark)
            .ok()?;
        Some(self.tasks[index].checked)
    }

    pub fn toggle_task(&self, id: usize) -> Option<Patch> {
        let checked = self.task_checked(id)?;
        Some(Patch {
            bytes: id..id + 1,
            inserted: if checked { " " } else { "x" }.into(),
        })
    }

    pub fn unwrap_task(&self, pos: usize) -> Option<(Patch, usize)> {
        let marker = self.marker_at(pos)?;
        let bytes = marker.prefix.clone();
        (pos == self.visible(bytes.end)).then(|| {
            let caret = bytes.start;
            (
                Patch {
                    bytes,
                    inserted: String::new(),
                },
                caret,
            )
        })
    }

    pub fn split_task(&self, pos: usize) -> Option<(Patch, usize)> {
        let marker = self.marker_at(pos)?;
        let body = self.task(marker).body;
        if marker.prefix.end == marker.end {
            return self.unwrap_task(pos);
        }
        let eol = self.eol();
        let line_start = self.raw[..marker.prefix.start]
            .rfind('\n')
            .map_or(0, |lf| lf + 1)
            .max(usize::from(self.raw.starts_with('\u{feff}')) * 3);
        let indent = &self.raw[line_start..marker.prefix.start];
        // Keep the original marker style and container indentation for siblings.
        let bullet = &self.raw[marker.prefix.start..marker.mark - 1];
        let prefix = format!("{bullet}[ ] ");
        let (at, inserted, offset) = if pos == body.start {
            (
                marker.prefix.start,
                format!("{prefix}{eol}{indent}"),
                prefix.len(),
            )
        } else if pos == body.end {
            let inserted = format!("{eol}{indent}{prefix}");
            let offset = inserted.len();
            (marker.end, inserted, offset)
        } else {
            let mut at = self.offset(pos, false);
            let n = self.hidden.partition_point(|h| h.at < pos);
            for h in &self.hidden[n..] {
                if h.at != pos || h.boundary != Boundary::Close {
                    break;
                }
                at = h.raw.end;
            }
            let inside = self
                .wrappers
                .iter()
                .filter(|w| w.content.start < at && at < w.content.end && w.raw.end <= marker.end);
            let mut inserted = String::new();
            for w in inside.clone().rev() {
                inserted.push_str(&self.raw[w.content.end..w.raw.end]);
            }
            inserted.push_str(eol);
            inserted.push_str(indent);
            inserted.push_str(&prefix);
            let offset = inserted.len();
            for w in inside {
                inserted.push_str(&self.raw[w.raw.start..w.content.start]);
            }
            (at, inserted, offset)
        };
        Some((
            Patch {
                bytes: at..at,
                inserted,
            },
            at + offset,
        ))
    }

    pub(super) fn adjust_task_replacement(
        &self,
        selection: &Range<usize>,
        input: &str,
        bytes: &mut Range<usize>,
    ) -> bool {
        if selection.is_empty() {
            // A legacy empty marker at EOF needs a space before its first text.
            return !input.is_empty()
                && !input.starts_with(['\r', '\n', '\t', ' '])
                && self.marker_at(selection.start).is_some_and(|marker| {
                    marker.prefix.end == marker.end && marker.end == marker.mark + 2
                });
        }
        if let Some(marker) = self.marker_at(selection.start)
            && selection.start == self.visible(marker.prefix.end)
            && selection.end > self.visible(marker.end)
        {
            bytes.start = marker.prefix.start;
        }
        if let Some(marker) = self.marker_at(selection.end)
            && selection.end == self.visible(marker.prefix.end)
            && bytes.start < marker.prefix.start
            && !input.ends_with('\n')
        {
            bytes.end = marker.prefix.end;
        }
        false
    }

    pub fn format_task(&self, pos: usize) -> Option<(Patch, Option<usize>)> {
        let caret = self.cursor(pos);
        if let Some(marker) = self.marker_at(pos) {
            let bytes = marker.mark - 1..marker.prefix.end;
            let next = caret.saturating_sub(bytes.len()).max(bytes.start);
            return Some((
                Patch {
                    bytes,
                    inserted: String::new(),
                },
                Some(next),
            ));
        }
        if self.cell(pos).is_some() || self.code_blocks.iter().any(|r| r.contains(&caret)) {
            return None;
        }
        let start = self.raw[..caret]
            .rfind('\n')
            .map_or(0, |lf| lf + 1)
            .max(usize::from(self.raw.starts_with('\u{feff}')) * 3);
        let line = self.raw[start..].split('\n').next()?;
        let content = line.strip_prefix([' ', '\t']).unwrap_or(line);
        let at = start + line.len() - content.len();
        if self.list_items.binary_search(&start).is_ok()
            || self.list_items.binary_search(&at).is_ok()
        {
            let text = content.trim_start_matches(|c: char| !c.is_ascii_whitespace());
            let text = text.trim_start_matches([' ', '\t']);
            let at = at + content.len() - text.len();
            return Some((
                Patch {
                    bytes: at..at,
                    inserted: "[ ] ".into(),
                },
                Some(caret.max(at) + 4),
            ));
        }
        // A task is a list item. Exclude headings, quotes, and markup that
        // would become part of the task label or would fail to form a list.
        if content.starts_with(['#', '>', '|', '<']) || at - start > 3 {
            return None;
        }
        Some((
            Patch {
                bytes: at..at,
                inserted: "- [ ] ".into(),
            },
            None,
        ))
    }
}
