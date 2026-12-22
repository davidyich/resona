use super::*;
use crate::markdown::{CellSelection, Grid, MAX_COLUMN, MIN_COLUMN};
use pulldown_cmark::Alignment;

struct Cell {
    bounds: Bounds<Pixels>,
    lines: Range<usize>,
}

impl Cell {
    fn fill_bounds(&self, shift: Point<Pixels>) -> Bounds<Pixels> {
        let inset = px(1.5);
        Bounds::new(
            self.bounds.origin + shift + point(inset, inset),
            size(
                self.bounds.size.width - inset * 2.,
                self.bounds.size.height - inset * 2.,
            ),
        )
    }
}

pub(super) struct Table {
    pub bounds: Bounds<Pixels>,
    index: usize,
    widths: Vec<u16>,
    cells: Vec<Cell>,
    scroll: Pixels,
}

pub(in crate::editor) struct Resize {
    pub table: usize,
    pub column: usize,
    pub widths: Vec<u16>,
    initial: u16,
    neighbour: Option<u16>,
    start: Pixels,
}

impl Resize {
    pub fn drag(&mut self, x: Pixels) -> bool {
        let value = self.initial as f32 + f32::from(x - self.start);
        let mut width = (value.round() as u16).clamp(MIN_COLUMN, MAX_COLUMN);
        // An internal handle redistributes space. Only the outer handle
        // changes the total width, so narrow windows keep the last cell.
        if let Some(neighbour) = self.neighbour {
            let total = self.initial + neighbour;
            width = width.clamp(total.saturating_sub(MAX_COLUMN), total - MIN_COLUMN);
            self.widths[self.column + 1] = total - width;
        }
        let changed = self.widths[self.column] != width;
        self.widths[self.column] = width;
        changed
    }

    pub fn changed(&self) -> bool {
        self.initial != self.widths[self.column]
    }
}

impl Table {
    // Each cell is shaped separately. Source offsets stay in reading order
    // while all cells on the same row share the tallest wrapped height.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn shape(
        grid: Grid<'_>,
        text: &str,
        runs: &[TextRun],
        projection: &Projection,
        window: &Window,
        font_size: Pixels,
        line_height: Pixels,
        top: Pixels,
        available: Pixels,
        drag: Option<&Resize>,
        paragraphs: &mut Vec<Paragraph>,
        lines: &mut Vec<Row>,
    ) -> Option<Self> {
        let count = grid.align.len();
        let widths = if let Some(resize) =
            drag.filter(|d| d.table == grid.index && d.widths.len() == count)
        {
            resize.widths.clone()
        } else if grid.widths.is_empty() {
            let width = ((f32::from(available) - 6.) / count as f32).floor() as u16;
            vec![width.clamp(MIN_COLUMN, MAX_COLUMN); count]
        } else {
            grid.widths.to_vec()
        };
        let leading = line_height + px(2.);
        let mut cells = Vec::<Cell>::with_capacity(grid.cells.len());
        let mut y = top;
        let mut run_index = 0;
        let mut run_start = 0;
        for row in grid.cells.chunks_exact(count) {
            let first = cells.len();
            let mut height = leading + px(12.);
            let mut left = px(0.);
            for (col, bytes) in row.iter().enumerate() {
                let width = px(widths[col] as f32);
                let start = projection.shaped(bytes.start);
                let end = projection.shaped(bytes.end);
                let mut styles = Vec::new();
                while let Some(run) = runs.get(run_index) {
                    let stop = run_start + run.len;
                    let len = end.min(stop).saturating_sub(start.max(run_start));
                    if len > 0 {
                        styles.push(TextRun { len, ..run.clone() });
                    }
                    if stop >= end {
                        break;
                    }
                    run_start = stop;
                    run_index += 1;
                }
                let inner = width - px(18.);
                let shaped = window
                    .text_system()
                    .shape_text(
                        text.get(start..end)?.to_owned().into(),
                        font_size,
                        &styles,
                        Some(inner),
                        None,
                    )
                    .ok()?
                    .into_iter()
                    .next()?;
                let first_row = lines.len();
                let mut offset = 0;
                let mut dy = px(6.);
                for boundary in shaped
                    .wrap_boundaries()
                    .iter()
                    .map(|b| shaped.runs()[b.run_ix].glyphs[b.glyph_ix].index)
                    .chain([shaped.len()])
                {
                    lines.push(Row {
                        line: paragraphs.len(),
                        start: start + offset,
                        end: start + boundary,
                        x: shaped.unwrapped_layout.x_for_index(offset),
                        y: y + dy,
                        height: leading,
                    });
                    dy += leading;
                    offset = boundary;
                }
                let extra = (inner - shaped.width()).max(px(0.));
                let inset = match grid.align[col] {
                    Alignment::Right => extra,
                    Alignment::Center => extra * 0.5,
                    _ => px(0.),
                };
                paragraphs.push(Paragraph {
                    shaped,
                    start,
                    first_row,
                    left: left + px(9.) + inset,
                });
                cells.push(Cell {
                    bounds: Bounds::new(point(left, y), size(width, px(0.))),
                    lines: first_row..lines.len(),
                });
                height = height.max(dy + px(6.));
                left += width;
            }
            for cell in &mut cells[first..] {
                cell.bounds.size.height = height;
            }
            y += height;
        }
        let width = cells.last()?.bounds.right();
        Some(Self {
            index: grid.index,
            widths,
            cells,
            bounds: Bounds::new(point(px(0.), top), size(width, y - top)),
            scroll: px(0.),
        })
    }

    fn contains_y(&self, y: Pixels) -> bool {
        self.bounds.top() <= y && y < self.bounds.bottom()
    }

    fn edge(&self, pos: Point<Pixels>) -> Option<usize> {
        self.cells
            .iter()
            .take(self.widths.len())
            .position(|cell| (cell.bounds.right() - self.scroll - pos.x).abs() <= px(4.))
    }

    fn max_scroll(&self, available: Pixels) -> Pixels {
        (self.bounds.size.width - available).max(px(0.))
    }
}

