mod buffer;
mod field;
mod layout;
mod menu;
mod paint;
pub(crate) use paint::task_face;
mod picker;
mod recording;
mod references;
pub(crate) use recording::reference_marks;
pub(crate) use references::{EditorLink, Navigate, References, valid_reference};
#[cfg(all(test, any(windows, all(target_os = "macos", feature = "gpu-probe"))))]
mod render_test;

use crate::markdown::TablePaste;
use buffer::{Buffer, Selection, from_utf16};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, Role, ScrollEvent, SharedString, UTF16Selection, Window,
    actions, canvas, div, point, prelude::*, px,
};
use layout::Layout;
use std::{collections::BTreeMap, ops::Range, rc::Rc};

actions!(
    resona_editor,
    [SelectAll, Copy, Cut, Paste, PastePlain, Undo, Redo]
);

// GPUI 0.3 has no dedicated HTML entry. Keep the system's plain text as the
// fallback and carry the HTML flavor in this one in-memory clipboard item.
const HTML_METADATA: &str = "resona:clipboard/text-html\n";

fn table_item(fallback: Option<ClipboardItem>, html: &str) -> ClipboardItem {
    ClipboardItem::new_string_with_metadata(
        fallback.and_then(|item| item.text()).unwrap_or_default(),
        format!("{HTML_METADATA}{html}"),
    )
}

