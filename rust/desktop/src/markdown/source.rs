use super::{MONOSPACE, Marks, document::parser, highlight};
use crate::style::Palette;
use gpui::{TextRun, TextStyle};
use pulldown_cmark::{Alignment, Event, Tag};
use std::{collections::HashSet, ops::Range};
mod commands;
mod paste;
mod rich;
mod tasks;
pub(crate) use commands::Command;
pub(crate) use paste::{CellSelection, TablePaste};
pub(crate) use tasks::Task;

struct Table {
    prefix: Range<usize>,
    widths: Vec<u16>,
    raw: Range<usize>,
    first_cell: usize,
    align: Vec<Alignment>,
    top_level: bool,
}

pub(crate) struct Grid<'a> {
    pub index: usize,
    pub range: Range<usize>,
    pub widths: &'a [u16],
    pub align: &'a [Alignment],
    pub cells: Vec<Range<usize>>,
}

struct Cell {
    bounds: Range<usize>,
    content: Range<usize>,
}

#[derive(Debug, PartialEq)]
enum Boundary {
    Open,
    Close,
    // The following visible character owns this byte (CRLF or GFM escape).
    Prefix,
}

#[derive(Debug)]
struct Hidden {
    raw: Range<usize>,
    at: usize,
    boundary: Boundary,
}

#[derive(Debug)]
struct Wrapper {
    raw: Range<usize>,
    content: Range<usize>,
}

/// A source-backed editing surface. All text input, shaping and selections use
/// visible UTF-8 bytes. Undo stores only the changed bytes of the Markdown.
#[derive(Default)]
pub(crate) struct Source {
    pub raw: String,
    hidden: Vec<Hidden>,
    wrappers: Vec<Wrapper>,
    styles: Vec<(Range<usize>, Marks)>,
    blocks: Vec<Range<usize>>,
    cells: Vec<Cell>,
    tables: Vec<Table>,
    headings: Vec<(Range<usize>, usize)>,
    links: Vec<(Range<usize>, String)>,
    code_blocks: Vec<Range<usize>>,
    list_items: Vec<usize>,
    tasks: Vec<tasks::Marker>,
}

pub(crate) struct Patch {
    pub bytes: Range<usize>,
    pub inserted: String,
}