impl Layout {
    // Editable grids scroll independently in X inside a shared document.
    // Limit both snapshots to the visible rows so adjacent text stays sharp.
    #[cfg(feature = "dock-filter")]
    pub(super) fn table_fades(
        &self,
        visible: Bounds<Pixels>,
    ) -> impl Iterator<Item = (Bounds<Pixels>, f32)> + '_ {
        let view = self.viewport.intersect(&visible);
        self.grids.iter().flat_map(move |table| {
            let remaining = table.max_scroll(self.viewport.size.width) - table.scroll;
            let top = view.top().max(table.bounds.top() + self.shift.y);
            let bottom = view.bottom().min(table.bounds.bottom() + self.shift.y);
            [table.scroll, remaining]
                .into_iter()
                .enumerate()
                .filter_map(move |(i, overflow)| {
                    let width = overflow.min(px(14.)).min(self.viewport.size.width * 0.5);
                    if width < px(0.5) || bottom <= top {
                        return None;
                    }
                    let x = if i == 0 {
                        self.viewport.left()
                    } else {
                        self.viewport.right() - width
                    };
                    Some((
                        Bounds::new(point(x, top), size(width, bottom - top)),
                        204. + i as f32,
                    ))
                })
        })
    }

    pub(super) fn table_at_y(&self, y: Pixels) -> Option<&Table> {
        let i = self
            .grids
            .partition_point(|table| table.bounds.bottom() <= y);
        self.grids.get(i).filter(|table| table.contains_y(y))
    }

    pub(super) fn restore_table_scroll(&mut self, editor: &Editor, reveal: bool) {
        let width = self.viewport.size.width;
        for table in &mut self.grids {
            let scroll = editor
                .table_scroll
                .get(&table.index)
                .copied()
                .unwrap_or(px(0.));
            table.scroll = scroll.min(table.max_scroll(width));
        }
        if !reveal {
            return;
        }
        let caret = self.caret(editor.doc.selected.head);
        let y = caret.top() - self.shift.y;
        let i = self
            .grids
            .partition_point(|table| table.bounds.bottom() <= y);
        if let Some(table) = self.grids.get_mut(i).filter(|table| table.contains_y(y)) {
            let x = caret.left() - self.shift.x + table.scroll;
            table.scroll = table
                .scroll
                .min(x)
                .max(x + caret.size.width - width)
                .clamp(px(0.), table.max_scroll(width));
        }
    }

    pub(in crate::editor) fn table_scroll(&self) -> impl Iterator<Item = (usize, Pixels)> + '_ {
        self.grids
            .iter()
            .filter(|table| table.scroll > px(0.))
            .map(|table| (table.index, table.scroll))
    }

    pub(in crate::editor) fn scroll_table(
        &self,
        pos: Point<Pixels>,
        delta: Pixels,
        offsets: &std::collections::BTreeMap<usize, Pixels>,
    ) -> Option<(usize, Pixels)> {
        if !self.viewport.contains(&pos) || delta == px(0.) {
            return None;
        }
        let table = self.table_at_y(pos.y - self.shift.y)?;
        let current = offsets.get(&table.index).copied().unwrap_or(table.scroll);
        let scroll = (current - delta).clamp(px(0.), table.max_scroll(self.viewport.size.width));
        (scroll != current).then_some((table.index, scroll))
    }

    pub(super) fn table_offset(&self, y: Pixels) -> Pixels {
        self.table_at_y(y).map_or(px(0.), |table| table.scroll)
    }

    pub(in crate::editor) fn table_anchor(&self, at: usize) -> Option<Point<Pixels>> {
        let line = self.row_index(self.projection.shaped(at));
        let table = self.table_at_y(self.rows[line].y)?;
        Some(point(
            (table.bounds.right() + self.shift.x - table.scroll).min(self.viewport.right()),
            (table.bounds.top() + self.shift.y).max(self.viewport.top()),
        ))
    }

    pub(super) fn selected_cells(
        &self,
        rect: CellSelection,
    ) -> impl Iterator<Item = Bounds<Pixels>> {
        self.grids
            .iter()
            .find(|table| table.index == rect.table())
            .into_iter()
            .flat_map(move |table| {
                let shift = self.shift - point(table.scroll, px(0.));
                rect.indices(table.widths.len())
                    .filter_map(|index| table.cells.get(index))
                    .map(move |cell| cell.fill_bounds(shift))
            })
    }

    pub(in crate::editor) fn resize_at(&self, pos: Point<Pixels>) -> Option<Resize> {
        if !self.viewport.contains(&pos) {
            return None;
        }
        let table = self.table_at_y(pos.y - self.shift.y)?;
        let column = table.edge(pos - self.shift)?;
        Some(Resize {
            table: table.index,
            column,
            widths: table.widths.clone(),
            initial: table.widths[column],
            neighbour: table.widths.get(column + 1).copied(),
            start: pos.x,
        })
    }

    pub(in crate::editor) fn resize_cell(&self, at: usize, delta: Pixels) -> Option<Resize> {
        let line = self.row_index(self.projection.shaped(at));
        let grid = self.table_at_y(self.rows[line].y)?;
        let i = grid.cells.partition_point(|c| c.lines.end <= line);
        grid.cells.get(i)?;
        let column = i % grid.widths.len();
        let mut drag = Resize {
            table: grid.index,
            column,
            widths: grid.widths.clone(),
            initial: grid.widths[column],
            neighbour: grid.widths.get(column + 1).copied(),
            start: px(0.),
        };
        drag.drag(delta);
        drag.changed().then_some(drag)
    }

    pub(super) fn grid_hit(&self, local: Point<Pixels>) -> Option<usize> {
        let table = self.table_at_y(local.y)?;
        let i = table
            .cells
            .partition_point(|c| c.bounds.bottom() <= local.y);
        let row = &table.cells[i..i + table.widths.len()];
        let cell = row
            .iter()
            .find(|c| local.x + table.scroll < c.bounds.right())
            .or_else(|| row.last())?;
        let lines = &self.rows[cell.lines.clone()];
        Some(cell.lines.start + lines.partition_point(|r| r.y <= local.y).saturating_sub(1))
    }

    pub(super) fn grid_vertical(&self, row: usize, down: bool, x: Pixels) -> Option<usize> {
        let table = self.table_at_y(self.rows[row].y)?;
        let index = table.cells.partition_point(|c| c.lines.end <= row);
        let cell = table.cells.get(index)?;
        let inside = if down {
            (row + 1 < cell.lines.end).then_some(row + 1)
        } else {
            (row > cell.lines.start).then(|| row - 1)
        };
        if let Some(next) = inside {
            return Some(self.hit_row(next, x));
        }
        let count = table.widths.len();
        let adjacent = if down {
            table.cells.get(index + count).map(|c| c.lines.start)
        } else {
            index
                .checked_sub(count)
                .map(|i| table.cells[i].lines.end - 1)
        };
        if let Some(next) = adjacent {
            return Some(self.hit_row(next, x));
        }
        let edge = if down {
            cell.bounds.bottom()
        } else {
            cell.bounds.top()
        };
        let y = edge + if down { px(1.) } else { px(-1.) };
        Some(
            if self.rows[0].y <= y && y <= self.rows.last()?.y + self.rows.last()?.height {
                self.hit(self.shift + point(x, y))
            } else if down {
                self.projection.source(self.rows[row].end)
            } else {
                self.projection.source(self.rows[row].start)
            },
        )
    }

    pub(super) fn paint_grids(
        &self,
        editor: &Editor,
        visible: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let ink = window.text_style().color;
        for grid in &self.grids {
            let mut bounds = grid.bounds;
            let shift = self.shift - point(grid.scroll, px(0.));
            bounds.origin += shift;
            if !bounds.intersects(&visible) {
                continue;
            }
            let count = grid.widths.len();
            let first = grid
                .cells
                .partition_point(|cell| cell.bounds.bottom() + shift.y <= visible.top());
            for (index, row) in grid.cells[first..].chunks_exact(count).enumerate() {
                if row[0].bounds.top() + shift.y > visible.bottom() {
                    break;
                }
                for cell in row {
                    let rect = cell.fill_bounds(shift);
                    if !rect.intersects(&visible) {
                        continue;
                    }
                    window.paint_quad(
                        fill(
                            rect,
                            ink.opacity(if index == 0 && first == 0 { 0.08 } else { 0.04 }),
                        )
                        .corner_radii(px(5.)),
                    );
                }
            }
            for (i, cell) in grid.cells.iter().take(grid.widths.len()).enumerate() {
                let active = editor
                    .resizing
                    .as_ref()
                    .map(|d| (d.table, d.column))
                    .or(editor.hover_column)
                    == Some((grid.index, i));
                if active {
                    let x = shift.x + cell.bounds.right();
                    let rect = Bounds::new(
                        point(x - px(1.), bounds.top() + px(2.)),
                        size(px(2.), bounds.size.height - px(4.)),
                    );
                    window.paint_quad(fill(rect, self.palette.accent).corner_radii(px(1.)));
                }
            }
        }
    }
}
