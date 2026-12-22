use super::Editor;
use crate::{
    markdown::Command,
    style::{Language, Palette, icon},
};
use Command::*;
use gpui::{prelude::*, *};
use std::ops::Range;

type Choice = (Command, &'static [u8], &'static str, &'static str);

const FORMAT: &[Choice] = &[
    (
        Mark("**"),
        include_bytes!("icons/Bold.svg"),
        "Жирный",
        "Bold",
    ),
    (
        Mark("*"),
        include_bytes!("icons/Italic.svg"),
        "Курсив",
        "Italic",
    ),
    (Mark("`"), include_bytes!("icons/Code.svg"), "Код", "Code"),
    (
        Heading(0),
        include_bytes!("icons/Pilcrow.svg"),
        "Обычный текст",
        "Paragraph",
    ),
    (
        Heading(1),
        include_bytes!("icons/Heading1.svg"),
        "Заголовок 1",
        "Heading 1",
    ),
    (
        Heading(2),
        include_bytes!("icons/Heading2.svg"),
        "Заголовок 2",
        "Heading 2",
    ),
    (
        Heading(3),
        include_bytes!("icons/Heading3.svg"),
        "Заголовок 3",
        "Heading 3",
    ),
    (
        TaskList,
        include_bytes!("icons/ListChecks.svg"),
        "Список задач",
        "Task list",
    ),
];

const TABLE: &[Choice] = &[
    (
        AddRow,
        include_bytes!("icons/TableRowsSplit.svg"),
        "Добавить строку ниже",
        "Add row below",
    ),
    (
        AddColumn,
        include_bytes!("icons/TableColumnsSplit.svg"),
        "Добавить столбец справа",
        "Add column to the right",
    ),
    (
        DeleteRow,
        include_bytes!("icons/Rows3.svg"),
        "Удалить строку",
        "Delete row",
    ),
    (
        DeleteColumn,
        include_bytes!("icons/Columns3.svg"),
        "Удалить столбец",
        "Delete column",
    ),
    (
        DeleteTable,
        include_bytes!("../../art/Trash2.svg"),
        "Удалить таблицу",
        "Delete table",
    ),
];

const ADD: &[Choice] = &[
    (
        Insert(""),
        include_bytes!("icons/Pilcrow.svg"),
        "Текст",
        "Paragraph",
    ),
    (
        Insert("## "),
        include_bytes!("icons/Heading2.svg"),
        "Заголовок",
        "Heading",
    ),
    (
        Insert("- "),
        include_bytes!("icons/List.svg"),
        "Список",
        "Bullet list",
    ),
    (
        Insert("1. "),
        include_bytes!("icons/ListOrdered.svg"),
        "Нумерованный список",
        "Numbered list",
    ),
    (
        Insert("- [ ] "),
        include_bytes!("icons/ListChecks.svg"),
        "Список задач",
        "Task list",
    ),
    (
        Insert("> "),
        include_bytes!("icons/Quote.svg"),
        "Цитата",
        "Quote",
    ),
    (
        Insert("```\n\n```"),
        include_bytes!("icons/Code.svg"),
        "Блок кода",
        "Code block",
    ),
    (
        Insert("|  |  |\n| --- | --- |\n|  |  |"),
        include_bytes!("icons/Table2.svg"),
        "Таблица",
        "Table",
    ),
];

const BLOCK: &[Choice] = &[
    (
        Above,
        include_bytes!("icons/ArrowUpToLine.svg"),
        "Вставить блок выше",
        "Insert block above",
    ),
    (
        Below,
        include_bytes!("icons/ArrowDownToLine.svg"),
        "Вставить блок ниже",
        "Insert block below",
    ),
    (
        Duplicate,
        include_bytes!("../../art/Copy.svg"),
        "Дублировать блок",
        "Duplicate block",
    ),
    (
        Delete,
        include_bytes!("../../art/Trash2.svg"),
        "Удалить блок",
        "Delete block",
    ),
];

#[derive(Default)]
pub(super) struct MenuState {
    drag: Option<BlockDrag>,
    #[cfg(all(test, windows))]
    pub(super) rows: std::rc::Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    #[cfg(all(test, windows))]
    pub(super) parent_rows: std::rc::Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    hidden: bool,
    block: Option<usize>,
    adjacent: Option<usize>,
    active: usize,
    handles: Vec<FocusHandle>,
    grip: Option<FocusHandle>,
}

struct BlockDrag {
    origin: Point<Pixels>,
    pos: usize,
    target: Option<(usize, Pixels)>,
}

impl MenuState {
    pub(super) fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub(super) fn button_focused(&self, win: &Window) -> bool {
        self.handles.iter().any(|handle| handle.is_focused(win))
            || self.grip.as_ref().is_some_and(|grip| grip.is_focused(win))
    }

    pub fn reset(&mut self) {
        self.drag = None;
        self.active = 0;
        self.block = None;
        self.adjacent = None;
        self.hidden = false;
    }
}

struct Menu {
    vertical: bool,
    table: bool,
    label: &'static str,
    range: Range<usize>,
    choices: Vec<Choice>,
}

const INSET: Pixels = px(8.);
const GAP: Pixels = px(6.);

impl Editor {
    fn menu_language(&self) -> Option<Language> {
        self.markdown_lang
            .filter(|_| !self.menu.hidden && self.doc.marked.is_none() && self.resizing.is_none())
    }

    fn context_menu(&self) -> Option<Menu> {
        let l = self.menu_language()?;
        let md = self.doc.source.as_ref()?;
        let mut range = self.doc.selected.range();
        let mut table = false;
        let (choices, label, vertical) = if let Some(pos) = self.menu.block {
            range = pos..pos;
            if self.menu.adjacent.is_some() {
                (ADD.to_vec(), l.t("Вставить блок", "Insert block"), true)
            } else {
                (
                    BLOCK.to_vec(),
                    l.t("Действия с блоком", "Block actions"),
                    true,
                )
            }
        } else if !range.is_empty() && self.doc.cells.is_none() {
            let choices = FORMAT
                .iter()
                .copied()
                .filter(|(command, ..)| {
                    *command != TaskList || md.command(range.clone(), TaskList).is_some()
                })
                .collect();
            (choices, l.t("Форматирование", "Formatting"), false)
        } else if md.cell(self.doc.selected.head).is_some() {
            table = true;
            range = self.doc.selected.head..self.doc.selected.head;
            (TABLE.to_vec(), l.t("Правка таблицы", "Edit table"), false)
        } else {
            return None;
        };
        Some(Menu {
            choices,
            label,
            vertical,
            range,
            table,
        })
    }

    fn slash_menu(&self) -> Option<(Menu, Language)> {
        let lang = self.menu_language()?;
        let end = self.mention_caret()?;
        if self.menu.block.is_some() || self.doc.cells.is_some() {
            return None;
        }
        let prefix = self.doc.text[..end].rsplit('\n').next()?.trim_start();
        let query = prefix.strip_prefix('/')?;
        if query.contains(char::is_whitespace)
            || query.contains('/')
            || self.doc.source.as_ref()?.cell(end).is_some()
        {
            return None;
        }
        let choices = if query.is_empty() {
            ADD.to_vec()
        } else {
            let query = query.to_lowercase();
            let tokens = [
                "paragraph text абзац текст",
                "heading заголовок",
                "bullet list список",
                "ordered numbered list нумерованный список",
                "task checklist задачи список",
                "quote blockquote цитата",
                "code код",
                "table таблица",
            ];
            ADD.iter()
                .copied()
                .zip(tokens)
                .filter_map(|(choice, words)| words.contains(&query).then_some(choice))
                .collect::<Vec<_>>()
        };
        (!choices.is_empty()).then_some((
            Menu {
                choices,
                label: lang.t("Вставить блок", "Insert block"),
                vertical: true,
                range: end - prefix.len()..end,
                table: false,
            },
            lang,
        ))
    }

    pub(super) fn prepaint_slash_menu(
        editor: &Entity<Self>,
        layout: &super::Layout,
        win: &mut Window,
        cx: &mut App,
    ) {
        let view = editor.read(cx);
        if view.reference_popup.is_some()
            || !(view.focus.is_focused(win) || view.menu.button_focused(win))
        {
            return;
        }
        let Some((menu, lang)) = view.slash_menu() else {
            return;
        };
        let caret = layout.caret(menu.range.end);
        let visible = view.visible_menu_area(layout, cx);
        if caret.top() < visible.top() || caret.bottom() > visible.bottom() {
            return;
        }
        let area = win.viewport_size();
        let columns = if area.height < px(350.) { 2 } else { 1 };
        let width = px(230. * columns as f32).min((area.width - INSET * 2.).max(px(1.)));
        let bounds = place_menu(caret, menu.size(width, columns), area, false, false);
        editor.update(cx, |view, cx| {
            view.menu
                .handles
                .resize_with(menu.choices.len(), || cx.focus_handle());
            let mut element = view
                .menu_panel(
                    menu,
                    bounds,
                    columns,
                    0,
                    view.menu.active,
                    false,
                    false,
                    layout.task_palette(),
                    lang,
                    win,
                    cx,
                )
                .into_any_element();
            // Use this frame's caret to place the popup while preserving the
            // editor's focus ancestry and drawing above the scroll viewport.
            element.layout_as_root(AvailableSpace::min_size(), win, cx);
            win.defer_draw(element, Point::default(), 4, None);
        });
    }

    fn apply_menu(
        &mut self,
        command: Command,
        range: Range<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(md) = &self.doc.source else { return };
        if matches!(command, Above | Below) {
            self.menu.adjacent = Some(usize::from(command == Below));
            self.menu.active = 0;
            // The child has no focus node until it is drawn. Keep routing
            // arrows and Enter through the editor, and let F2 enter its rows.
            self.focus.focus(win, cx);
            cx.notify();
            return;
        }
        let command = match (self.menu.adjacent, command) {
            (Some(index), Insert(template)) => Adjacent {
                above: index == 0,
                template,
            },
            _ => command,
        };
        if let Some((patch, caret)) = md.command(range, command) {
            self.doc.patch(patch, caret);
            self.changed(win, cx);
        }
        self.menu.reset();
        self.focus.focus(win, cx);
        cx.notify();
    }

    fn dismiss_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.menu.cancel_drag();
        if let Some(trigger) = self.menu.adjacent.take() {
            self.menu.active = trigger;
            self.menu.handles[trigger].focus(win, cx);
        } else {
            let block = self.menu.block.take().is_some();
            self.menu.hidden = true;
            if let Some(grip) = self.menu.grip.as_ref().filter(|_| block) {
                grip.focus(win, cx);
            } else {
                self.focus.focus(win, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(
            key,
            "f2" | "escape" | "up" | "down" | "left" | "right" | "enter" | "space"
        ) {
            return false;
        }
        let menu = self
            .context_menu()
            .or_else(|| self.slash_menu().map(|(menu, _)| menu));
        if key == "f2"
            && self.compact_markdown
            && menu.is_none()
            && self.doc.marked.is_none()
            && let Some(start) = self
                .doc
                .source
                .as_ref()
                .and_then(|md| md.block_start(self.doc.selected.head))
            && self.menu_anchor_visible(start, cx)
        {
            self.menu.reset();
            self.menu.block = Some(start);
            cx.notify();
            return true;
        }
        let Some(menu) = menu else {
            return false;
        };
        if self.compact_markdown
            && self.layout.is_some()
            && !self.menu_anchor_visible(self.menu.block.unwrap_or(self.doc.selected.head), cx)
        {
            // After a scroll the menu can be outside the form's viewport.
            // Its keyboard state must not consume input while it is hidden.
            let restore_focus = self.menu.button_focused(window);
            self.menu.reset();
            self.menu.hidden = true;
            if restore_focus {
                self.focus.focus(window, cx);
            }
            cx.notify();
            return key == "escape";
        }
        let start = if self.menu.adjacent.is_some() {
            BLOCK.len()
        } else {
            0
        };
        let len = menu.choices.len();
        let selected = self
            .menu
            .handles
            .iter()
            .skip(start)
            .take(len)
            .position(|h| h.is_focused(window));
        match key {
            "f2" => {
                if self.layout.is_some()
                    && let Some(handle) = self.menu.handles.get(start)
                {
                    self.menu.active = 0;
                    handle.focus(window, cx);
                }
            }
            "escape" => self.dismiss_menu(window, cx),
            "up" | "down" | "left" | "right"
                if selected.is_some() || (menu.vertical && matches!(key, "up" | "down")) =>
            {
                let prev = matches!(key, "up" | "left");
                self.menu.active =
                    (selected.unwrap_or(self.menu.active) + if prev { len - 1 } else { 1 }) % len;
                if selected.is_some()
                    && let Some(h) = self.menu.handles.get(start + self.menu.active)
                {
                    h.focus(window, cx);
                }
            }
            "enter" | "space" if selected.is_some() || (key == "enter" && menu.vertical) => {
                let index = selected.unwrap_or(self.menu.active).min(len - 1);
                self.apply_menu(menu.choices[index].0, menu.range, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn drag_block(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let (_, _, vertical) = self.markdown_insets();
        let Some(drag) = &mut self.menu.drag else {
            return false;
        };
        let Some((md, layout)) = self.doc.source.as_ref().zip(self.layout.as_ref()) else {
            return false;
        };
        if drag.target.is_none() && (drag.origin.y - pos.y).abs() < px(4.) {
            return true;
        }
        let mut target = None;
        for (index, block) in md.block_ranges().enumerate() {
            let top = layout.caret(block.start);
            let bottom = layout.caret(block.end);
            if pos.y < (top.top() + bottom.bottom()) * 0.5 {
                target = Some((
                    index,
                    layout.local_caret(block.start).top() + vertical - px(2.),
                ));
                break;
            }
            target = Some((
                index + 1,
                layout.local_caret(block.end).bottom() + vertical + px(2.),
            ));
        }
        drag.target = target;
        cx.notify();
        true
    }

    pub(super) fn drop_block(&mut self, win: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.menu.drag.take() else {
            return false;
        };
        if let Some((gap, _)) = drag.target {
            if let Some((patch, caret)) = self
                .doc
                .source
                .as_ref()
                .and_then(|md| md.drop_block(drag.pos, gap))
            {
                self.doc.patch(patch, Some(caret));
                self.changed(win, cx);
            }
            self.focus.focus(win, cx);
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        false
    }

    fn block_control(
        &self,
        lang: Language,
        p: Palette,
        pos: usize,
        y: Pixels,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (left, width) = self.block_grip();
        p.button(
            "block-control",
            lang.t("Действия с блоком", "Block actions"),
        )
        .track_focus(self.menu.grip.as_ref().unwrap())
        .focus_visible(|s| s.bg(p.active).text_color(p.ink))
        .absolute()
        .top(y)
        .left(left)
        .w(width)
        .h(px(24.))
        .rounded(px(6.))
        .cursor_grab()
        .occlude()
        .child(icon(include_bytes!("icons/GripVertical.svg"), 15.).text_color(p.ink))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                editor.selecting = false;
                editor.menu.drag = Some(BlockDrag {
                    origin: event.position,
                    pos,
                    target: None,
                });
                cx.stop_propagation();
            }),
        )
        .on_click(cx.listener(move |editor, _, win, cx| {
            if editor.compact_markdown && editor.menu.block == Some(pos) {
                editor.dismiss_menu(win, cx);
            } else {
                editor.menu.reset();
                editor.menu.block = Some(pos);
                editor.focus.focus(win, cx);
            }
            cx.notify();
        }))
    }

    fn block_grip(&self) -> (Pixels, Pixels) {
        if self.compact_markdown {
            (px(2.), px(20.))
        } else {
            (px(5.), px(23.))
        }
    }

    fn grip_bounds(&self, layout: &super::Layout, start: usize) -> Bounds<Pixels> {
        let (left, width) = self.block_grip();
        let (text_left, _, _) = self.markdown_insets();
        let caret = layout.caret(start);
        Bounds::new(
            point(
                layout.viewport_bounds().left() - text_left + left,
                caret.top(),
            ),
            size(width, px(24.)),
        )
    }

    #[cfg(all(test, windows))]
    pub(crate) fn block_grip_bounds(&self) -> Option<Bounds<Pixels>> {
        let pos = self.menu.block.unwrap_or(self.doc.selected.head);
        let start = self.doc.source.as_ref()?.block_start(pos)?;
        Some(self.grip_bounds(self.layout.as_ref()?, start))
    }

    #[cfg(all(test, windows))]
    pub(crate) fn block_menu_rows(&self) -> Vec<Bounds<Pixels>> {
        self.menu.rows.borrow().clone()
    }

    #[cfg(all(test, windows))]
    pub(crate) fn revealed_block_rows(
        editor: &Entity<Self>,
        win: &mut Window,
        cx: &mut App,
    ) -> Vec<Bounds<Pixels>> {
        // Hidden windows have no presentation loop. Fully reveal the hit
        // region before clicking an option. Keyboard tests deliberately
        // still run on the opening frame, including nested Escape.
        std::thread::sleep(std::time::Duration::from_millis(240));
        win.refresh();
        win.draw(cx).clear(cx);
        editor.read(cx).block_menu_rows()
    }

    fn menu_anchor_visible(&self, pos: usize, cx: &App) -> bool {
        self.layout.as_ref().is_some_and(|layout| {
            let visible = self.visible_menu_area(layout, cx);
            let caret = layout.caret(pos);
            caret.top() >= visible.top() && caret.bottom() <= visible.bottom()
        })
    }

    fn visible_menu_area(&self, layout: &super::Layout, cx: &App) -> Bounds<Pixels> {
        let visible = layout.viewport_bounds();
        if let Some((scroll, top, bottom)) =
            self.document_scroll.as_ref().and_then(|scroll| scroll(cx))
        {
            let mut viewport = scroll.bounds();
            viewport.origin.y += top;
            viewport.size.height -= top + bottom;
            visible.intersect(&viewport)
        } else {
            visible
        }
    }

    pub(super) fn controls(
        &mut self,
        layout: &super::Layout,
        win: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let lang = self.markdown_lang?;
        let md = self.doc.source.as_ref()?;
        let pos = self.menu.block.unwrap_or(self.doc.selected.head);
        let caret = layout.caret(pos);
        let visible = self.visible_menu_area(layout, cx);
        let p = self
            .refs
            .as_ref()
            .and_then(|r| r.palette)
            .unwrap_or_else(|| Palette::new(win.text_style().color.l > 0.5));
        let mut overlay = div().absolute().inset_0();
        let block_start = md.block_start(pos);
        let (left, right, vertical) = self.markdown_insets();
        if let Some(start) = block_start {
            self.menu.grip.get_or_insert_with(|| cx.focus_handle());
            let y = layout.local_caret(start).origin.y + vertical;
            overlay = overlay.child(self.block_control(lang, p, start, y, cx));
        }
        if let Some((_, top)) = self.menu.drag.as_ref().and_then(|d| d.target) {
            return Some(
                overlay.cursor_grabbing().child(
                    div()
                        .absolute()
                        .left(left)
                        .right(right)
                        .top(top)
                        .h(px(2.))
                        .rounded_full()
                        .bg(p.accent),
                ),
            );
        }
        #[cfg(all(test, windows))]
        {
            self.menu.rows.borrow_mut().clear();
            self.menu.parent_rows.borrow_mut().clear();
        }
        let Some(menu) = self.context_menu().filter(|_| {
            self.focus.contains_focused(win, cx)
                && caret.top() >= visible.top()
                && caret.bottom() <= visible.bottom()
        }) else {
            return Some(overlay);
        };
        let area = win.viewport_size();
        let block = self.menu.block.is_some();
        let child = self.menu.adjacent;
        let anchor = if block {
            self.grip_bounds(layout, block_start.unwrap_or(pos))
        } else if let Some(anchor) = menu.table.then(|| layout.table_anchor(pos)).flatten() {
            Bounds::new(
                point(anchor.x, anchor.y.max(visible.top())),
                Size::default(),
            )
        } else {
            caret
        };
        let is_short = area.height < px(350.);
        let max_width = (area.width - INSET * 2.).max(px(1.));
        let parent_width = px(230.).min(if area.height < px(312.) {
            (max_width - GAP) / 2.
        } else {
            max_width
        });
        if let Some(trigger) = child {
            let parent = Menu {
                vertical: true,
                table: false,
                label: lang.t("Действия с блоком", "Block actions"),
                range: menu.range.clone(),
                choices: BLOCK.to_vec(),
            };
            let parent_bounds = place_menu(anchor, parent.size(parent_width, 1), area, true, false);
            let below = parent_bounds.bottom() + GAP;
            let above = parent_bounds.top() - GAP;
            let side_y = parent_bounds.top() + px(4. + trigger as f32 * 35.);
            let columns = if is_short { 2 } else { 1 };
            let desired = menu.size(max_width.min(px(230. * columns as f32)), columns);
            let child_bounds = if below + desired.height <= area.height - INSET {
                fit_menu(point(parent_bounds.left(), below), desired, area)
            } else if above - desired.height >= INSET {
                fit_menu(
                    point(parent_bounds.left(), above - desired.height),
                    desired,
                    area,
                )
            } else {
                let right = parent_bounds.right() + GAP;
                let left = parent_bounds.left() - GAP;
                let room_right = area.width - INSET - right;
                let room_left = left - INSET;
                let use_right = room_right >= room_left;
                let width = desired.width.min(room_right.max(room_left).max(px(1.)));
                let x = if use_right { right } else { left - width };
                fit_menu(point(x, side_y), size(width, desired.height), area)
            };
            self.menu
                .handles
                .resize_with(BLOCK.len() + ADD.len(), || cx.focus_handle());
            let parent = self.menu_panel(
                parent,
                parent_bounds,
                1,
                0,
                trigger,
                true,
                false,
                p,
                lang,
                win,
                cx,
            );
            let child = self.menu_panel(
                menu,
                child_bounds,
                columns,
                BLOCK.len(),
                self.menu.active,
                false,
                true,
                p,
                lang,
                win,
                cx,
            );
            overlay = overlay
                .child(deferred(parent).with_priority(4))
                .child(deferred(child).with_priority(5));
        } else {
            let width = if block { parent_width } else { max_width };
            let bounds = place_menu(
                anchor,
                menu.size(width, 1),
                area,
                block || menu.table,
                !menu.vertical,
            );
            self.menu
                .handles
                .resize_with(menu.choices.len(), || cx.focus_handle());
            let panel = self.menu_panel(
                menu,
                bounds,
                1,
                0,
                self.menu.active,
                block,
                false,
                p,
                lang,
                win,
                cx,
            );
            overlay = overlay.child(deferred(panel).with_priority(4));
        }
        Some(overlay)
    }

    fn menu_panel(
        &self,
        menu: Menu,
        bounds: Bounds<Pixels>,
        columns: usize,
        offset: usize,
        active: usize,
        actions: bool,
        child: bool,
        p: Palette,
        lang: Language,
        win: &Window,
        cx: &Context<Self>,
    ) -> Anchored {
        let panel = div();
        #[cfg(all(test, windows))]
        let panel = {
            let rows = if actions && self.menu.adjacent.is_some() {
                self.menu.parent_rows.clone()
            } else {
                self.menu.rows.clone()
            };
            panel.on_children_prepainted(move |children, _, _| {
                *rows.borrow_mut() = children;
            })
        };
        let mut panel = panel
            .id(("markdown-menu", offset))
            .role(if actions { Role::Menu } else { Role::Group })
            .aria_label(menu.label)
            .flex()
            .p(px(4.))
            .rounded(px(12.))
            .occlude()
            .bg(p.card)
            .text_color(p.ink)
            .shadow(p.floating_shadow())
            .gap(px(if menu.vertical { 3. } else { 2. }))
            .w(bounds.size.width)
            .h(bounds.size.height)
            .when(menu.vertical && columns == 1, |d| d.flex_col())
            .when(columns == 2, |d| d.flex_wrap())
            .when(!actions || self.menu.adjacent.is_none(), |d| {
                d.on_mouse_down_out(cx.listener(move |editor, event: &MouseDownEvent, win, cx| {
                    if editor.compact_markdown
                        && !child
                        && let Some((pos, layout)) = editor.menu.block.zip(editor.layout.as_ref())
                        && editor.grip_bounds(layout, pos).contains(&event.position)
                    {
                        return;
                    }
                    editor.dismiss_menu(win, cx);
                    if child {
                        win.prevent_default();
                        cx.stop_propagation();
                    }
                }))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let row_width = if columns == 2 {
            ((bounds.size.width - px(11.)) / 2.).floor()
        } else {
            bounds.size.width - px(8.)
        };
        let show_label = menu.vertical && row_width >= px(134.);
        let short = row_width < px(192.);
        for (i, (cmd, svg, ru, en)) in menu.choices.into_iter().enumerate() {
            let label = lang.t(ru, en);
            let caption = if short {
                match &cmd {
                    Above => lang.t("Вставить выше", "Insert above"),
                    Below => lang.t("Вставить ниже", "Insert below"),
                    Duplicate => lang.t("Дублировать", "Duplicate"),
                    Delete => lang.t("Удалить", "Delete"),
                    Insert("1. ") => lang.t("Нумерация", "Numbered list"),
                    _ => label,
                }
            } else {
                label
            };
            let range = menu.range.clone();
            let handle = &self.menu.handles[offset + i];
            let task_list = cmd == TaskList
                && self
                    .doc
                    .source
                    .as_ref()
                    .is_some_and(|md| md.task_id_at(range.start).is_some());
            let glyph = icon(svg, 16.);
            #[cfg(not(feature = "dock-filter"))]
            let glyph = glyph.text_color(p.ink);
            let button = p
                .button(("format", i), label)
                .when(actions, |d| d.role(Role::MenuItem))
                .when(cmd == TaskList, |d| d.aria_toggled(task_list.into()))
                .track_focus(handle)
                .tab_stop(!actions || self.menu.adjacent.is_none())
                .flex_none()
                .h(px(32.))
                .rounded(px(8.))
                .when(!menu.vertical, |d| d.w(px(32.)))
                .when(show_label, |d| d.px(px(8.)).justify_start().min_w_0())
                .when(columns == 2, |d| d.w(row_width))
                .when(
                    task_list || (menu.vertical && i == active) || handle.is_focused(win),
                    |d| d.bg(p.active),
                )
                .child(glyph)
                .when(!show_label || short, |d| {
                    d.tooltip(crate::appearance::hint(label, p))
                })
                .when(show_label, |d| {
                    d.child(div().truncate().min_w_0().child(caption))
                })
                .on_mouse_down(MouseButton::Left, |_, win, cx| {
                    win.prevent_default();
                    cx.stop_propagation()
                })
                .on_click(cx.listener(move |editor, _, win, cx| {
                    editor.apply_menu(cmd, range.clone(), win, cx)
                }));
            panel = panel.child(button);
        }
        // A submenu can open before its parent settles. Reveal the surface
        // from the fixed anchor without moving the rows underneath the pointer.
        let panel = if (actions || child) && !resona_platform::preferences::current().reduce_motion
        {
            div()
                .w(bounds.size.width)
                .h(bounds.size.height)
                .child(panel.flex_none())
                .with_spring(
                    ("block-menu-reveal", offset),
                    SpringAnimation::new(crate::motion::POPUP_SPRING)
                        .to(1_f32)
                        .from(0_f32)
                        .with_epsilon(crate::motion::POPUP_EPSILON),
                    move |surface, amount| {
                        surface.when(amount < 1., |d| {
                            d.h((bounds.size.height * amount).max(px(1.)))
                                .rounded(px(12.))
                                .overflow_hidden()
                        })
                    },
                )
                .into_any_element()
        } else {
            let travel = if bounds.top() >= px(16.) { -6. } else { 6. };
            crate::motion::enter_anchored(("editor-menu-in", offset), panel, travel)
        };
        anchored().position(bounds.origin).child(panel)
    }
}

impl Menu {
    fn size(&self, width: Pixels, columns: usize) -> Size<Pixels> {
        let rows = self.choices.len().div_ceil(columns) as f32;
        if self.vertical {
            size(width, px(5. + rows * 35.))
        } else {
            size(width.min(px(6. + rows * 34.)), px(40.))
        }
    }
}

fn fit_menu(origin: Point<Pixels>, size: Size<Pixels>, area: Size<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(
            origin
                .x
                .clamp(INSET, (area.width - size.width - INSET).max(INSET)),
            origin
                .y
                .clamp(INSET, (area.height - size.height - INSET).max(INSET)),
        ),
        size,
    )
}

fn place_menu(
    anchor: Bounds<Pixels>,
    size: Size<Pixels>,
    area: Size<Pixels>,
    align_left: bool,
    prefer_above: bool,
) -> Bounds<Pixels> {
    let x = anchor.left() - if align_left { size.width + GAP } else { px(0.) };
    let below = anchor.bottom() + GAP;
    let above = anchor.top() - size.height - GAP;
    let y = if above >= INSET && (prefer_above || below + size.height > area.height - INSET) {
        above
    } else {
        below
    };
    fit_menu(point(x, y), size, area)
}
