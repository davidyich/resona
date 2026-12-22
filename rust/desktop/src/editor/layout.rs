use gpui::{
    App, Bounds, Pixels, Point, SharedString, TextAlign, TextRun, Window, WrappedLine, fill, point,
    px, size,
};
use std::ops::Range;

use super::Editor;
use crate::style::Palette;
mod grid;
mod tasks;
pub(super) use grid::Resize;
use tasks::TASK_GUTTER;

pub(super) fn wrap_width(width: Pixels) -> Pixels {
    (width - px(2.)).max(px(1.))
}

struct Row {
    line: usize,
    start: usize,
    end: usize,
    x: Pixels,
    y: Pixels,
    height: Pixels,
}

struct Paragraph {
    shaped: WrappedLine,
    start: usize,
    first_row: usize,
    left: Pixels,
}

// Spaces reserve the non-editable icon and padding in the shaper only.
// The IME, Markdown source map, history and live UTF-16 ranges never see them.
struct Gap {
    at: usize,
    start: usize,
    end: usize,
    leading: bool,
}

const MASK_GLYPH: &str = "•";

#[derive(Default)]
struct Projection {
    gaps: Vec<Gap>,
    // Each bullet boundary points to a source UTF-8 boundary, including the end.
    mask_boundaries: Option<Vec<usize>>,
}

impl Projection {
    fn masked(source: &str) -> (SharedString, Self) {
        let boundaries: Vec<_> = source
            .char_indices()
            .map(|(byte, _)| byte)
            .chain([source.len()])
            .collect();
        let bullets = MASK_GLYPH.repeat(boundaries.len() - 1);
        (
            bullets.into(),
            Self {
                mask_boundaries: Some(boundaries),
                ..Self::default()
            },
        )
    }

    fn shaped(&self, byte: usize) -> usize {
        if let Some(boundaries) = &self.mask_boundaries {
            let glyph = boundaries.partition_point(|&b| b <= byte) - 1;
            return glyph * MASK_GLYPH.len();
        }
        let n = self
            .gaps
            .partition_point(|g| g.at < byte || (g.at == byte && !g.leading));
        if n == 0 {
            return byte;
        }
        let gap = &self.gaps[n - 1];
        byte + (gap.end - gap.at)
    }

    fn source(&self, byte: usize) -> usize {
        if let Some(boundaries) = &self.mask_boundaries {
            return boundaries[(byte / MASK_GLYPH.len()).min(boundaries.len() - 1)];
        }
        let n = self.gaps.partition_point(|g| g.start <= byte);
        if n == 0 {
            return byte;
        }
        let gap = &self.gaps[n - 1];
        gap.at + byte.saturating_sub(gap.end)
    }

    fn shape_references(
        &mut self,
        editor: &Editor,
        text: &mut SharedString,
        runs: &mut Vec<TextRun>,
        window: &Window,
        font_size: Pixels,
        palette: Palette,
    ) {
        if editor.sensitive || editor.refs.is_none() || runs.is_empty() {
            return;
        }
        let mut links = editor.resolved_links().peekable();
        if links.peek().is_none() {
            return;
        }
        let system = window.text_system();
        let face = system.resolve_font(&runs[0].font);
        let space = system
            .advance(face, font_size, '\u{a0}')
            .map_or(px(4.), |s| s.width.max(px(1.)));
        let gap = |width| "\u{a0}".repeat(((px(width) / space).round() as usize).max(1));
        let before = gap(23.);
        let after = gap(5.);
        let mut display = String::with_capacity(text.len());
        let mut out = Vec::new();
        let mut pos = 0;
        for run in runs.iter() {
            let end = pos + run.len;
            while pos < end {
                let Some((link, _)) = links.peek() else {
                    display.push_str(&text[pos..end]);
                    out.push(TextRun {
                        len: end - pos,
                        ..run.clone()
                    });
                    pos = end;
                    break;
                };
                if pos < link.start {
                    let stop = link.start.min(end);
                    display.push_str(&text[pos..stop]);
                    out.push(TextRun {
                        len: stop - pos,
                        ..run.clone()
                    });
                    pos = stop;
                    continue;
                }
                if pos >= link.end {
                    links.next();
                    continue;
                }
                let start = display.len();
                if pos == link.start {
                    display.push_str(&before);
                    self.gaps.push(Gap {
                        at: pos,
                        start,
                        end: display.len(),
                        leading: true,
                    });
                }
                let stop = link.end.min(end);
                // B3 lays out a reference as inline-flex. Keep a multi-word
                // title on a single line when it fits. NBSP is display-only,
                // so the extra UTF-8 byte has to be projected out as well.
                let part_start = pos;
                for (relative, _) in text[part_start..stop].match_indices(' ') {
                    let space_at = part_start + relative;
                    display.push_str(&text[pos..space_at]);
                    display.push('\u{a0}');
                    pos = space_at + 1;
                    self.gaps.push(Gap {
                        at: pos,
                        start: display.len() - 1,
                        end: display.len(),
                        leading: false,
                    });
                }
                display.push_str(&text[pos..stop]);
                pos = stop;
                if pos == link.end {
                    let start = display.len();
                    display.push_str(&after);
                    self.gaps.push(Gap {
                        at: pos,
                        start,
                        end: display.len(),
                        leading: false,
                    });
                    links.next();
                }
                out.push(TextRun {
                    len: display.len() - start,
                    color: palette.accent,
                    underline: None,
                    ..run.clone()
                });
            }
        }
        *text = display.into();
        *runs = out;
    }
}

