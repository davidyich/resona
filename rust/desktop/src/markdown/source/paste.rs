//! Mirrors tableEditing.handlePaste and normalizeTableCells from beta.16.
//! Parse inert HTML, convert just the selected table, and replace it in one
//! source edit. No DOM, image loader or URL fetch is involved.
use super::{Alignment, Patch, Source};
use crate::markdown::document::valid_web_link;
use scraper::{ElementRef, Html};
use std::ops::Range;

const MAX_CELLS: usize = 100_000;
const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(crate) enum TablePaste<'a> {
    Html(&'a str),
    Text(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellSelection {
    table: usize,
    top: usize,
    left: usize,
    width: usize,
    height: usize,
}

impl CellSelection {
    pub fn table(self) -> usize {
        self.table
    }

    pub fn width(self) -> usize {
        self.width
    }

    pub fn indices(self, columns: usize) -> impl Iterator<Item = usize> {
        (self.top..self.top + self.height).flat_map(move |row| {
            (self.left..self.left + self.width).map(move |col| row * columns + col)
        })
    }
}

impl Source {
    pub fn cell_selection(&self, anchor: usize, head: usize) -> Option<CellSelection> {
        let a = self.cell(anchor)?;
        let b = self.cell(head)?;
        if a == b {
            return None;
        }
        let (index, table) = self.tables.iter().enumerate().find(|(_, table)| {
            table.top_level
                && table.first_cell <= a.min(b)
                && self.cells[a.max(b)].bounds.end <= table.raw.end
        })?;
        let columns = table.align.len();
        let a = a - table.first_cell;
        let b = b - table.first_cell;
        Some(CellSelection {
            table: index,
            top: a.min(b) / columns,
            left: (a % columns).min(b % columns),
            width: (a % columns).abs_diff(b % columns) + 1,
            height: (a / columns).abs_diff(b / columns) + 1,
        })
    }

    pub fn cell_ranges(&self, rect: CellSelection) -> impl Iterator<Item = Range<usize>> + '_ {
        let table = self.tables.get(rect.table);
        rect.indices(table.map_or(0, |t| t.align.len()))
            .filter_map(move |i| {
                let table = table?;
                let cell = self.cells.get(table.first_cell + i)?;
                (cell.bounds.end <= table.raw.end)
                    .then(|| self.visible(cell.content.start)..self.visible(cell.content.end))
            })
    }

    pub fn paste_table(
        &self,
        selection: Range<usize>,
        active: Option<CellSelection>,
        content: TablePaste<'_>,
    ) -> Option<(Patch, CellSelection)> {
        let first = self.cell(selection.start)?;
        let last = self.cell(selection.end)?;
        let (index, table) = self.tables.iter().enumerate().find(|(_, table)| {
            table.top_level
                && table.first_cell <= first
                && self.cells[last].bounds.end <= table.raw.end
        })?;
        let cells = self.table_cells(table)?;
        let grid = match content {
            TablePaste::Html(html) => Grid::parse(html)?,
            TablePaste::Text(text) if active.is_some() || first != last => {
                if text.len() > MAX_BYTES {
                    return None;
                }
                let text = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
                let text = escaped(&text);
                Grid {
                    width: 1,
                    rows: vec![vec![Slot {
                        text,
                        ..Slot::blank(false)
                    }]],
                }
            }
            TablePaste::Text(_) => return None,
        };
        let cols = table.align.len();
        let first = first.checked_sub(table.first_cell)?;
        let last = last.checked_sub(table.first_cell)?;
        let (top, a, b) = (first / cols, first % cols, last % cols);
        let rect = active.unwrap_or(CellSelection {
            table: index,
            top,
            left: a.min(b),
            width: if first == last {
                grid.width
            } else {
                a.abs_diff(b) + 1
            },
            height: if first == last {
                grid.rows.len()
            } else {
                last / cols - top + 1
            },
        });
        if rect.table != index {
            return None;
        }
        let width = cols.max(rect.left + rect.width);
        let height = (cells.len() / cols).max(rect.top + rect.height);
        if width.checked_mul(height)? > MAX_CELLS {
            return None;
        }
        let mut align = table.align.clone();
        align.resize(width, Alignment::None);
        let mut rows = Vec::with_capacity(height);
        let mut size = 0usize;
        for r in 0..height {
            let mut row = Vec::with_capacity(width);
            for (c, alignment) in align.iter_mut().enumerate() {
                let text = if (rect.top..rect.top + rect.height).contains(&r)
                    && (rect.left..rect.left + rect.width).contains(&c)
                {
                    // Repeated paste into a CellSelection tiles or clips the
                    // incoming block. Only a pasted header can change alignment.
                    let from = &grid.rows[(r - rect.top) % grid.rows.len()];
                    let slot = &from[(c - rect.left) % grid.width];
                    if slot.covered {
                        // GFM cannot represent spans. beta.16 writes each DOM
                        // cell once, omitting positions covered by a span.
                        continue;
                    }
                    if r == 0 && matches!(content, TablePaste::Html(_)) {
                        *alignment = slot.align;
                    }
                    slot.text.as_str()
                } else if c < cols {
                    cells.get(r * cols + c).copied().unwrap_or("")
                } else {
                    ""
                };
                size = size.checked_add(text.len() + 3)?;
                if size > MAX_BYTES {
                    return None;
                }
                row.push(text);
            }
            rows.push(row);
        }
        if rows.first()?.len() != width {
            // A merged header has fewer cells than its separator. Do not
            // create an invalid GFM table in the saved document.
            return None;
        }
        let mut inserted =
            Self::aligned_rows(&align, rows.iter().map(Vec::as_slice), size, self.eol())?;
        let mut bytes = table.raw.clone();
        if !table.widths.is_empty() && table.widths.len() != width {
            let mut widths = table.widths.clone();
            widths.resize(width, 120);
            inserted.insert_str(0, &super::super::columns::write(&widths, self.eol()));
            bytes.start = table.prefix.start;
        }
        Some((Patch { bytes, inserted }, rect))
    }
}

struct Grid {
    rows: Vec<Vec<Slot>>,
    width: usize,
}

struct Slot {
    text: String,
    align: Alignment,
    covered: bool,
}

impl Slot {
    fn blank(covered: bool) -> Self {
        Self {
            text: String::new(),
            align: Alignment::None,
            covered,
        }
    }
}

impl Grid {
    fn parse(html: &str) -> Option<Self> {
        if html.len() > MAX_BYTES {
            return None;
        }
        // CF_HTML fragments from spreadsheets may omit the outer table.
        let html = html.trim_start();
        let tag = html
            .strip_prefix('<')
            .unwrap_or("")
            .split(['>', ' ', '\r', '\n', '\t'])
            .next()?;
        let wrapped;
        let html = match tag.to_ascii_lowercase().as_str() {
            "tr" | "tbody" | "thead" | "tfoot" => {
                wrapped = format!("<table>{html}</table>");
                &wrapped
            }
            "td" | "th" => {
                wrapped = format!("<table><tr>{html}</tr></table>");
                &wrapped
            }
            _ => html,
        };
        let doc = Html::parse_fragment(html);
        let mut tables = doc
            .root_element()
            .descendent_elements()
            .filter(|e| e.value().name() == "table");
        let table = tables.next()?;
        if tables.next().is_some() {
            return None;
        }
        let mut grid = Grid {
            rows: Vec::new(),
            width: 0,
        };
        for (r, tr) in table
            .descendent_elements()
            .filter(|e| e.value().name() == "tr")
            .enumerate()
        {
            let mut c = 0;
            for td in tr
                .child_elements()
                .filter(|td| matches!(td.value().name(), "td" | "th"))
            {
                let span = |name| {
                    td.attr(name)
                        .unwrap_or("1")
                        .parse::<usize>()
                        .ok()
                        .map(|n| n.max(1))
                };
                let height = span("rowspan")?;
                let width = span("colspan")?;
                if let Some(row) = grid.rows.get(r) {
                    while row.get(c).is_some_and(|s| s.covered) {
                        c += 1;
                    }
                }
                let right = c.checked_add(width)?;
                let bottom = r.checked_add(height)?;
                grid.width = grid.width.max(right);
                if grid.width.checked_mul(grid.rows.len().max(bottom))? > MAX_CELLS {
                    return None;
                }
                if grid.rows.len() < bottom {
                    grid.rows.resize_with(bottom, Vec::new);
                }
                for row in &mut grid.rows[r..bottom] {
                    if row.len() < right {
                        row.resize_with(right, || Slot::blank(false));
                    }
                    for slot in &mut row[c..right] {
                        if slot.covered {
                            return None;
                        }
                        slot.covered = true;
                    }
                }
                let text = inline(td, 0)?;
                let style = css(td, "text-align").unwrap_or("");
                let align = match style.to_ascii_lowercase().as_str() {
                    "center" => Alignment::Center,
                    "right" => Alignment::Right,
                    "left" => Alignment::Left,
                    _ => Alignment::None,
                };
                grid.rows[r][c] = Slot {
                    text: text.trim().to_owned(),
                    align,
                    covered: false,
                };
                c = right;
            }
        }
        for row in &mut grid.rows {
            row.resize_with(grid.width, || Slot::blank(false));
        }
        (grid.width != 0).then_some(grid)
    }
}

fn css<'a>(element: ElementRef<'a>, name: &str) -> Option<&'a str> {
    element
        .attr("style")?
        .split(';')
        .rev()
        .filter_map(|s| s.split_once(':'))
        .find_map(|(key, value)| key.trim().eq_ignore_ascii_case(name).then(|| value.trim()))
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '|' | '\\' | '*' | '`' | '[' | ']' | '<' | '~') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn inline(parent: ElementRef<'_>, depth: usize) -> Option<String> {
    if depth > 64 {
        return None;
    }
    let mut out = String::new();
    for child in parent.children() {
        if let Some(text) = child.value().as_text() {
            for ch in escaped(text).chars() {
                if ch.is_ascii_whitespace() {
                    if !out.ends_with(' ') {
                        out.push(' ');
                    }
                } else {
                    out.push(ch);
                }
            }
            continue;
        }
        let Some(el) = ElementRef::wrap(child) else {
            continue;
        };
        let tag = el.value().name();
        match tag {
            "script" | "style" | "template" | "noscript" | "iframe" | "object" => continue,
            "br" => {
                out.push(' ');
                continue;
            }
            "code" => {
                let text = el
                    .text()
                    .collect::<String>()
                    .replace(['\n', '\r'], " ")
                    .replace('|', "\\|");
                let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(longest + 1);
                let pad = if text.starts_with('`') || text.ends_with('`') {
                    " "
                } else {
                    ""
                };
                out.push_str(&format!("{fence}{pad}{text}{pad}{fence}"));
                continue;
            }
            "img" => {
                if let Some(alt) = el.attr("alt") {
                    out.push_str(&escaped(&alt.replace(['\n', '\r'], " ")));
                }
                continue;
            }
            _ => (),
        }
        let text = inline(el, depth + 1)?;
        let inner = text.trim();
        if (text.starts_with(' ') || matches!(tag, "p" | "div")) && !out.ends_with(' ') {
            out.push(' ');
        }
        if !inner.is_empty() {
            let weight = css(el, "font-weight").unwrap_or("");
            let bold = tag == "strong"
                || (tag == "b" && weight != "normal")
                || weight == "bold"
                || weight.parse::<u16>().is_ok_and(|n| n >= 500);
            let italic = matches!(tag, "em" | "i") || css(el, "font-style") == Some("italic");
            let strike = matches!(tag, "del" | "s" | "strike");
            let (bold, italic, strike) = (
                if bold { "**" } else { "" },
                if italic { "*" } else { "" },
                if strike { "~~" } else { "" },
            );
            let marked = format!("{italic}{bold}{strike}{inner}{strike}{bold}{italic}");
            let link = match tag {
                "a" => el.attr("href").zip(Some(el.attr("title").unwrap_or(""))),
                "span" => el
                    .attr("data-note-href")
                    .zip(Some(el.attr("data-note-title").unwrap_or(""))),
                _ => None,
            };
            if let Some((href, title)) = link.filter(|(url, _)| {
                valid_web_link(url)
                    || url
                        .strip_prefix("#resona-entry-")
                        .or_else(|| url.strip_prefix("#resona-object-"))
                        .is_some_and(|id| {
                            !id.is_empty()
                                && id
                                    .bytes()
                                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                        })
            }) {
                let href = href
                    .replace('&', "\\&")
                    .replace('|', "\\|")
                    .replace('(', "\\(")
                    .replace(')', "\\)");
                let title = title
                    .replace(['\n', '\r'], " ")
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('|', "\\|");
                let suffix = if title.is_empty() {
                    String::new()
                } else {
                    format!(" \"{title}\"")
                };
                out.push_str(&format!("[{marked}]({href}{suffix})"));
            } else {
                out.push_str(&marked);
            }
        }
        if text.ends_with(' ') && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    Some(out)
}