impl Source {
    pub fn grids(&self) -> impl Iterator<Item = Grid<'_>> {
        self.tables.iter().enumerate().filter_map(|(index, table)| {
            if !table.top_level || table.align.is_empty() || self.table_cells(table).is_none() {
                return None;
            }
            let cells = self.cells[table.first_cell..]
                .iter()
                .take_while(|cell| cell.content.start <= table.raw.end)
                .map(|cell| self.visible(cell.content.start)..self.visible(cell.content.end))
                .collect();
            Some(Grid {
                index,
                range: self.visible(table.raw.start)..self.visible(table.raw.end),
                widths: &table.widths,
                align: &table.align,
                cells,
            })
        })
    }

    pub fn resize_columns(&self, index: usize, widths: &[u16]) -> Option<Patch> {
        let table = self.tables.get(index)?;
        if !table.top_level
            || table.widths == widths
            || (!widths.is_empty() && widths.len() != table.align.len())
            || widths
                .iter()
                .any(|w| !(super::MIN_COLUMN..=super::MAX_COLUMN).contains(w))
        {
            return None;
        }
        Some(Patch {
            bytes: table.prefix.clone(),
            inserted: super::columns::write(widths, self.eol()),
        })
    }

    pub fn original_tables(&self) -> HashSet<String> {
        self.tables
            .iter()
            .filter(|t| t.top_level)
            .map(|t| self.raw[t.raw.clone()].to_owned())
            .collect()
    }

    pub fn format_edited_tables(&self, originals: &HashSet<String>) -> Option<String> {
        let mut output = String::new();
        let mut cursor = 0;
        let mut newline = None;
        for table in self.tables.iter().filter(|t| t.top_level) {
            let raw = &self.raw[table.raw.clone()];
            if originals.contains(raw) {
                continue;
            }
            let eol = *newline.get_or_insert_with(|| self.eol());
            let Some(changed) = self.aligned_table(table, raw, eol) else {
                continue;
            };
            if changed == raw {
                continue;
            }
            output.push_str(&self.raw[cursor..table.raw.start]);
            output.push_str(&changed);
            cursor = table.raw.end;
        }
        if cursor == 0 {
            return None;
        }
        output.push_str(&self.raw[cursor..]);
        Some(output)
    }

    fn table_cells(&self, table: &Table) -> Option<Vec<&str>> {
        let cols = table.align.len();
        let cells = self.cells[table.first_cell..]
            .iter()
            .take_while(|cell| cell.content.start <= table.raw.end)
            .map(|cell| &self.raw[cell.content.clone()])
            .collect::<Vec<_>>();
        if cols == 0 || cells.is_empty() || !cells.len().is_multiple_of(cols) {
            return None;
        }
        // The parser ignores overflow cells. Preserve source verbatim when
        // normalizing a ragged row could silently discard that extra text.
        let mut lines = self.raw[table.raw.clone()].lines();
        for (index, row) in cells.chunks_exact(cols).enumerate() {
            let mut rest = lines.next()?.trim();
            if index == 0 {
                lines.next()?;
            }
            rest = rest.strip_prefix('|').unwrap_or(rest);
            for (column, text) in row.iter().enumerate() {
                if column != 0 {
                    rest = rest.strip_prefix('|')?;
                }
                rest = rest.trim_start().strip_prefix(text)?.trim_start();
            }
            if !matches!(rest, "" | "|") {
                return None;
            }
        }
        lines.next().is_none().then_some(cells)
    }

    fn aligned_table(&self, table: &Table, raw: &str, eol: &str) -> Option<String> {
        let cells = self.table_cells(table)?;
        let cols = table.align.len();
        Self::aligned_rows(&table.align, cells.chunks_exact(cols), raw.len(), eol)
    }

    fn aligned_rows<'a>(
        align: &[Alignment],
        rows: impl ExactSizeIterator<Item = &'a [&'a str]> + Clone,
        source_len: usize,
        eol: &str,
    ) -> Option<String> {
        use Alignment::{Center, Left, Right};
        let cols = align.len();
        // beta.16 uses JS string length, including escapes and both units
        // of a surrogate pair. Delimiters require at least one hyphen.
        let mut widths: Vec<usize> = align
            .iter()
            .map(|alignment| match alignment {
                Left | Right => 2,
                Center => 3,
                Alignment::None => 1,
            })
            .collect();
        for row in rows.clone() {
            for (width, cell) in widths.iter_mut().zip(row) {
                *width = (*width).max(cell.encode_utf16().count());
            }
        }
        // A single huge cell repeated as padding over thousands of rows
        // must not exhaust memory. The unpadded source is always valid.
        let line = widths.iter().sum::<usize>() + 3 * cols + 1;
        let size = line.checked_mul(rows.len() + 1)?;
        if size.saturating_sub(source_len) > 8 * 1024 * 1024 {
            return None;
        }
        let mut output = String::with_capacity(size);
        for (index, row) in rows.enumerate() {
            if index != 0 {
                output.push_str(eol);
            }
            output.push('|');
            for (column, text) in row.iter().enumerate() {
                let gap = widths[column] - text.encode_utf16().count();
                let before = match align[column] {
                    Right => gap,
                    Center => gap.div_ceil(2),
                    _ => 0,
                };
                output.extend(std::iter::repeat_n(' ', before + 1));
                output.push_str(text);
                output.extend(std::iter::repeat_n(' ', gap - before + 1));
                output.push('|');
            }
            if index == 0 {
                output.push_str(eol);
                output.push('|');
                for (&width, alignment) in widths.iter().zip(align) {
                    let left = matches!(alignment, Left | Center);
                    let right = matches!(alignment, Right | Center);
                    output.push(' ');
                    if left {
                        output.push(':');
                    }
                    output.extend(std::iter::repeat_n(
                        '-',
                        width - usize::from(left) - usize::from(right),
                    ));
                    if right {
                        output.push(':');
                    }
                    output.push_str(" |");
                }
            }
        }
        Some(output)
    }

    fn hide(&mut self, raw: Range<usize>, boundary: Boundary) {
        if !raw.is_empty() {
            self.hidden.push(Hidden {
                raw,
                at: 0,
                boundary,
            });
        }
    }

    fn wrap(&mut self, raw: Range<usize>, prefix: usize, suffix: usize) {
        if raw.len() <= prefix + suffix {
            return;
        }
        let content = raw.start + prefix..raw.end - suffix;
        self.hide(raw.start..content.start, Boundary::Open);
        self.hide(content.end..raw.end, Boundary::Close);
        self.wrappers.push(Wrapper { raw, content });
    }

    pub fn parse(raw: String) -> (Self, String) {
        let mut source = Self::default();
        let mut parents = Vec::new();
        let mut marks = Marks::default();
        let mut item = None;
        let bom = usize::from(raw.starts_with('\u{feff}')) * 3;
        source.hide(0..bom, Boundary::Open);
        for (start, _) in raw.match_indices("\r\n") {
            source.hide(start..start + 1, Boundary::Prefix);
        }
        for (event, range) in parser(&raw[bom..]).into_offset_iter() {
            let range = range.start + bom..range.end + bom;
            let token = &raw[range.clone()];
            match event {
                Event::Start(tag) => {
                    if parents.is_empty() {
                        let start = raw[..range.start].rfind('\n').map_or(0, |p| p + 1).max(bom);
                        let end = range.start + token.trim_end_matches(['\r', '\n']).len();
                        if end > start {
                            source.blocks.push(start..end);
                        }
                    }
                    parents.push((marks, item));
                    match tag {
                        Tag::Item => {
                            item = Some(range.start);
                            source.list_items.push(range.start);
                            // pulldown-cmark requires whitespace after the closing
                            // bracket. Accept an empty task at EOF as well.
                            if range.end == raw.len() {
                                source.task_at_eof(&raw, range.start);
                            }
                        }
                        Tag::Heading { level, .. } => {
                            marks.bold = true;
                            source.headings.push((range.clone(), level as usize));
                            let atx = token.trim_start_matches('#');
                            if atx.len() < token.len() {
                                let width = token.len() - atx.trim_start_matches([' ', '\t']).len();
                                source.hide(range.start..range.start + width, Boundary::Open);
                            } else if let Some((heading, _)) = token.trim_end().rsplit_once('\n') {
                                source.hide(
                                    range.start + heading.trim_end_matches('\r').len()
                                        ..range.start + token.trim_end().len(),
                                    Boundary::Close,
                                );
                            }
                        }
                        Tag::Strong => {
                            marks.bold = true;
                            source.wrap(range, 2, 2);
                        }
                        Tag::Emphasis => {
                            marks.italic = true;
                            source.wrap(range, 1, 1);
                        }
                        Tag::Strikethrough => {
                            marks.strike = true;
                            let n = if token.starts_with("~~") { 2 } else { 1 };
                            source.wrap(range, n, n);
                        }
                        Tag::Link { ref dest_url, .. } | Tag::Image { ref dest_url, .. } => {
                            marks.link = true;
                            source.links.push((range.clone(), dest_url.to_string()));
                            let prefix = if token.starts_with("![") { 2 } else { 1 };
                            if token.starts_with('<') && token.ends_with('>') {
                                source.wrap(range, 1, 1);
                            } else if let Some(end) = token
                                .find("](")
                                .or_else(|| token.find("]["))
                                .or_else(|| token.rfind(']'))
                            {
                                source.wrap(range, prefix, token.len() - end);
                            }
                        }
                        Tag::CodeBlock(_) => {
                            marks.code = true;
                            source.code_blocks.push(range);
                        }
                        Tag::Table(align) => {
                            let end = range.start + token.trim_end_matches(['\r', '\n']).len();
                            let mut prefix = range.start..range.start;
                            let mut widths = Vec::new();
                            if parents.len() == 1
                                && let Some((start, values)) =
                                    super::columns::read(&raw, range.start, align.len())
                            {
                                prefix.start = start;
                                widths = values;
                                source.hide(prefix.clone(), Boundary::Open);
                                // The HTML comment and the table move as a single block.
                                source.blocks.pop();
                                if let Some(block) =
                                    source.blocks.last_mut().filter(|b| b.start == start)
                                {
                                    block.end = end;
                                } else {
                                    source.blocks.push(start..end);
                                }
                            }
                            source.tables.push(Table {
                                prefix,
                                widths,
                                raw: range.start..end,
                                first_cell: source.cells.len(),
                                align,
                                top_level: parents.len() == 1,
                            });
                        }
                        Tag::TableCell => {
                            let token = token.trim_end_matches(['\r', '\n']);
                            let start = range.start + token.len() - token.trim_start().len();
                            source.cells.push(Cell {
                                bounds: range.start..range.start + token.len(),
                                content: start..start + token.trim().len(),
                            });
                        }
                        Tag::TableHead => marks.bold = true,
                        _ => (),
                    }
                }
                Event::End(_) => (marks, item) = parents.pop().unwrap_or_default(),
                Event::TaskListMarker(checked) => {
                    if let Some(start) = item
                        && let Some(bracket) = token.find('[')
                    {
                        source.add_task(&raw, start, range.start + bracket, checked);
                    }
                }
                Event::Code(_) => {
                    if source
                        .cells
                        .last()
                        .is_some_and(|c| c.bounds.contains(&range.start))
                    {
                        for (index, _) in token.match_indices("\\|") {
                            let pos = range.start + index;
                            source.hide(pos..pos + 1, Boundary::Prefix);
                        }
                    }
                    let n = token.bytes().take_while(|&ch| ch == b'`').count();
                    source.wrap(range.clone(), n, n);
                    source.styles.push((
                        range,
                        Marks {
                            code: true,
                            ..marks
                        },
                    ));
                }
                Event::Text(_) => {
                    // pulldown starts the text event just after the escape.
                    if token
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_punctuation)
                        && !marks.code
                        && raw[..range.start].ends_with('\\')
                    {
                        source.hide(range.start - 1..range.start, Boundary::Prefix);
                    }
                    if marks != Marks::default() {
                        source.styles.push((range, marks));
                    }
                }
                Event::Rule if parents.is_empty() => source.blocks.push(range),
                _ => (),
            }
        }
        source
            .hidden
            .sort_by_key(|h| (h.raw.start, std::cmp::Reverse(h.raw.end)));
        let mut visible = String::with_capacity(raw.len());
        let mut pos = 0;
        source.hidden.retain_mut(|h| {
            // A hidden link destination, for instance, may already include
            // a carriage return we were going to suppress separately.
            if h.raw.start < pos {
                return false;
            }
            visible.push_str(&raw[pos..h.raw.start]);
            h.at = visible.len();
            pos = h.raw.end;
            true
        });
        visible.push_str(&raw[pos..]);
        source.raw = raw;
        (source, visible)
    }

    pub fn visible(&self, raw: usize) -> usize {
        let n = self.hidden.partition_point(|h| h.raw.start <= raw);
        if n == 0 {
            return raw;
        }
        let h = &self.hidden[n - 1];
        h.at + raw.saturating_sub(h.raw.end)
    }

    fn offset(&self, at: usize, right: bool) -> usize {
        let n = self.hidden.partition_point(|h| {
            h.at < at || (h.at == at && right && h.boundary != Boundary::Prefix)
        });
        if n == 0 {
            return at;
        }
        let h = &self.hidden[n - 1];
        h.raw.end + at - h.at
    }

    fn cursor(&self, at: usize) -> usize {
        let n = self.hidden.partition_point(|h| h.at < at);
        self.hidden
            .get(n)
            .filter(|h| h.at == at && h.boundary == Boundary::Close)
            .map_or_else(|| self.offset(at, true), |h| h.raw.start)
    }

    fn raw_range(&self, selection: Range<usize>) -> Range<usize> {
        if selection.is_empty() {
            let pos = self.cursor(selection.start);
            return pos..pos;
        }
        self.offset(selection.start, true)..self.offset(selection.end, false)
    }

    pub fn eol(&self) -> &'static str {
        if self
            .raw
            .split_once('\n')
            .is_some_and(|(first, _)| first.ends_with('\r'))
        {
            "\r\n"
        } else {
            "\n"
        }
    }

    pub fn replace(&self, selection: Range<usize>, input: &str) -> Patch {
        let mut bytes = self.raw_range(selection.clone());
        // ProseMirror link marks are non-inclusive at both boundaries. Only
        // insertion strictly inside the label inherits its destination.
        if selection.is_empty() && !input.is_empty() {
            for (link, _) in &self.links {
                if self.visible(link.start) == selection.start {
                    bytes = link.start..link.start;
                    break;
                }
                if self.visible(link.end) == selection.start {
                    bytes = link.end..link.end;
                    break;
                }
            }
        }
        if selection.is_empty()
            && self.cell(selection.start).is_none()
            && (input.starts_with(char::is_whitespace)
                || input
                    .split_terminator('\n')
                    .skip(1)
                    .any(|line| line.trim_matches([' ', '\t', '\r']).is_empty()))
        {
            // A plain keystroke at the end of a mark can extend that mark.
            // Whitespace must start after its closing delimiters.
            let first = self.hidden.partition_point(|h| h.raw.start < bytes.start);
            let end = self.hidden[first..]
                .iter()
                .take_while(|h| h.at == selection.start && h.boundary == Boundary::Close)
                .last()
                .map_or(bytes.start, |h| h.raw.end);
            if !self
                .wrappers
                .iter()
                .any(|w| w.content.start < end && end < w.content.end)
            {
                bytes = end..end;
            }
        }
        let task_needs_space = self.adjust_task_replacement(&selection, input, &mut bytes);
        let mut inserted = if input.contains(['\n', '\r', '|', '\\'])
            && self
                .cell(selection.start)
                .is_some_and(|i| bytes.end <= self.cells[i].bounds.end)
        {
            // A plain-text edit cannot add rows or columns to a GFM table.
            // Inside inline code only the pipe needs escaping.
            let code = self.styles.iter().any(|(range, marks)| {
                marks.code && range.start < bytes.start && bytes.end < range.end
            });
            let mut literal = String::with_capacity(input.len());
            let mut chars = input.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\r' => {
                        chars.next_if_eq(&'\n');
                        literal.push(' ');
                    }
                    '\n' => literal.push(' '),
                    '|' => literal.push_str("\\|"),
                    '\\' if !code => literal.push_str("\\\\"),
                    _ => literal.push(c),
                }
            }
            literal
        } else if input.contains('\n') {
            input.replace('\n', self.eol())
        } else {
            input.to_owned()
        };
        if task_needs_space {
            inserted.insert(0, ' ');
        }
        if !bytes.is_empty() {
            // Preserve a closing or opening token when a selection straddles
            // the end or beginning of a mark. Remove both for a deleted mark.
            let original = bytes.clone();
            for wrapper in self.wrappers.iter().rev() {
                let inner = &wrapper.content;
                let outer = &wrapper.raw;
                if bytes == *inner && input.is_empty() {
                    bytes = outer.clone();
                } else if original.start <= outer.start && inner.contains(&original.end) {
                    inserted.push_str(&self.raw[outer.start..inner.start]);
                } else if inner.contains(&original.start) && original.end >= outer.end {
                    if original.start == inner.start {
                        bytes.start = outer.start;
                    } else {
                        inserted.push_str(&self.raw[inner.end..outer.end]);
                    }
                }
            }
        }
        Patch { bytes, inserted }
    }

    fn format_fragment(&self, selection: Range<usize>, token: &str) -> Option<Patch> {
        if selection.is_empty() {
            return None;
        }
        let bytes = self.raw_range(selection);
        let text = &self.raw[bytes.clone()];
        if text.contains(['\n', '\r']) {
            return None;
        }
        for wrapper in &self.wrappers {
            if wrapper.content == bytes && &self.raw[wrapper.raw.start..bytes.start] == token {
                return Some(Patch {
                    bytes: wrapper.raw.clone(),
                    inserted: text.to_owned(),
                });
            }
        }
        Some(Patch {
            bytes,
            inserted: format!("{token}{text}{token}"),
        })
    }

    pub fn move_block(&self, pos: usize, down: bool) -> Option<(Patch, usize)> {
        let at = self.cursor(pos);
        let index = self
            .blocks
            .iter()
            .position(|r| r.start <= at && r.end >= at)?;
        self.drop_block(
            pos,
            if down {
                index + 2
            } else {
                index.checked_sub(1)?
            },
        )
    }

    pub fn block_ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.blocks
            .iter()
            .map(|b| self.visible(b.start)..self.visible(b.end))
    }

    // Drop into a gap between blocks, preserving the original whitespace
    // between positions and committing a single reversible edit.
    pub fn drop_block(&self, pos: usize, gap: usize) -> Option<(Patch, usize)> {
        let at = self.cursor(pos);
        let from = self
            .blocks
            .iter()
            .position(|r| r.start <= at && at <= r.end)?;
        let to = if gap > from { gap - 1 } else { gap };
        if from == to || to >= self.blocks.len() {
            return None;
        }
        let first = from.min(to);
        let last = from.max(to);
        let bytes = self.blocks[first].start..self.blocks[last].end;
        let mut order: Vec<_> = (first..=last).collect();
        if from < to {
            order.rotate_left(1);
        } else {
            order.rotate_right(1);
        }
        let mut inserted = String::with_capacity(bytes.len());
        let mut caret = bytes.start;
        for (slot, index) in (first..=last).zip(order) {
            if slot > first {
                inserted.push_str(
                    self.raw
                        .get(self.blocks[slot - 1].end..self.blocks[slot].start)?,
                );
            }
            if index == from {
                caret += inserted.len() + (at - self.blocks[index].start);
            }
            inserted.push_str(&self.raw[self.blocks[index].clone()]);
        }
        Some((Patch { bytes, inserted }, caret))
    }

    pub fn cell(&self, pos: usize) -> Option<usize> {
        let at = self.cursor(pos);
        self.cells
            .iter()
            .position(|c| c.bounds.start <= at && c.bounds.end >= at)
    }

    pub fn allows_reference(&self, range: Range<usize>) -> bool {
        let at = self.cursor(range.start);
        (self.cells.is_empty() || self.cell(range.start) == self.cell(range.end))
            && !self.code_blocks.iter().any(|r| r.contains(&at))
            && !self.links.iter().any(|(link, _)| {
                self.visible(link.start) < range.end && self.visible(link.end) > range.start
            })
    }

    pub fn starts_cell(&self, at: usize) -> bool {
        self.cell(at)
            .is_some_and(|id| self.visible(self.cells[id].content.start) == at)
    }

    pub fn split_reference(&self, at: usize) -> Option<Patch> {
        let pos = self.cursor(at);
        let (link, _) = self.links.iter().find(|(link, href)| {
            super::valid_reference(href)
                && self.visible(link.start) < at
                && at < self.visible(link.end)
        })?;
        if !self.raw[link.clone()].starts_with('[') {
            return None;
        }
        let inside = self
            .wrappers
            .iter()
            .filter(|w| w.content.start < pos && pos < w.content.end);
        let mut inserted = String::new();
        for w in inside.clone().rev() {
            inserted.push_str(&self.raw[w.content.end..w.raw.end]);
        }
        inserted.push_str(&self.eol().repeat(2));
        for w in inside {
            inserted.push_str(&self.raw[w.raw.start..w.content.start]);
        }
        Some(Patch {
            bytes: pos..pos,
            inserted,
        })
    }

    pub fn reference_links(&self) -> impl Iterator<Item = (Range<usize>, &str)> {
        self.links
            .iter()
            .map(|(r, href)| (self.visible(r.start)..self.visible(r.end), href.as_str()))
    }

    pub fn insert_reference(&self, range: Range<usize>, title: &str, href: &str) -> Patch {
        let in_cell = self.cell(range.start).is_some();
        let mut inserted = String::from("[@");
        for ch in title.chars() {
            if matches!(ch, '[' | ']' | '\\' | '*' | '`' | '~' | '<') || (ch == '|' && in_cell) {
                inserted.push('\\');
            }
            inserted.push(ch);
        }
        inserted.push_str("](");
        inserted.push_str(href);
        inserted.push_str(") ");
        Patch {
            bytes: self.raw_range(range),
            inserted,
        }
    }

    pub fn next_cell(&self, pos: usize, back: bool) -> Option<Range<usize>> {
        let index = self.cell(pos)?;
        let cell = &self
            .cells
            .get(if back {
                index.checked_sub(1)?
            } else {
                index + 1
            })?
            .content;
        if !self
            .tables
            .iter()
            .any(|table| table.raw.contains(&self.cursor(pos)) && table.raw.contains(&cell.start))
        {
            return None;
        }
        Some(self.visible(cell.start)..self.visible(cell.end))
    }

    pub fn runs(&self, text: &str, style: &TextStyle, p: Palette) -> Vec<TextRun> {
        let mut runs = Vec::new();
        let mut offset = 0;
        for (range, marks) in &self.styles {
            let start = self.visible(range.start).max(offset);
            let end = self.visible(range.end);
            if end <= start {
                continue;
            }
            if start > offset {
                runs.push(style.to_run(start - offset));
            }
            let mut run = style
                .clone()
                .highlight(highlight(*marks, p))
                .to_run(end - start);
            if marks.code {
                run.font.family = MONOSPACE.into();
            }
            runs.push(run);
            offset = end;
        }
        if offset < text.len() {
            runs.push(style.to_run(text.len() - offset));
        }
        runs
    }

    pub fn heading_scale(&self, at: usize) -> Option<f32> {
        let raw = self.cursor(at);
        let n = self
            .headings
            .partition_point(|(range, _)| range.start <= raw);
        let (heading, level) = self.headings.get(n.checked_sub(1)?)?;
        if !heading.contains(&raw) {
            return None;
        }
        match level {
            1 => Some(1.65),
            2 => Some(1.35),
            3 => Some(1.17),
            _ => None,
        }
    }
}