// The same shaped glyphs drive drawing, mouse hit testing, vertical movement,
// selection fragments and the IME candidate window.
pub(super) struct Layout {
    projection: Projection,
    palette: Palette,
    viewport: Bounds<Pixels>,
    paragraphs: Vec<Paragraph>,
    rows: Vec<Row>,
    grids: Vec<grid::Table>,
    tasks: Vec<tasks::TaskRow>,
    shift: Point<Pixels>,
    pub max_scroll: Point<Pixels>,
    content_size: gpui::Size<Pixels>,
}

impl Layout {
    pub(super) fn has_grids(&self) -> bool {
        !self.grids.is_empty()
    }
    pub fn single_row(&self) -> bool {
        self.rows.len() <= 1
    }

    pub fn shape(editor: &Editor, viewport: Bounds<Pixels>, window: &Window) -> Option<Self> {
        Self::shape_styled(editor, viewport, window, &window.text_style())
    }

    pub(super) fn shape_styled(
        editor: &Editor,
        viewport: Bounds<Pixels>,
        window: &Window,
        style: &gpui::TextStyle,
    ) -> Option<Self> {
        let line_height = style.line_height_in_pixels(window.rem_size());
        let font_size = style.font_size.to_pixels(window.rem_size());
        let md = editor.doc.source.as_ref().filter(|_| !editor.sensitive);
        let mut tasks = md.iter().flat_map(|md| md.tasks()).peekable();
        let (mut text, mut projection) = if editor.sensitive {
            Projection::masked(&editor.doc.text)
        } else {
            (editor.doc.text.clone().into(), Projection::default())
        };
        let mut run = style.to_run(text.len());
        if text.is_empty() && tasks.peek().is_none() {
            text = editor.placeholder_text();
            run.color = style.color.opacity(0.65);
            run.len = text.len();
        }
        let wrap = editor.multiline.then_some(wrap_width(viewport.size.width));
        let palette = editor
            .refs
            .as_ref()
            .and_then(|r| r.palette)
            .unwrap_or_else(|| Palette::new(style.color.l > 0.5));
        let mut runs = if let Some(md) = md.filter(|_| !editor.doc.text.is_empty()) {
            md.runs(&editor.doc.text, style, palette)
        } else {
            vec![run]
        };
        projection.shape_references(editor, &mut text, &mut runs, window, font_size, palette);
        let lines = window
            .text_system()
            .shape_text(text.clone(), font_size, &runs, wrap, None)
            .ok()?;
        let mut paragraphs = Vec::with_capacity(lines.len());
        let mut rows = vec![];
        let mut start = 0;
        let mut width = px(0.);
        let mut height = px(0.);
        let mut run_index = 0;
        let mut run_start = 0;
        let mut grids = Vec::new();
        let mut task_rows = Vec::new();
        let mut tables = md.iter().flat_map(|md| md.grids()).peekable();
        let mut skip_to = 0;
        for mut shaped in lines {
            let next = start + shaped.len() + 1;
            if start < skip_to {
                start = next;
                continue;
            }
            if tables
                .peek()
                .is_some_and(|grid| projection.shaped(grid.range.start) < next)
            {
                let grid = tables.next()?;
                skip_to = projection.shaped(grid.range.end);
                let table = grid::Table::shape(
                    grid,
                    &text,
                    &runs,
                    &projection,
                    window,
                    font_size,
                    line_height,
                    height,
                    viewport.size.width,
                    editor.resizing.as_ref(),
                    &mut paragraphs,
                    &mut rows,
                )?;
                height = table.bounds.bottom();
                grids.push(table);
                start = next;
                continue;
            }
            let line = paragraphs.len();
            let task = tasks.next_if(|task| projection.shaped(task.body.start) < next);
            let left = if task.is_some() { TASK_GUTTER } else { px(0.) };
            let document = editor.document_scroll.is_some();
            let heading = md.and_then(|md| md.heading_scale(projection.source(start)));
            if (heading.is_some() || task.is_some()) && !shaped.text.is_empty() {
                let mut line_runs = Vec::new();
                while let Some(run) = runs.get(run_index) {
                    let from = run_start.max(start);
                    let end = run_start + run.len;
                    let to = end.min(start + shaped.len());
                    if to > from {
                        line_runs.push(TextRun {
                            len: to - from,
                            ..run.clone()
                        });
                    }
                    if end >= start + shaped.len() {
                        break;
                    }
                    run_index += 1;
                    run_start = end;
                }
                shaped = window
                    .text_system()
                    .shape_text(
                        shaped.text.clone(),
                        if document {
                            font_size
                        } else {
                            font_size * heading.unwrap_or(1.)
                        },
                        &line_runs,
                        wrap.map(|width| (width - left).max(px(1.))),
                        None,
                    )
                    .ok()?
                    .into_iter()
                    .next()?;
            }
            let first_row = rows.len();
            // The B3 reference chip adds 1px above and below its text. A
            // GPUI WrappedLine has one leading for all of its continuations.
            let first_gap = projection.gaps.partition_point(|gap| gap.start < start);
            // Markdown keeps the source newline for caret movement. Match
            // the reading view's block spacing without changing source offsets.
            let row_height = if document
                && shaped.text.is_empty()
                && start > 0
                && next < text.len()
                && text.as_bytes()[next] != b'\n'
            {
                if paragraphs.last().is_some_and(|p| {
                    md.and_then(|md| md.heading_scale(projection.source(p.start)))
                        .is_some()
                }) {
                    px(8.)
                } else {
                    px(12.)
                }
            } else if document && heading.is_some() {
                px(24.)
            } else if projection
                .gaps
                .get(first_gap)
                .is_some_and(|g| g.start < start + shaped.len())
            {
                line_height + px(2.)
            } else {
                line_height
            };
            if let Some(task) = task {
                task_rows.push(tasks::TaskRow {
                    index: projection.shaped(task.body.start),
                    row: first_row,
                    task,
                });
            }
            let mut offset = 0;
            width = width.max(left + shaped.width());
            for end in shaped
                .wrap_boundaries()
                .iter()
                .map(|b| shaped.runs()[b.run_ix].glyphs[b.glyph_ix].index)
                .chain([shaped.len()])
            {
                rows.push(Row {
                    line,
                    start: start + offset,
                    end: start + end,
                    x: shaped.unwrapped_layout.x_for_index(offset),
                    y: height,
                    height: row_height,
                });
                height += row_height;
                offset = end;
            }
            paragraphs.push(Paragraph {
                shaped,
                start,
                first_row,
                left,
            });
            start = next;
        }
        if rows.is_empty() {
            return None;
        }
        let mut layout = Self {
            projection,
            palette,
            viewport,
            paragraphs,
            rows,
            grids,
            tasks: task_rows,
            shift: viewport.origin,
            max_scroll: Point::default(),
            content_size: size(width + px(2.), height),
        };
        layout.place(editor, viewport, line_height);
        Some(layout)
    }

