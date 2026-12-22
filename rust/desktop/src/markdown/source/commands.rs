use super::{Patch, Source};
use pulldown_cmark::Alignment;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Command {
    Mark(&'static str),
    TaskList,
    Heading(usize),
    Insert(&'static str),
    Adjacent { above: bool, template: &'static str },
    Above,
    Below,
    Duplicate,
    Delete,
    AddRow,
    AddColumn,
    DeleteRow,
    DeleteColumn,
    DeleteTable,
}

impl Source {
    fn block(&self, pos: usize) -> Option<Range<usize>> {
        let at = self.cursor(pos);
        self.blocks
            .iter()
            .find(|r| r.start <= at && r.end >= at)
            .cloned()
    }

    pub fn block_start(&self, pos: usize) -> Option<usize> {
        self.block(pos).map(|r| self.visible(r.start))
    }

    fn heading(&self, pos: usize, level: usize) -> Option<Patch> {
        let bytes = self.block(pos)?;
        let mut content = &self.raw[bytes.clone()];
        if self.headings.iter().any(|(r, _)| bytes.contains(&r.start)) {
            if content.trim_start().starts_with('#') {
                content = content.trim_start().trim_start_matches('#').trim_start();
            } else if let Some((heading, _)) = content.rsplit_once('\n') {
                content = heading.trim_end_matches('\r');
            }
        } else if content.contains('\n') {
            return None;
        }
        let prefix = if level == 0 {
            String::new()
        } else {
            format!("{} ", "#".repeat(level))
        };
        Some(Patch {
            bytes,
            inserted: format!("{prefix}{content}"),
        })
    }

    fn table_edit(&self, pos: usize, command: Command) -> Option<(Patch, usize)> {
        use Command::*;
        let cell = self.cell(pos)?;
        let table = self
            .tables
            .iter()
            .find(|t| t.raw.contains(&self.cursor(pos)))?;
        let bytes = table.prefix.start..table.raw.end;
        let mut widths = table.widths.clone();
        let mut align = table.align.clone();
        let cols = align.len();
        let cells = self.table_cells(table)?;
        let index = cell.checked_sub(table.first_cell)?;
        let mut r = index / cols;
        let mut c = index % cols;
        let mut rows = cells
            .chunks_exact(cols)
            .map(|cells| cells.to_vec())
            .collect::<Vec<_>>();
        if r >= rows.len() {
            return None;
        }
        if command == DeleteTable
            || (command == DeleteRow && rows.len() == 1)
            || (command == DeleteColumn && cols == 1)
        {
            let caret = bytes.start;
            return Some((
                Patch {
                    bytes,
                    inserted: String::new(),
                },
                caret,
            ));
        }
        match command {
            AddRow => rows.insert(r + 1, vec![""; cols]),
            AddColumn => {
                if !widths.is_empty() {
                    widths.insert(c + 1, widths[c]);
                }
                align.insert(c + 1, Alignment::None);
                for row in &mut rows {
                    row.insert(c + 1, "");
                }
            }
            DeleteRow => {
                rows.remove(r);
                r = r.min(rows.len() - 1);
            }
            DeleteColumn => {
                if !widths.is_empty() {
                    widths.remove(c);
                }
                align.remove(c);
                for row in &mut rows {
                    row.remove(c);
                }
                c = c.min(align.len() - 1);
            }
            _ => return None,
        }
        let eol = self.eol();
        let mut inserted = super::super::columns::write(&widths, eol);
        let mut caret = bytes.start;
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                inserted.push_str(eol);
            }
            inserted.push('|');
            for (j, text) in row.iter().enumerate() {
                inserted.push(' ');
                if i == r && j == c {
                    caret = bytes.start + inserted.len();
                }
                inserted.push_str(text);
                inserted.push_str(" |");
            }
            if i == 0 {
                inserted.push_str(eol);
                inserted.push('|');
                for alignment in &align {
                    inserted.push_str(match alignment {
                        Alignment::Left => " :--- |",
                        Alignment::Center => " :---: |",
                        Alignment::Right => " ---: |",
                        Alignment::None => " --- |",
                    });
                }
            }
        }
        Some((Patch { bytes, inserted }, caret))
    }

    pub fn command(&self, selection: Range<usize>, cmd: Command) -> Option<(Patch, Option<usize>)> {
        use Command::*;
        let pos = selection.start;
        match cmd {
            Mark(token) => Some((self.format(selection, token)?, None)),
            TaskList => self.format_task(pos),
            Heading(level) => Some((self.heading(pos, level)?, None)),
            Insert(block)
            | Adjacent {
                template: block, ..
            } => {
                let bytes = self.raw_range(selection);
                let inserted = block.replace('\n', self.eol());
                let offset = match block {
                    "|  |  |\n| --- | --- |\n|  |  |" => 2,
                    "```\n\n```" => 3 + self.eol().len(),
                    _ => inserted.len(),
                };
                if let Adjacent { above, .. } = cmd {
                    let block = self.block(pos)?;
                    let gap = self.eol().repeat(2);
                    let (at, caret, inserted) = if above {
                        (
                            block.start,
                            block.start + offset,
                            format!("{inserted}{gap}"),
                        )
                    } else {
                        (
                            block.end,
                            block.end + gap.len() + offset,
                            format!("{gap}{inserted}"),
                        )
                    };
                    return Some((
                        Patch {
                            bytes: at..at,
                            inserted,
                        },
                        Some(caret),
                    ));
                }
                let caret = bytes.start + offset;
                Some((Patch { bytes, inserted }, Some(caret)))
            }
            Above | Below => None,
            Duplicate | Delete => {
                let block = self.block(pos)?;
                let gap = self.eol().repeat(2);
                let (bytes, inserted, caret) = match cmd {
                    Duplicate => (
                        block.end..block.end,
                        format!("{gap}{}", &self.raw[block.clone()]),
                        block.end + gap.len(),
                    ),
                    _ => {
                        let before = self.raw[..block.start].ends_with(&gap);
                        let after = self.raw[block.end..].starts_with(&gap);
                        let start = if before && !after {
                            block.start - gap.len()
                        } else {
                            block.start
                        };
                        let end = if after {
                            block.end + gap.len()
                        } else {
                            block.end
                        };
                        (start..end, String::new(), start)
                    }
                };
                Some((Patch { bytes, inserted }, Some(caret)))
            }
            _ => self
                .table_edit(pos, cmd)
                .map(|(patch, at)| (patch, Some(at))),
        }
    }
}
