mod columns;
mod document;
mod source;

pub(crate) use columns::{MAX_COLUMN, MIN_COLUMN};
pub(crate) use source::{CellSelection, Command, Grid, Patch, Source, TablePaste, Task};

use crate::{
    editor::{EditorLink, References, reference_marks, valid_reference},
    style::{Palette, icon},
};
use document::{Block, Inline, Kind, Marks};
use gpui::{prelude::*, *};
use pulldown_cmark::Alignment;
use std::{ops::Range, rc::Rc};

struct Navigation<'a> {
    refs: &'a References,
    open: Option<crate::editor::Navigate>,
}

#[cfg(all(test, windows))]
thread_local! {
    pub(crate) static REFERENCE_HIT: std::cell::Cell<Option<(EditorLink, Point<Pixels>)>> = const { std::cell::Cell::new(None) };
}

const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "Consolas"
};

fn highlight(marks: Marks, palette: Palette) -> HighlightStyle {
    HighlightStyle {
        font_weight: marks.bold.then_some(FontWeight(650.)),
        font_style: marks.italic.then_some(FontStyle::Italic),
        background_color: marks.code.then_some(palette.active),
        color: marks.link.then_some(palette.accent),
        underline: marks.link.then_some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        strikethrough: marks.strike.then_some(StrikethroughStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    }
}

impl Inline {
    fn render(self, offset: usize, palette: Palette, nav: Option<&Navigation<'_>>) -> AnyElement {
        if let Some(nav) = nav
            && self.links.iter().any(|(_, href)| valid_reference(href))
        {
            return self
                .references(offset, palette, nav, false)
                .into_any_element();
        }
        let text = StyledText::new(self.text)
            .with_highlights(
                self.spans
                    .iter()
                    .map(|(range, marks)| (range.clone(), highlight(*marks, palette))),
            )
            .with_font_family_overrides(
                self.spans
                    .into_iter()
                    .filter(|(_, marks)| marks.code)
                    .map(|(range, _)| (range, MONOSPACE.into())),
            );
        if self.links.is_empty() {
            return text.into_any_element();
        }
        let (ranges, targets): (Vec<_>, Vec<_>) = self.links.into_iter().unzip();
        InteractiveText::new(("note-links", offset), text)
            .on_click(ranges, move |index, _, cx| cx.open_url(&targets[index]))
            .into_any_element()
    }

    fn fragment(&self, range: Range<usize>, offset: usize, p: Palette) -> AnyElement {
        let clip = |r: &Range<usize>| {
            let start = r.start.max(range.start);
            let end = r.end.min(range.end);
            (start < end).then(|| start - range.start..end - range.start)
        };
        let part = Inline {
            text: self.text[range.clone()].to_owned(),
            spans: self
                .spans
                .iter()
                .filter_map(|(r, m)| clip(r).map(|r| (r, *m)))
                .collect(),
            links: self
                .links
                .iter()
                .filter(|(_, href)| !valid_reference(href))
                .filter_map(|(r, url)| clip(r).map(|r| (r, url.clone())))
                .collect(),
        };
        part.render(offset + range.start, p, None)
    }

    fn references(&self, offset: usize, p: Palette, nav: &Navigation<'_>, live: bool) -> Div {
        let mut row = div().flex().flex_wrap().items_center().min_w_0().w_full();
        let mut start = 0;
        for (range, href) in self.links.iter().filter(|(_, href)| valid_reference(href)) {
            if start < range.start {
                row = row.child(self.fragment(start..range.start, offset, p));
            }
            if let Some(item) = nav.refs.resolve(href) {
                let target = item.target.clone();
                let open = nav.open.clone();
                let id = ("reference-link", offset + range.start);
                let chip = if let Some(open) = open {
                    p.button(id, item.title.clone())
                        .focus_visible(|s| s.bg(p.accent.opacity(0.26)).text_color(p.ink))
                        .on_click(move |_, win, cx| {
                            cx.stop_propagation();
                            open(&target, win, cx);
                        })
                } else {
                    div().id(id).flex().items_center()
                };
                let label = div().min_w_0().child(item.title.clone());
                #[cfg(all(test, windows))]
                let label = {
                    let target = item.target.clone();
                    label.on_children_prepainted(move |children, _, _| {
                        if let Some(label) = children.last() {
                            REFERENCE_HIT.set(Some((target.clone(), label.center())));
                        }
                    })
                };
                row = row.child(
                    chip.max_w_full()
                        .min_w_0()
                        .gap(px(4.))
                        .px(px(5.))
                        .py(px(1.))
                        .text_size(px(if live { 14. } else { 16. }))
                        .line_height(px(if live { 20. } else { 22. }))
                        .rounded(px(5.))
                        .text_color(p.accent)
                        .bg(p.accent.opacity(0.12))
                        .child(icon(item.glyph, 14.).flex_none())
                        .child(label),
                );
            } else {
                let text = &self.text[range.clone()];
                row = row.child(
                    if live {
                        text.strip_prefix('@').unwrap_or(text)
                    } else {
                        text
                    }
                    .to_owned(),
                );
            }
            start = range.end;
        }
        if start < self.text.len() {
            row = row.child(self.fragment(start..self.text.len(), offset, p));
        }
        row
    }
}

fn column() -> Div {
    div().flex().flex_col().flex_none().min_w_0().w_full()
}

fn flow(
    children: Vec<Block>,
    palette: Palette,
    compact: bool,
    nav: Option<&Navigation<'_>>,
) -> Div {
    let mut group = column();
    let mut spacing = 0.;
    for (index, child) in children.into_iter().enumerate() {
        let heading = matches!(child.kind, Kind::Heading(_));
        let gap = if index == 0 {
            0.
        } else if heading {
            20.
        } else {
            spacing
        };
        group = group.child(column().pt(px(gap)).child(child.render(palette, nav)));
        spacing = if compact {
            4.
        } else if heading {
            8.
        } else {
            12.
        };
    }
    group
}

fn list_marker(index: Option<u64>, checked: Option<bool>, p: Palette) -> Div {
    let slot = div()
        .flex()
        .flex_none()
        .w(px(24.))
        .h(px(26.))
        .items_center()
        .justify_end()
        .pr(px(6.));
    if let Some(checked) = checked {
        slot.child(
            div()
                .id("check")
                .flex()
                .items_center()
                .justify_center()
                .role(Role::CheckBox)
                .aria_toggled(if checked {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .child(crate::editor::task_face(p, checked)),
        )
    } else if let Some(n) = index {
        slot.child(format!("{n}."))
    } else {
        slot.pr(px(10.))
            .child(div().size(px(5.)).rounded_full().bg(p.ink))
    }
}

impl Block {
    fn render(self, p: Palette, nav: Option<&Navigation<'_>>) -> Stateful<Div> {
        let Self {
            kind,
            offset,
            inline,
            children,
            ..
        } = self;
        match kind {
            Kind::Root => flow(children, p, false, nav)
                .id(if nav.is_some() { "linked-note" } else { "note" })
                .role(Role::Article),
            Kind::Paragraph => column()
                .id(("note-para", offset))
                .role(Role::Paragraph)
                .child(inline.render(offset, p, nav)),
            Kind::Heading(level) => column()
                .id(("note-heading", offset))
                .role(Role::Heading)
                .aria_level(level)
                .text_size(px(16.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(inline.render(offset, p, nav)),
            Kind::Quote => flow(children, p, false, nav)
                .id(("note-quote", offset))
                .role(Role::Blockquote)
                .px(px(16.))
                .py(px(12.))
                .rounded(px(10.))
                .bg(p.active)
                .text_color(p.muted),
            Kind::Rule => div().id(("note-break", offset)).flex_none().h(px(12.)),
            Kind::Code => column()
                .id(("note-pre", offset))
                .rounded(px(10.))
                .bg(p.active)
                .child(
                    div()
                        .id(("note-code", offset))
                        .role(Role::Code)
                        .overflow_x_scroll()
                        .restrict_scroll_to_axis()
                        .p(px(12.))
                        .text_size(px(14.4))
                        .font_family(MONOSPACE)
                        .whitespace_nowrap()
                        .child(inline.text),
                ),
            Kind::List(start) => column()
                .id(("note-list", offset))
                .role(Role::List)
                .gap(px(4.))
                .children(children.into_iter().enumerate().map(|(i, item)| {
                    let marker = list_marker(start.map(|n| n + i as u64), item.checked, p);
                    div()
                        .flex()
                        .w_full()
                        .min_w_0()
                        .id(("list-item", i))
                        .role(Role::ListItem)
                        .items_start()
                        .child(marker)
                        .child(div().flex_1().min_w_0().child(item.render(p, nav)))
                })),
            Kind::Item => {
                let mut group = column().gap(px(4.));
                if !inline.text.is_empty() {
                    group = group.child(inline.render(offset, p, nav));
                }
                group
                    .id(("item-body", offset))
                    .when(!children.is_empty(), |d| {
                        d.child(flow(children, p, true, nav))
                    })
            }
            Kind::Table(align) => {
                let fixed = self.widths;
                let width = fixed.iter().map(|w| *w as f32).sum::<f32>();
                let mut table = column()
                    .id(("note-grid", offset))
                    .role(Role::Table)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .aria_column_count(align.len())
                    .aria_row_count(children.len())
                    .when(fixed.is_empty(), |d| {
                        d.min_w(px(f32::from(MIN_COLUMN) * align.len() as f32))
                    })
                    .when(!fixed.is_empty(), |d| d.w(px(width)).flex_none());
                for (i, row) in children.into_iter().enumerate() {
                    let mut line = div()
                        .flex()
                        .w_full()
                        .id(("table-row", i))
                        .role(Role::Row)
                        .aria_row_index(i)
                        .when(i == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .when(i % 2 == 0, |d| d.bg(p.ink.opacity(0.05)));
                    for (j, cell) in row.children.into_iter().enumerate() {
                        let alignment = match align.get(j) {
                            Some(Alignment::Center) => TextAlign::Center,
                            Some(Alignment::Right) => TextAlign::Right,
                            _ => TextAlign::Left,
                        };
                        line = line.child(
                            div()
                                .when_some(fixed.get(j), |d, width| {
                                    d.flex_none().w(px(*width as f32))
                                })
                                .when(fixed.is_empty(), |d| {
                                    d.flex_1().min_w(px(f32::from(MIN_COLUMN)))
                                })
                                .py(px(6.))
                                .px(px(9.))
                                .id(("table-cell", j))
                                .role(if i == 0 {
                                    Role::ColumnHeader
                                } else {
                                    Role::Cell
                                })
                                .aria_column_index(j)
                                .text_align(alignment)
                                .child(cell.inline.render(cell.offset, p, nav)),
                        );
                    }
                    table = table.child(line);
                }
                column().id(("note-table-wrap", offset)).child(
                    div()
                        .id(("note-table", offset))
                        .overflow_x_scroll()
                        .restrict_scroll_to_axis()
                        .child(table),
                )
            }
            Kind::Row | Kind::Cell => unreachable!("rendered by table"),
        }
    }
}

/// Read-only note surface, matching .rd-note-markdown in ui/note-editor.css.
pub fn view(text: &str, palette: Palette) -> Div {
    note(palette).child(document::read(text).render(palette, None))
}

fn note(palette: Palette) -> Div {
    column()
        .text_size(px(16.))
        .line_height(px(26.4))
        .text_color(palette.ink)
        .pt(px(14.))
        .px(px(16.))
        .pb(px(8.))
}

pub fn linked(
    text: &str,
    p: Palette,
    refs: &References,
    open: impl Fn(&EditorLink, &mut Window, &mut App) + 'static,
) -> Div {
    linked_preview(text, p, refs, Some(Rc::new(open)))
}

pub(crate) fn linked_preview(
    text: &str,
    p: Palette,
    refs: &References,
    open: Option<crate::editor::Navigate>,
) -> Div {
    let doc = document::read_with_links(text, |href| {
        valid_reference(href) || document::valid_web_link(href)
    });
    let nav = Navigation { refs, open };
    note(p).child(doc.render(p, Some(&nav)))
}

pub fn recording(
    text: &str,
    mentions: &serde_json::Value,
    p: Palette,
    refs: &References,
    open: impl Fn(&EditorLink, &mut Window, &mut App) + 'static,
) -> Div {
    recording_preview(text, mentions, p, refs, Some(Rc::new(open)))
}

pub(crate) fn recording_preview(
    text: &str,
    mentions: &serde_json::Value,
    p: Palette,
    refs: &References,
    open: Option<crate::editor::Navigate>,
) -> Div {
    let nav = Navigation { refs, open };
    let mut marks = reference_marks(text, mentions).into_iter().peekable();
    let mut rows = column();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        let mut links = Vec::new();
        while let Some(mark) = marks.next_if(|m| m.range.end <= end) {
            links.push((
                mark.range.start - start..mark.range.end - start,
                mark.href.to_string(),
            ));
        }
        let inline = Inline {
            text: if line.is_empty() {
                " ".into()
            } else {
                line.into()
            },
            spans: vec![],
            links,
        };
        rows = rows.child(inline.references(start, p, &nav, true));
        start = end + 1;
    }
    rows
}

/// Remote release notes have a narrower set of link destinations than notes.
pub(crate) fn release(text: &str, palette: Palette, allowed: fn(&str) -> bool) -> Div {
    column()
        .text_size(px(14.))
        .line_height(px(22.))
        .text_color(palette.ink)
        .child(document::read_with_links(text, allowed).render(palette, None))
}