    pub(super) fn height(&self) -> Pixels {
        self.content_size.height
    }

    pub(super) fn width(&self) -> Pixels {
        self.viewport.size.width
    }

    pub(super) fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.viewport
    }

    pub(super) fn place(&mut self, editor: &Editor, viewport: Bounds<Pixels>, line_height: Pixels) {
        self.viewport = viewport;
        let max_scroll = point(
            (self.content_size.width - viewport.size.width).max(px(0.)),
            (self.content_size.height - viewport.size.height).max(px(0.)),
        );
        self.max_scroll = max_scroll;
        let mut shift = viewport.origin;
        if !editor.multiline || (editor.search && self.rows.len() == 1) {
            shift.y += (viewport.size.height - line_height).max(px(0.)) / 2.;
        }
        self.shift = shift;
        let mut scroll = editor.scroll;
        let reveal = editor.reveal
            || editor
                .layout
                .as_ref()
                .is_some_and(|l| l.viewport.size != viewport.size);
        self.restore_table_scroll(editor, reveal && editor.resizing.is_none());
        if reveal && editor.resizing.is_none() {
            let bounds = self.caret(editor.doc.selected.head);
            let caret = bounds.origin - shift;
            scroll.x = scroll
                .x
                .min(caret.x)
                .max(caret.x + px(2.) - viewport.size.width);
            scroll.y = scroll
                .y
                .min(caret.y)
                .max(caret.y + bounds.size.height - viewport.size.height);
        }
        scroll.x = scroll.x.clamp(px(0.), max_scroll.x);
        scroll.y = scroll.y.clamp(px(0.), max_scroll.y);
        self.shift -= scroll;
    }

    pub fn scroll(&self) -> Point<Pixels> {
        let offset = self.viewport.origin - self.shift;
        point(offset.x, offset.y.max(px(0.)))
    }

    #[cfg(all(test, windows))]
    pub(super) fn dimensions(&self) -> (Bounds<Pixels>, usize, Pixels) {
        (self.viewport, self.rows.len(), self.rows[0].height)
    }

    fn row_index(&self, index: usize) -> usize {
        self.rows
            .partition_point(|row| row.start <= index)
            .saturating_sub(1)
    }

    fn at(&self, row: usize, offset: usize) -> Point<Pixels> {
        let data = &self.rows[row];
        let p = &self.paragraphs[data.line];
        let local = offset.clamp(data.start, data.end) - p.start;
        self.shift
            + point(
                p.left + p.shaped.unwrapped_layout.x_for_index(local)
                    - data.x
                    - self.table_offset(data.y),
                data.y,
            )
    }

    pub fn hit(&self, pos: Point<Pixels>) -> usize {
        let local = pos - self.shift;
        let k = self.grid_hit(local).unwrap_or_else(|| {
            self.rows
                .partition_point(|r| r.y <= local.y)
                .saturating_sub(1)
        });
        self.hit_row(k, local.x)
    }

    fn hit_row(&self, k: usize, x: Pixels) -> usize {
        let row = &self.rows[k];
        let p = &self.paragraphs[row.line];
        let x = x + self.table_offset(row.y) - p.left + row.x;
        let line = &p.shaped.unwrapped_layout;
        // GPUI returns line.len for every point beyond the last glyph origin.
        // Keep the left half of a trailing space on the preceding link edge.
        let mut local_index = line.closest_index_for_x(x);
        if local_index == line.len
            && let Some(last) = line.runs.iter().rev().find_map(|run| run.glyphs.last())
            && x < (last.position.x + line.width) / 2.
        {
            local_index = last.index;
        }
        let index = p.start + local_index;
        self.projection.source(index.clamp(row.start, row.end))
    }

    pub fn vertical(&self, index: usize, down: bool, column: &mut Option<Pixels>) -> usize {
        let index = self.projection.shaped(index);
        let row = self.row_index(index);
        let here = self.at(row, index);
        let x = *column.get_or_insert(here.x - self.shift.x);
        if let Some(next) = self.grid_vertical(row, down, x) {
            return next;
        }
        if !down && row == 0 {
            return 0;
        }
        if down && row + 1 == self.rows.len() {
            return self.projection.source(self.rows[row].end);
        }
        let next = &self.rows[if down { row + 1 } else { row - 1 }];
        let y = self.shift.y + next.y + next.height * 0.5;
        self.hit(point(self.shift.x + x, y))
    }

    pub fn edges(&self, index: usize) -> Range<usize> {
        let row = &self.rows[self.row_index(self.projection.shaped(index))];
        self.projection.source(row.start)..self.projection.source(row.end)
    }

    pub(super) fn caret(&self, index: usize) -> Bounds<Pixels> {
        let index = self.projection.shaped(index);
        let row = self.row_index(index);
        Bounds::new(self.at(row, index), size(px(1.5), self.rows[row].height))
    }

    pub fn local_caret(&self, index: usize) -> Bounds<Pixels> {
        let mut rect = self.caret(index);
        rect.origin -= self.viewport.origin;
        rect
    }

    pub fn fragments(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        if range.is_empty() {
            return vec![self.caret(range.start)];
        }
        let range = self.projection.shaped(range.start)..self.projection.shaped(range.end);
        let mut fragments = Vec::new();
        for i in self.row_index(range.start)..=self.row_index(range.end) {
            let row = &self.rows[i];
            if range.end <= row.start {
                break;
            }
            let start = self.at(i, range.start);
            let end = self.at(i, range.end);
            fragments.push(Bounds::new(
                start,
                size((end.x - start.x).max(px(2.)), row.height),
            ));
        }
        fragments
    }

    pub fn paint(&self, editor: &Editor, window: &mut Window, cx: &mut App) {
        let focused = editor.focus.is_focused(window);
        let visible = window.content_mask().bounds;
        // Text editors scroll their shaped lines directly, outside GPUI's
        // scrollable Div. Mask only the painted text, keeping the caret sharp.
        #[cfg(feature = "dock-filter")]
        let bands = {
            let scroll = self.scroll().y;
            let limit = px(14.).min(self.viewport.size.height * 0.5);
            let mut bands = Vec::new();
            for (ix, height) in [scroll, self.max_scroll.y - scroll].into_iter().enumerate() {
                if height < px(0.5) {
                    continue;
                }
                let mut rect = self.viewport;
                rect.size.height = height.min(limit);
                if ix == 1 {
                    rect.origin.y = self.viewport.bottom() - rect.size.height;
                }
                bands.push((rect, 202. + ix as f32));
            }
            bands.extend(self.table_fades(visible));
            for &(rect, _) in &bands {
                window.paint_quad(fill(
                    rect,
                    crate::style::backdrop(201., gpui::black().opacity(0.001)),
                ));
            }
            bands
        };
        let ink = window.text_style().color;
        self.paint_grids(editor, visible, window);
        if !self.projection.gaps.is_empty() {
            let accent = self.palette.accent;
            for (range, item) in editor.resolved_links() {
                for (i, rect) in self.fragments(range).into_iter().enumerate() {
                    if !rect.intersects(&visible) {
                        continue;
                    }
                    window.paint_quad(fill(rect, accent.opacity(0.12)).corner_radii(px(5.)));
                    if i == 0 && rect.size.width >= px(18.) {
                        let glyph = Bounds::new(
                            point(rect.left() + px(5.), rect.center().y - px(7.)),
                            size(px(14.), px(14.)),
                        );
                        let cache = format!("resona-reference-{:p}", item.glyph.as_ptr()).into();
                        crate::style::with_icon_svg(item.glyph, |data| {
                            let _ = window.paint_svg(
                                glyph,
                                cache,
                                Some(data),
                                Default::default(),
                                accent,
                                cx,
                            );
                        });
                    }
                }
            }
        }
        let selected = editor.doc.selected.range();
        // Fields can preselect their value for the next keyboard visit.
        // Only the active editor (or its own popup) paints that selection.
        if focused || editor.focus.contains_focused(window, cx) || editor.reference_popup.is_some()
        {
            let selection = self
                .palette
                .accent
                .opacity(if focused { 0.30 } else { 0.14 });
            if let Some(rect) = editor.doc.cells {
                for bounds in self.selected_cells(rect) {
                    if bounds.intersects(&visible) {
                        window.paint_quad(fill(bounds, selection).corner_radii(px(5.)));
                    }
                }
            } else if !selected.is_empty() {
                for rect in self.fragments(selected.clone()) {
                    window.paint_quad(fill(rect, selection));
                }
            }
        }
        for p in &self.paragraphs {
            let first = &self.rows[p.first_row];
            let origin = self.shift + point(p.left - self.table_offset(first.y), first.y);
            if origin.y > visible.bottom() && self.table_at_y(first.y).is_none() {
                break;
            }
            if origin.y > visible.bottom()
                || origin.y + p.shaped.size(first.height).height <= visible.top()
            {
                continue;
            }
            if let Err(error) =
                p.shaped
                    .paint(origin, first.height, TextAlign::Left, None, window, cx)
            {
                eprintln!("Cannot paint editor line: {error}");
            }
        }
        if let Some(mark) = &editor.doc.marked {
            for rect in self.fragments(mark.clone()) {
                let line = Bounds::new(
                    point(rect.left(), rect.bottom() - px(2.)),
                    size(rect.size.width, px(1.)),
                );
                window.paint_quad(fill(line, ink));
            }
        }
        #[cfg(feature = "dock-filter")]
        for (rect, code) in bands.into_iter().rev() {
            window.paint_quad(fill(
                rect,
                crate::style::backdrop(code, gpui::black().opacity(0.001)),
            ));
        }
        if focused && selected.is_empty() && editor.doc.cells.is_none() {
            let mut rect = self.caret(selected.start);
            rect.origin.y += px(2.);
            rect.size.height -= px(4.);
            window.paint_quad(fill(rect, ink));
        }
    }
}