pub fn init(cx: &mut App) {
    let scope = Some("ResonaEditor");
    let mac = cfg!(target_os = "macos");
    cx.bind_keys([
        KeyBinding::new(if mac { "cmd-a" } else { "ctrl-a" }, SelectAll, scope),
        KeyBinding::new(if mac { "cmd-c" } else { "ctrl-c" }, Copy, scope),
        KeyBinding::new(if mac { "cmd-x" } else { "ctrl-x" }, Cut, scope),
        KeyBinding::new(if mac { "cmd-v" } else { "ctrl-v" }, Paste, scope),
        KeyBinding::new(
            if mac { "cmd-shift-v" } else { "ctrl-shift-v" },
            PastePlain,
            scope,
        ),
        KeyBinding::new(if mac { "cmd-z" } else { "ctrl-z" }, Undo, scope),
        KeyBinding::new(
            if mac { "cmd-shift-z" } else { "ctrl-shift-z" },
            Redo,
            scope,
        ),
        KeyBinding::new(if mac { "cmd-y" } else { "ctrl-y" }, Redo, scope),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    Change,
    Submit,
    Escape,
}

type DocumentScroll = Rc<dyn Fn(&Window, &App) -> Option<(gpui::ScrollHandle, Pixels, Pixels)>>;

pub struct Editor {
    reference_search: bool,
    refs: Option<References>,
    reference_popup: Option<references::Popup>,
    reference_dismissed: bool,
    #[cfg(test)]
    paste_fixture: (Option<ClipboardItem>, Option<String>),
    #[cfg(test)]
    copied: Option<ClipboardItem>,
    menu: menu::MenuState,
    markdown_lang: Option<crate::style::Language>,
    compact_markdown: bool,
    document_min_height: Option<Pixels>,
    focus: FocusHandle,
    placeholder: SharedString,
    label: Option<SharedString>,
    sensitive: bool,
    multiline: bool,
    inline: Option<field::Inline>,
    document_scroll: Option<DocumentScroll>,
    clock: bool,
    search: bool,
    doc: Buffer,
    layout: Option<Layout>,
    layout_window: Option<gpui::WindowId>,
    window_layouts: BTreeMap<gpui::WindowId, Layout>,
    document_viewports: BTreeMap<gpui::WindowId, gpui::Size<Pixels>>,
    scroll: Point<Pixels>,
    table_scroll: BTreeMap<usize, Pixels>,
    reveal: bool,
    reveal_window: Option<gpui::WindowId>,
    selecting: bool,
    resizing: Option<layout::Resize>,
    hover_column: Option<(usize, usize)>,
    task_focus: BTreeMap<usize, FocusHandle>,
    column: Option<Pixels>,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(
        value: String,
        placeholder: String,
        multiline: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            reference_search: false,
            refs: None,
            reference_popup: None,
            reference_dismissed: false,
            #[cfg(test)]
            paste_fixture: Default::default(),
            #[cfg(test)]
            copied: None,
            menu: Default::default(),
            markdown_lang: None,
            compact_markdown: false,
            document_min_height: None,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            placeholder: placeholder.into(),
            label: None,
            sensitive: false,
            multiline,
            inline: None,
            document_scroll: None,
            clock: false,
            search: false,
            doc: Buffer::new(value, !multiline),
            layout: None,
            layout_window: None,
            window_layouts: BTreeMap::new(),
            document_viewports: BTreeMap::new(),
            scroll: Point::default(),
            table_scroll: BTreeMap::new(),
            reveal: !multiline,
            reveal_window: None,
            selecting: false,
            resizing: None,
            hover_column: None,
            task_focus: BTreeMap::new(),
            column: None,
        }
    }

    pub fn value(&self) -> &str {
        self.doc.serialized()
    }

    fn restore_window_layout(&mut self, win: &Window) {
        // A missing layout invalidates every cached window after an edit or
        // reference change. A different window alone never invalidates text.
        if self.layout.is_none() {
            self.window_layouts.clear();
        }
        let id = win.window_handle().window_id();
        if self.layout_window == Some(id) {
            return;
        }
        if let Some(previous) = self.layout_window
            && let Some(layout) = self.layout.take()
        {
            self.window_layouts.insert(previous, layout);
        }
        self.layout = self.window_layouts.remove(&id);
        self.layout_window = Some(id);
    }

    pub fn inline(mut self, shift_enter: bool, max_units: Option<usize>) -> Self {
        self.inline = Some(field::Inline {
            shift_enter,
            max_units,
        });
        self.multiline = true;
        self
    }

    pub(crate) fn document_flow(
        mut self,
        scroll: impl Fn(&App) -> Option<(gpui::ScrollHandle, Pixels, Pixels)> + 'static,
    ) -> Self {
        self.document_scroll = Some(Rc::new(move |_, cx| scroll(cx)));
        self
    }

    /// A shared draft can be mounted in several native windows. Resolve its
    /// viewport in the window being painted, including hidden test hosts.
    pub(crate) fn document_flow_in_window(
        mut self,
        scroll: impl Fn(&Window, &App) -> Option<(gpui::ScrollHandle, Pixels, Pixels)> + 'static,
    ) -> Self {
        self.document_scroll = Some(Rc::new(scroll));
        self
    }

    pub(crate) fn compact_markdown(mut self) -> Self {
        self.compact_markdown = true;
        self
    }

    pub(crate) fn document_min_height(mut self, height: Pixels) -> Self {
        self.document_min_height = Some(height);
        self
    }

    fn markdown_insets(&self) -> (Pixels, Pixels, Pixels) {
        if self.document_min_height.is_some() {
            (px(24.), px(10.), px(7.))
        } else if self.compact_markdown {
            (px(24.), px(12.), px(10.))
        } else {
            (px(32.), px(15.), px(13.))
        }
    }

    pub fn clock(mut self) -> Self {
        self.clock = true;
        self.selected_all()
    }

    #[cfg(all(test, windows))]
    pub(crate) fn dimensions(&self) -> Option<(Bounds<Pixels>, usize, Pixels)> {
        self.layout.as_ref().map(Layout::dimensions)
    }

    fn paint_text(
        paint: &gpui::Entity<Self>,
        bounds: Bounds<Pixels>,
        prepared: Option<field::Prepared>,
        win: &mut Window,
        cx: &mut App,
    ) {
        let view = paint.read(cx);
        win.handle_input(
            &view.focus,
            ElementInputHandler::new(bounds, paint.clone()),
            cx,
        );
        if let Some(field::Prepared { layout, overlay }) = prepared {
            paint.update(cx, |view, cx| {
                // Reference search takes focus in render. Schedule it once
                // the new caret geometry is available on the next frame.
                if view.refs.is_some()
                    && view.focus.contains_focused(win, cx)
                    && (view.layout.is_none()
                        || view.reference_popup.is_some()
                            && view.layout.as_ref().is_some_and(|last| {
                                last.viewport_bounds() != layout.viewport_bounds()
                                    || last.scroll() != layout.scroll()
                            }))
                {
                    win.request_animation_frame();
                }
                if layout.has_grids() {
                    win.with_content_mask(Some(gpui::ContentMask { bounds }), |win| {
                        layout.paint(view, win, cx)
                    });
                } else {
                    layout.paint(view, win, cx);
                }
                // A recording draft is shared between native windows. The
                // preceding layout can belong to a different viewport; only
                // a size change in this window should reveal its caret.
                let viewport = view
                    .document_scroll
                    .as_ref()
                    .and_then(|scroll| scroll(win, cx))
                    .map(|(scroll, _, _)| scroll.bounds().size);
                let resized = viewport.is_some_and(|size| {
                    view.document_viewports
                        .insert(win.window_handle().window_id(), size)
                        .is_some_and(|last| last != size)
                });
                let reveal = view.reveal
                    && view
                        .reveal_window
                        .is_none_or(|id| id == win.window_handle().window_id());
                if (reveal || resized)
                    && (view.focus.is_focused(win) || view.reference_popup.is_some())
                {
                    view.reveal_in_document(&layout, win, cx);
                }
                view.scroll = layout.scroll();
                view.table_scroll.clear();
                view.table_scroll.extend(layout.table_scroll());
                if reveal {
                    view.reveal = false;
                    view.reveal_window = None;
                }
                view.layout = Some(layout);
            });
            if let Some(mut overlay) = overlay {
                overlay.paint(win, cx);
            }
        }
    }

    fn reveal_in_document(&self, layout: &Layout, win: &mut Window, cx: &mut App) {
        let Some((scroll, top_inset, bottom_inset)) = self
            .document_scroll
            .as_ref()
            .and_then(|scroll| scroll(win, cx))
        else {
            return;
        };
        let caret = layout.caret(self.doc.selected.head);
        let viewport = scroll.bounds();
        let top = viewport.top() + top_inset;
        let bottom = viewport.bottom() - bottom_inset;
        let delta = if caret.top() < top {
            top - caret.top()
        } else {
            (bottom - caret.bottom()).min(px(0.))
        };
        let offset = scroll.offset();
        let y = (offset.y + delta).clamp(-scroll.max_offset().y, px(0.));
        if y != offset.y {
            scroll.set_offset(point(offset.x, y));
            win.defer(cx, |win, _| win.refresh());
        }
    }

    fn limited<'a>(&self, range: &Option<Range<usize>>, text: &'a str) -> &'a str {
        let Some(limit) = self
            .inline
            .and_then(|field| field.max_units)
            .or(self.doc.live.as_ref().map(|_| recording::MAX_NOTES))
            .or(self.clock.then_some(5))
        else {
            return text;
        };
        let target = range
            .clone()
            .map(|r| from_utf16(&self.doc.text, r))
            .or_else(|| self.doc.marked.clone())
            .unwrap_or_else(|| self.doc.selected.range());
        let mut used = self.doc.text[..target.start].encode_utf16().count()
            + self.doc.text[target.end..].encode_utf16().count();
        for (byte, c) in text.char_indices() {
            used += c.len_utf16();
            if used > limit {
                return &text[..byte];
            }
        }
        text
    }

    pub fn selected_all(mut self) -> Self {
        self.doc.selected = Selection {
            anchor: 0,
            head: self.doc.text.len(),
        };
        self
    }

    pub fn label(mut self, name: impl Into<SharedString>) -> Self {
        self.label = Some(name.into());
        self
    }

    pub fn relabel(
        &mut self,
        label: &'static str,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.label.as_deref() != Some(label) || self.placeholder.as_ref() != placeholder {
            self.label = Some(label.into());
            self.placeholder = placeholder.into();
            cx.notify();
        }
    }

    pub fn sensitive(mut self) -> Self {
        self.sensitive = true;
        self
    }

    pub fn markdown(mut self, lang: crate::style::Language) -> Self {
        self.markdown_lang = Some(lang);
        self.multiline = true;
        self.search = false;
        self.doc.markdown();
        self
    }

    fn placeholder_text(&self) -> SharedString {
        if let Some(lang) = self.markdown_lang
            && self.doc.text.is_empty()
            && self
                .doc
                .value()
                .trim_start_matches('\u{feff}')
                .trim()
                .is_empty()
        {
            lang.t("Введите / для вставки блока", "Type / to insert a block")
                .into()
        } else {
            self.placeholder.clone()
        }
    }

    pub fn search(mut self) -> Self {
        self.multiline = true;
        self.search = true;
        self
    }

    pub fn mention_caret(&self) -> Option<usize> {
        (self.doc.marked.is_none() && self.doc.selected.range().is_empty())
            .then_some(self.doc.selected.head)
    }

    pub(crate) fn at_query_edge(&self, up: bool) -> bool {
        let Some(pos) = self.mention_caret() else {
            return false;
        };
        let single = self
            .layout
            .as_ref()
            .map_or_else(|| !self.doc.text.contains('\n'), Layout::single_row);
        single || pos == if up { 0 } else { self.doc.text.len() }
    }

    pub fn place_caret(&mut self, pos: usize, win: &Window, cx: &mut Context<Self>) {
        if self.doc.marked.is_none() {
            self.move_to(self.doc.text.floor_char_boundary(pos), false, win, cx);
        }
    }

    pub fn select_all_text(&mut self, win: &Window, cx: &mut Context<Self>) {
        self.select(
            Selection {
                anchor: 0,
                head: self.doc.text.len(),
            },
            win,
            cx,
        );
    }

    // Resetting the view from saved state must not feed back into autosave.
    pub fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        if self.value() == value {
            return;
        }
        let markdown = self.doc.source.is_some();
        let live = self.doc.live.is_some();
        self.menu.reset();
        self.reference_dismissed = false;
        self.reference_popup = None;
        self.doc = Buffer::new(value, self.search || !self.multiline);
        if live {
            self.doc.live = Some(Default::default());
        }
        if markdown {
            self.doc.markdown();
        }
        self.scroll = Point::default();
        self.table_scroll.clear();
        self.column = None;
        self.layout = None;
        self.reveal = !self.multiline;
        self.reveal_window = None;
        self.selecting = false;
        self.resizing = None;
        self.hover_column = None;
        self.task_focus.clear();
        cx.notify();
    }

    fn changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.resizing = None;
        self.hover_column = None;
        self.menu.reset();
        self.reference_dismissed = false;
        self.layout = None;
        self.reveal = true;
        self.reveal_window = Some(window.window_handle().window_id());
        self.column = None;
        window.notify_text_input_changed(&self.focus);
        cx.emit(EditorEvent::Change);
        cx.notify();
    }

    fn history(&mut self, redo: bool, win: &Window, cx: &mut Context<Self>) {
        let keep_layout = self.doc.history_keeps_task_layout(redo);
        if self.doc.history(redo) {
            if keep_layout {
                self.task_changed(win, cx);
            } else {
                self.changed(win, cx);
            }
        }
    }

    fn select(&mut self, selection: Selection, window: &Window, cx: &mut Context<Self>) {
        self.menu.reset();
        self.reference_dismissed = false;
        self.doc.cells = None;
        self.doc.selected = selection;
        self.doc.typing_mark = None;
        self.reveal = true;
        self.reveal_window = Some(window.window_handle().window_id());
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn move_to(&mut self, dest: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        let head = dest.min(self.doc.text.len());
        let anchor = if extend {
            self.doc.selected.anchor
        } else {
            head
        };
        self.select(Selection { anchor, head }, window, cx);
    }

    fn select_point(&mut self, dest: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        self.move_to(dest, extend, window, cx);
        if extend && let Some(md) = &self.doc.source {
            let selection = self.doc.selected;
            self.doc.cells = md.cell_selection(selection.anchor, selection.head);
        }
    }

    fn copy(&mut self, cx: &mut App) {
        if self.sensitive {
            return;
        }
        let text = if let (Some(rect), Some(md)) = (self.doc.cells, &self.doc.source) {
            let mut text = String::new();
            for (i, range) in md.cell_ranges(rect).enumerate() {
                if i > 0 {
                    text.push(if i % rect.width() == 0 { '\n' } else { '\t' });
                }
                text.push_str(&self.doc.text[range]);
            }
            text
        } else {
            self.doc.text[self.doc.selected.range()].to_owned()
        };
        if !text.is_empty() {
            let item = ClipboardItem::new_string(text);
            #[cfg(not(test))]
            cx.write_to_clipboard(item);
            #[cfg(test)]
            {
                let _ = cx;
                self.copied = Some(item);
            }
        }
    }

    fn accepts_table(&self) -> bool {
        self.doc.marked.is_none()
            && self.doc.source.as_ref().is_some_and(|md| {
                md.cell(self.doc.selected.anchor).is_some()
                    && md.cell(self.doc.selected.head).is_some()
            })
    }

    fn paste_clipboard(&mut self, plain: bool, win: &mut Window, cx: &mut Context<Self>) {
        let accepts_html = !plain && self.accepts_table();
        #[cfg(not(test))]
        let (fallback, html) = (
            cx.read_from_clipboard(),
            accepts_html.then(resona_platform::clipboard_html).flatten(),
        );
        #[cfg(test)]
        let (fallback, html) = std::mem::take(&mut self.paste_fixture);
        if accepts_html && let Some(html) = html {
            self.paste(table_item(fallback, &html), win, cx);
        } else if let Some(text) = fallback.and_then(|item| item.text()) {
            self.paste(ClipboardItem::new_string(text), win, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_window_layout(window);
        if event.keystroke.key == "escape" && (self.menu.cancel_drag() || self.resizing.is_some()) {
            self.resizing = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.doc.marked.is_some() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let selection = self.doc.selected;
        let range = selection.range();
        let pos = selection.head;
        if !matches!(key, "up" | "down") {
            self.column = None;
        }
        if self.task_button_focused(window) {
            return;
        }
        if self.markdown_lang.is_some()
            && !mods.alt
            && !mods.secondary(cx)
            && self.menu_key(key, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        if self.menu.button_focused(window) {
            return;
        }
        if let Some(md) = &self.doc.source {
            match key {
                "space" if mods.secondary(cx) && !mods.shift && !mods.alt && range.is_empty() => {
                    if let Some(id) = md.task_id_at(pos) {
                        self.toggle_task(id, window, cx);
                    } else {
                        return;
                    }
                }
                "backspace" | "delete" if self.doc.cells.is_some() => {
                    if self.doc.paste_table(TablePaste::Text("")) {
                        self.changed(window, cx);
                    }
                }
                "b" | "и" | "i" | "ш" | "e" | "у" | "x" | "ч"
                    if mods.secondary(cx) && (matches!(key, "x" | "ч") == mods.shift) =>
                {
                    let token = match key {
                        "b" | "и" => "**",
                        "i" | "ш" => "*",
                        "x" | "ч" => "~~",
                        _ => "`",
                    };
                    if self.doc.toggle_mark(token) {
                        self.changed(window, cx);
                    }
                }
                "up" | "down" if mods.alt => {
                    if let Some((patch, caret)) = md.move_block(pos, key == "down") {
                        self.doc.patch(patch, Some(caret));
                        self.changed(window, cx);
                    }
                }
                "left" | "right" if mods.alt && mods.shift && md.cell(pos).is_some() => {
                    let delta = if key == "left" { -12. } else { 12. };
                    if let Some(drag) = self
                        .layout
                        .as_ref()
                        .and_then(|l| l.resize_cell(pos, px(delta)))
                    {
                        self.commit_columns(drag.table, &drag.widths, window, cx);
                        self.reveal = true;
                    }
                }
                "tab" if md.cell(pos).is_some() => {
                    if let Some(cell) = md.next_cell(pos, mods.shift) {
                        self.select(
                            Selection {
                                anchor: cell.start,
                                head: cell.end,
                            },
                            window,
                            cx,
                        );
                    }
                }
                "enter" if md.cell(pos).is_some() && !mods.secondary(cx) => (),
                "enter" if range.is_empty() && !mods.alt && !mods.platform && !mods.control => {
                    if let Some((patch, caret)) = md.split_list(pos).or_else(|| md.split_task(pos))
                    {
                        self.doc.patch(patch, Some(caret));
                        self.changed(window, cx);
                    } else if let Some(patch) = md.split_reference(pos) {
                        let end = patch.bytes.start + patch.inserted.len();
                        self.doc.patch(patch, Some(end));
                        self.changed(window, cx);
                    } else {
                        return self.plain_key(event, window, cx);
                    }
                }
                "backspace" if range.is_empty() && !mods.modified() => {
                    if let Some((patch, caret)) =
                        md.unwrap_task(pos).or_else(|| md.unwrap_list(pos))
                    {
                        self.doc.patch(patch, Some(caret));
                        self.changed(window, cx);
                    } else {
                        return self.plain_key(event, window, cx);
                    }
                }
                _ => return self.plain_key(event, window, cx),
            }
            cx.stop_propagation();
            return;
        }
        self.plain_key(event, window, cx)
    }

    fn plain_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let mac = cfg!(target_os = "macos");
        let word = if mac { mods.alt } else { mods.control };
        let command = mac && mods.platform;
        let selection = self.doc.selected;
        let range = selection.range();
        let pos = selection.head;
        let end = self.doc.text.len();
        match key {
            "enter"
                if self
                    .inline
                    .is_some_and(|field| !field.shift_enter || !mods.shift) =>
            {
                cx.emit(EditorEvent::Submit)
            }
            "enter" if self.multiline && !mods.secondary(cx) && (!self.search || mods.shift) => {
                self.replace_text_in_range(None, "\n", window, cx);
            }
            "enter" => cx.emit(EditorEvent::Submit),
            "up" | "down" if self.clock => {
                let hours = mods.shift || range.start == 0;
                let delta = if key == "up" { 1 } else { -1 };
                if let Some(next) = crate::date::shift(self.value(), hours, delta) {
                    self.replace_text_in_range(Some(0..5), &next, window, cx);
                    let start = if hours { 0 } else { 3 };
                    self.select(
                        Selection {
                            anchor: start,
                            head: start + 2,
                        },
                        window,
                        cx,
                    );
                }
            }
            "escape" => cx.emit(EditorEvent::Escape),
            "left" | "right" if mac || !mods.alt => {
                let forward = key == "right";
                let dest = if command {
                    let line = self.layout.as_ref().map_or(0..end, |l| l.edges(pos));
                    if forward { line.end } else { line.start }
                } else if !mods.shift && !range.is_empty() {
                    if forward { range.end } else { range.start }
                } else {
                    self.doc.step(forward, word)
                };
                self.move_to(dest, mods.shift, window, cx);
            }
            "up" | "down" if self.multiline => {
                let Some(layout) = &self.layout else {
                    return;
                };
                let dest = if command {
                    if key == "up" { 0 } else { end }
                } else {
                    layout.vertical(pos, key == "down", &mut self.column)
                };
                self.move_to(dest, mods.shift, window, cx);
            }
            "home" | "end" => {
                let line = if mods.secondary(cx) {
                    0..end
                } else {
                    self.layout.as_ref().map_or(0..end, |l| l.edges(pos))
                };
                self.move_to(
                    if key == "home" { line.start } else { line.end },
                    mods.shift,
                    window,
                    cx,
                );
            }
            "backspace" | "delete" => {
                let remove = if range.is_empty() {
                    let dest = self.doc.step(key == "delete", word);
                    dest.min(pos)..dest.max(pos)
                } else {
                    range
                };
                if !remove.is_empty() {
                    self.replace_text_in_range(Some(self.doc.utf16(remove)), "", window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_window_layout(window);
        if self.task_hit(event.position, window, cx) {
            self.selecting = false;
            return;
        }
        self.focus.focus(window, cx);
        if self.doc.marked.is_none()
            && let Some(drag) = self
                .layout
                .as_ref()
                .and_then(|l| l.resize_at(event.position))
        {
            self.selecting = false;
            if event.click_count == 2 {
                self.commit_columns(drag.table, &[], window, cx);
            } else {
                self.resizing = Some(drag);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        window.request_virtual_keyboard();
        self.column = None;
        self.selecting = true;
        let Some(layout) = &self.layout else {
            return;
        };
        let at = layout.hit(event.position).min(self.doc.text.len());
        // As in note-schema.ts, link marks are inert during editing, even
        // with a modifier. Navigation belongs to the buttons in the preview.
        match event.click_count {
            1 => self.select_point(at, event.modifiers.shift, window, cx),
            clicks => {
                let range = if clicks == 2 {
                    self.doc.word_at(at)
                } else {
                    layout.edges(at)
                };
                let head = range.end.min(self.doc.text.len());
                self.select(
                    Selection {
                        anchor: range.start.min(head),
                        head,
                    },
                    window,
                    cx,
                );
            }
        }
        cx.stop_propagation();
    }

    fn commit_columns(
        &mut self,
        table: usize,
        widths: &[u16],
        win: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(patch) = self
            .doc
            .source
            .as_ref()
            .and_then(|md| md.resize_columns(table, widths))
        {
            self.doc.patch(patch, None);
            self.changed(win, cx);
            self.reveal = false;
        }
    }

    fn release(&mut self, event: &gpui::MouseUpEvent, win: &mut Window, cx: &mut Context<Self>) {
        self.restore_window_layout(win);
        self.selecting = false;
        if self.drop_block(win, cx) {
            return;
        }
        if let Some(mut drag) = self.resizing.take() {
            drag.drag(event.position.x);
            if drag.changed() {
                self.commit_columns(drag.table, &drag.widths, win, cx);
            }
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_window_layout(window);
        if event.pressed_button == Some(MouseButton::Left) {
            if self.drag_block(event.position, cx) {
                return;
            }
        } else if self.menu.cancel_drag() {
            cx.notify();
        }
        if let Some(drag) = &mut self.resizing {
            let redraw = if event.pressed_button == Some(MouseButton::Left) {
                drag.drag(event.position.x)
            } else {
                self.resizing = None;
                true
            };
            cx.stop_propagation();
            if redraw {
                cx.notify();
            }
            return;
        }
        let hover = self
            .layout
            .as_ref()
            .and_then(|l| l.resize_at(event.position))
            .map(|r| (r.table, r.column));
        if self.hover_column != hover {
            self.hover_column = hover;
            cx.notify();
        }
        if self.selecting
            && event.pressed_button == Some(MouseButton::Left)
            && let Some(layout) = &self.layout
        {
            self.select_point(layout.hit(event.position), true, window, cx);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_window_layout(window);
        if let Some(layout) = &self.layout {
            let mut delta = event.delta.pixel_delta(window.line_height());
            if layout.has_grids() && event.modifiers.shift && delta.x == px(0.) {
                delta = point(delta.y, px(0.));
            }
            if delta.x.abs() > delta.y.abs()
                && let Some((table, scroll)) =
                    layout.scroll_table(event.position, delta.x, &self.table_scroll)
            {
                self.table_scroll.insert(table, scroll);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if self.document_scroll.is_some() && delta.x != px(0.) && delta.y == px(0.) {
                // GPUI otherwise sends an unhandled horizontal wheel step
                // to the vertical page scrollbar.
                cx.stop_propagation();
                return;
            }
            let target = self.scroll - delta;
            let next = point(
                target.x.clamp(px(0.), layout.max_scroll.x),
                target.y.clamp(px(0.), layout.max_scroll.y),
            );
            if self.scroll != next {
                self.scroll = next;
                cx.stop_propagation();
                cx.notify();
            }
        }
    }
}

impl EntityInputHandler for Editor {
    fn paste(&mut self, item: ClipboardItem, win: &mut Window, cx: &mut Context<Self>) {
        if self.accepts_table()
            && let Some(html) = item
                .metadata()
                .and_then(|raw| raw.strip_prefix(HTML_METADATA))
            && self.doc.paste_table(TablePaste::Html(html))
        {
            self.changed(win, cx);
            return;
        }
        if let Some(text) = item.text().filter(|s| !s.is_empty()) {
            if self.doc.live.is_some() {
                // recording-note.ts inserts an unmarked slice. A paste in the
                // middle of a mention splits the mark, while typing extends it.
                let text = self.limited(&None, &text);
                if text.is_empty() {
                    return;
                }
                let inserted = text.replace("\r\n", "\n").replace('\r', "\n");
                let bytes = self
                    .doc
                    .marked
                    .clone()
                    .unwrap_or_else(|| self.doc.selected.range());
                let caret = bytes.start + inserted.len();
                self.doc.apply_patch(
                    crate::markdown::Patch { bytes, inserted },
                    Some(caret),
                    None,
                );
                self.changed(win, cx);
            } else if self.accepts_table()
                && (self.doc.cells.is_some() || !self.doc.selected.range().is_empty())
                && self.doc.paste_table(TablePaste::Text(&text))
            {
                self.changed(win, cx);
            } else {
                self.replace_text_in_range(None, &text, win, cx);
            }
        }
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = from_utf16(self.doc.text.as_str(), range);
        *actual = Some(self.doc.utf16(bytes.clone()));
        if self.sensitive {
            return None;
        }
        Some(self.doc.text[bytes].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = if self.doc.cells.is_some() {
            Selection::collapsed(self.doc.selected.head)
        } else {
            self.doc.selected
        };
        Some(UTF16Selection {
            range: self.doc.utf16(selection.range()),
            reversed: selection.head < selection.anchor,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = from_utf16(self.doc.text.as_str(), range);
        self.select(
            Selection {
                anchor: range.start,
                head: range.end,
            },
            window,
            cx,
        );
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.doc.marked.clone().map(|r| self.doc.utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc.marked.take().is_some() {
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.doc.text.as_str().encode_utf16().count())
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if range.is_none() && self.doc.cells.is_some() {
            if self.doc.paste_table(TablePaste::Text(text)) {
                self.changed(window, cx);
            }
            return;
        }
        if text.contains(['\n', '\r']) {
            let sep = if self.multiline { "\n" } else { " " };
            let clean = text.replace("\r\n", "\n").replace(['\r', '\n'], sep);
            let clean = self.limited(&range, &clean);
            self.doc.replace(range, clean, false, None);
        } else {
            let text = self.limited(&range, text);
            self.doc.replace(range, text, false, None);
        }
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.doc.cells.is_some() {
            self.doc.cells = None;
            self.doc.selected = Selection::collapsed(self.doc.selected.head);
        }
        let text = self.limited(&range, text);
        self.doc.replace(range, text, true, selected);
        self.changed(window, cx);
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.restore_window_layout(window);
        self.layout.as_ref().map_or_else(Vec::new, |layout| {
            layout.fragments(from_utf16(self.doc.text.as_str(), range))
        })
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.selection_bounds_for_range(range, bounds, window, cx)
            .into_iter()
            .next()
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.restore_window_layout(window);
        let index = self.layout.as_ref()?.hit(position).min(self.doc.text.len());
        Some(self.doc.text[..index].encode_utf16().count())
    }
}

impl Render for Editor {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.restore_window_layout(win);
        let editor = cx.entity();
        let measured = self.inline.is_some() || self.search || self.document_scroll.is_some();
        let surface = if measured {
            field::Field(editor).into_any_element()
        } else {
            let paint = editor.clone();
            canvas(
                move |bounds, win, cx| {
                    let layout = Layout::shape(editor.read(cx), bounds, win)?;
                    Some(field::Prepared::new(&editor, layout, win, cx))
                },
                move |bounds, layout, win, cx| Self::paint_text(&paint, bounds, layout, win, cx),
            )
            .size_full()
            .into_any_element()
        };
        let reference = self.reference_panel(win, cx);
        let (left, right, vertical) = self.markdown_insets();
        div()
            .id("resona-editor")
            .key_context("ResonaEditor")
            .track_focus(&self.focus)
            .role(if self.reference_search {
                Role::ComboBox
            } else if self.search {
                Role::SearchInput
            } else if self.multiline {
                Role::MultilineTextInput
            } else {
                Role::TextInput
            })
            .when(self.reference_search, |d| d.aria_expanded(true))
            .aria_label(
                self.label
                    .clone()
                    .unwrap_or_else(|| self.placeholder.clone()),
            )
            .aria_placeholder(self.placeholder_text())
            .when(!self.sensitive, |el| {
                el.aria_value(self.doc.text.as_str().to_owned())
            })
            .relative()
            .w_full()
            .when(!measured, |el| el.h_full())
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .cursor(if self.resizing.is_some() || self.hover_column.is_some() {
                CursorStyle::ResizeColumn
            } else {
                CursorStyle::IBeam
            })
            .capture_key_down(cx.listener(Self::reference_key))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_move(cx.listener(Self::drag))
            .on_scroll(cx.listener(Self::scroll))
            .on_action(cx.listener(|this, _: &SelectAll, win, cx| this.select_all_text(win, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &Cut, win, cx| {
                if this.sensitive {
                    return;
                }
                if this.doc.cells.is_some() || !this.doc.selected.range().is_empty() {
                    this.copy(cx);
                    this.replace_text_in_range(None, "", win, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, win, cx| this.paste_clipboard(false, win, cx)))
            .on_action(
                cx.listener(|this, _: &PastePlain, win, cx| this.paste_clipboard(true, win, cx)),
            )
            .on_action(cx.listener(|this, _: &Undo, win, cx| this.history(false, win, cx)))
            .on_action(cx.listener(|this, _: &Redo, win, cx| this.history(true, win, cx)))
            .child(
                div()
                    .w_full()
                    .when(!measured, |el| el.h_full())
                    .when(self.markdown_lang.is_some(), |d| {
                        d.pl(left).pr(right).py(vertical)
                    })
                    .child(surface),
            )
            .children(reference)
    }
}
