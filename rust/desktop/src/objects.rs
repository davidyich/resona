mod analysis;
mod documents;
pub(crate) mod form;
mod graph;
mod icons;
mod index_cache;
mod layout;
mod palette;
pub(crate) mod picker;
mod review;
#[cfg(all(test, windows))]
pub(crate) use review::render_test::click as test_click;
#[cfg(all(test, windows, feature = "gpu-probe", feature = "dock-filter"))]
mod sections;
mod settings;
mod thumbnails;
mod type_filter;
mod types;

use crate::{
    Resona,
    detail::Tab,
    editor::{Editor, EditorEvent},
    provider::type_options,
    style::{Language, icon},
};
use form::Form;
use gpui::{prelude::*, *};
use index_cache as cache;
use palette::ObjectCardColors;
use resona_library::{
    Entry,
    objects::{
        default_icon, groups, topic_enabled, topic_key, topic_type_key, type_catalog, type_label,
    },
};
use serde_json::{Value, json};
use std::{cell::Cell, collections::HashSet, rc::Rc, time::Instant};
use type_filter::TypeFilter;
use types::StyleEdit;

const OBJECT_CONTROL_HEIGHT: f32 = 34.;
const OBJECT_TOOLBAR_PADDING: f32 = 12.;
const OBJECT_TOOLBAR_COMPACT_GAP: f32 = 5.;

impl crate::style::Palette {
    pub(crate) fn object_toolbar_fills(
        self,
        selected: bool,
    ) -> (gpui::Background, gpui::Background) {
        let dark = self.ink.l > 0.5;
        let (fill, hover): (Hsla, Hsla) = if self.glass {
            let pigment = if dark { white() } else { black() };
            let (fill, hover) = match (dark, selected) {
                (true, false) => (0.11, 0.17),
                (true, true) => (0.19, 0.25),
                (false, false) => (0.065, 0.105),
                (false, true) => (0.135, 0.175),
            };
            (pigment.opacity(fill), pigment.opacity(hover))
        } else {
            let (fill, hover) = match (dark, selected) {
                (true, false) => (0x242426, 0x303033),
                (true, true) => (0x38383b, 0x444448),
                (false, false) => (0xfafafa, 0xf1f1f3),
                (false, true) => (0xe9e9eb, 0xdedee1),
            };
            (rgb(fill).into(), rgb(hover).into())
        };
        (fill.into(), hover.into())
    }
}

fn object_toolbar_stacked(width: Pixels) -> bool {
    width <= px(445.)
}

fn object_controls_bottom(width: Pixels) -> Pixels {
    px(OBJECT_TOOLBAR_PADDING
        + OBJECT_CONTROL_HEIGHT
        + if object_toolbar_stacked(width) {
            OBJECT_TOOLBAR_COMPACT_GAP + OBJECT_CONTROL_HEIGHT
        } else {
            0.
        })
}

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Match β16's exact start before considering a containing or nearest turn.
/// A specified channel must never fall back to another speaker.
pub(crate) fn segment_index(
    segments: &[resona_library::Segment],
    at: f64,
    channel: Option<&str>,
) -> Option<usize> {
    let mut best = None;
    let mut distance = f64::INFINITY;
    for (i, segment) in segments.iter().enumerate() {
        if channel.is_some_and(|c| c != segment.channel) {
            continue;
        }
        if segment.start == at {
            return Some(i);
        }
        let delta = if segment.start <= at && at <= segment.end {
            0.
        } else {
            (segment.start - at).abs()
        };
        if delta < distance {
            best = Some(i);
            distance = delta
        }
    }
    best
}

fn source_time(topic: &Value, entry: &Entry) -> Option<f64> {
    let segment = topic["channel"].is_string()
        || (topic["origin"] != "manual" && !topic["noteQuote"].is_string());
    topic["at"]
        .as_f64()
        .filter(|_| segment && !entry.segments.is_empty() && topic["file"].is_null())
}
fn day_label(day: jiff::civil::Date, l: Language) -> String {
    let locale = match l {
        Language::Ru => resona_assistant::Locale::Ru,
        Language::En => resona_assistant::Locale::En,
    };
    resona_assistant::day_label(day, locale)
}
fn extra<'a>(e: &'a Entry, key: &str) -> &'a Value {
    e.extra.get(key).unwrap_or(&Value::Null)
}
pub(crate) fn symbol(name: &str) -> &'static [u8] {
    icons::SYMBOLS
        .iter()
        .find(|i| i.id == name)
        .unwrap_or(&icons::SYMBOLS[7])
        .data
}

#[derive(Clone)]
struct Target {
    entry: String,
    revision: i64,
    topic: Value,
}
impl Target {
    fn new(e: &Entry, topic: &Value) -> Self {
        Self {
            entry: e.id.clone(),
            revision: e.updated_at,
            topic: topic.clone(),
        }
    }
    fn id(&self) -> &str {
        string(&self.topic["id"])
    }
}
enum Dialog {
    Document(documents::Review),
    Graph,
    Filter,
    Types,
    Extraction(settings::Extraction),
    Style(Box<StyleEdit>),
    Editor(Box<Form>),
    Delete(Target),
    Link(String, i64, Entity<Editor>),
}
#[derive(Default)]
pub struct Objects {
    cache: cache::Cache,
    review: review::Review,
    thumbnails: thumbnails::Thumbnails,
    // The compact status selects the earliest unfinished analysis, as in
    // β16's Set. Only running jobs are retained here.
    analyses: Vec<(String, std::sync::Arc<()>)>,
    graph: graph::Graph,
    graph_mode: bool,
    filter: TypeFilter,
    filter_anchor: Rc<Cell<Bounds<Pixels>>>,
    extraction_anchor: Rc<Cell<Bounds<Pixels>>>,
    extraction_focus: std::cell::OnceCell<FocusHandle>,
    filter_focus: Option<FocusHandle>,
    filter_list_focus: Option<FocusHandle>,
    filter_picker: crate::picker::Cursor,
    dialog_scroll: ScrollHandle,
    types_scroll: ScrollHandle,
    panel_scrollbar: crate::scrollbar::Scrollbar,
    dialog: Option<Dialog>,
    history: Vec<Target>,
    cursor: usize,
    source: Option<String>,
}
impl Objects {
    pub(crate) fn graph_options_open(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::Graph))
    }
    pub fn has_editor(&self) -> bool {
        self.dialog.is_some()
    }
    fn close_dialog(&mut self) {
        if matches!(self.dialog, Some(Dialog::Style(_))) {
            self.dialog = Some(Dialog::Types);
        } else {
            self.dismiss()
        }
    }
    fn dismiss(&mut self) {
        self.dialog = None;
        self.types_scroll.set_offset(Point::default());
        self.dialog_scroll.set_offset(Point::default());
        self.history.clear();
        self.cursor = 0;
        self.source = None;
    }
}

fn input(value: String, label: &'static str, cx: &mut Context<Resona>) -> Entity<Editor> {
    let editor = cx.new(|cx| Editor::new(value, label.into(), false, cx).label(label));
    observe_input(editor, cx)
}

// The scroll container has a 5 px bleed for editor handles. Its visible
// edge must agree with the padding used in object_scroll_area: a larger
// exclusion can hide the entire first-line menu on compact task forms.
const PANEL_SCROLL_BLEED: Pixels = px(5.);

pub(crate) fn panel_editor_scroll(
    scroll: &ScrollHandle,
) -> impl Fn(&App) -> Option<(ScrollHandle, Pixels, Pixels)> + use<> {
    let scroll = scroll.clone();
    move |_| Some((scroll.clone(), PANEL_SCROLL_BLEED, PANEL_SCROLL_BLEED))
}

fn observe_input(editor: Entity<Editor>, cx: &mut Context<Resona>) -> Entity<Editor> {
    cx.subscribe(&editor, |app, field, event, cx| {
        let changed = match &app.objects.dialog {
            Some(Dialog::Editor(edit)) if edit.observes(&field) => {
                if matches!(event, EditorEvent::Change) {
                    edit.input_changed(app, cx)
                } else {
                    true
                }
            }
            Some(Dialog::Link(_, _, query)) if *query == field => true,
            _ => false,
        };
        if !changed {
            return;
        }
        match event {
            EditorEvent::Escape => app.objects.close_dialog(),
            EditorEvent::Submit => {
                if let Some(Dialog::Editor(_)) = app.objects.dialog {
                    app.save_object_form(cx)
                }
            }
            EditorEvent::Change => {}
        }
        cx.notify();
    })
    .detach();
    editor
}

impl Resona {
    fn object_label(&self, topic: &Value) -> String {
        topic["customType"]
            .as_str()
            .unwrap_or_else(|| type_label(string(&topic["type"]), self.lang == Language::Ru, false))
            .into()
    }
    pub(crate) fn object_color(&self, name: &str) -> Hsla {
        let pair = match name {
            "gray" => (0x62646b, 0xb2b4bc),
            "red" => (0xce3844, 0xff767e),
            "orange" => (0xc45312, 0xff9a54),
            "amber" => (0xa77100, 0xedc04d),
            "green" => (0x18854c, 0x61d398),
            "teal" => (0x00828a, 0x50cdd2),
            "blue" => (0x216ad2, 0x70acff),
            "purple" => (0x8050d1, 0xbc91ff),
            "pink" => (0xc43782, 0xff86bb),
            _ => return self.palette.accent,
        };
        rgb(if self.palette.ink.l > 0.5 {
            pair.1
        } else {
            pair.0
        })
        .into()
    }
    fn saved_type_style(&self, key: &str) -> Option<&Value> {
        list(&self.profile.library.settings()["topicStyles"])
            .iter()
            .find(|s| s["key"] == key)
    }

    pub(crate) fn type_symbol(&self, key: &str, side: f32) -> Svg {
        let (data, color) = self.type_glyph(key);
        icon(data, side).text_color(color)
    }

    pub(crate) fn type_glyph(&self, key: &str) -> (&'static [u8], Hsla) {
        let saved = self.saved_type_style(key);
        let id = saved
            .and_then(|s| s["icon"].as_str())
            .unwrap_or_else(|| default_icon(key));
        let color = saved.and_then(|s| s["color"].as_str()).unwrap_or("accent");
        (symbol(id), self.object_color(color))
    }
    pub(crate) fn object_symbol(&self, topic: &Value, side: f32) -> Svg {
        self.type_symbol(&topic_type_key(topic), side)
    }
    fn object_error(&mut self, error: resona_library::Error) {
        let l = self.lang;
        self.error = Some(match error {
            resona_library::Error::Changed => l
                .t(
                    "Запись изменилась. Откройте её ещё раз.",
                    "Recording changed. Reopen it and try again.",
                )
                .into(),
            resona_library::Error::InvalidEntry => l
                .t("Проверьте поля объекта.", "Check object fields.")
                .into(),
            _ => error.to_string(),
        })
    }
    fn inspect_primary(&mut self, key: &str, cx: &mut Context<Self>) {
        let index = groups(&self.profile.library);
        if let Some(g) = index.iter().find(|g| g.key == key) {
            let target = Target::new(g.primary.entry, g.primary.topic);
            self.inspect_object(target, cx);
        }
    }
    pub fn open_object(&mut self, entry_id: &str, topic_id: &str, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        if let Some(e) = lib.get(entry_id)
            && let Some(o) = e
                .objects
                .iter()
                .find(|o| o["id"] == topic_id && topic_enabled(lib.settings(), o))
        {
            self.inspect_object(Target::new(e, o), cx);
        }
    }
    fn inspect_object(&mut self, target: Target, cx: &mut Context<Self>) {
        if !self.can_leave_form(cx) {
            return;
        }
        self.objects.history.truncate(self.objects.cursor + 1);
        self.objects.history.push(target.clone());
        self.objects.cursor = self.objects.history.len() - 1;
        self.object_form(Some(target), cx)
    }
    pub(crate) fn show_source(
        &mut self,
        id: String,
        at: Option<f64>,
        channel: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_leave_form(cx) {
            return;
        }
        if let Some(e) = self.profile.library.get(&id) {
            self.tab = if at.is_some() && !e.segments.is_empty() {
                Tab::Transcript
            } else {
                Tab::Note
            };
            self.editing = None;
            self.objects.dialog = None;
            self.objects.source = Some(id.clone());
            self.current = Some(id);
            if let Some(at) = at {
                self.refresh_transport(cx);
                self.seek_player(at, cx);
                self.focus_segment(at, channel, cx)
            }
            cx.notify();
        }
    }
    pub fn close_objects_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(Dialog::Style(edit)) = &mut self.objects.dialog
            && edit.destination.handle_navigation(false, window, cx)
        {
            return true;
        }
        if self.close_material(false, cx) {
            return true;
        }
        if !self.objects.has_editor() && !self.objects.graph.cancel() {
            return false;
        }
        let trigger = match self.objects.dialog {
            Some(Dialog::Filter) => self.objects.filter_focus.as_ref(),
            Some(Dialog::Extraction(_)) => self.objects.extraction_focus.get(),
            Some(Dialog::Graph) => self.objects.graph.options_focus.as_ref(),
            _ => None,
        };
        trigger.unwrap_or(&self.focus).focus(window, cx);
        self.objects.close_dialog();
        cx.notify();
        true
    }
    fn object_input(&self, label: &'static str, editor: &Entity<Editor>, height: f32) -> Div {
        self.object_field(label, editor, div().h(px(height)).px(px(10.)))
    }

    fn object_textarea(&self, label: &'static str, editor: &Entity<Editor>) -> Div {
        self.object_field(label, editor, div().px(px(10.)).py(px(8.)))
    }

    fn object_field(&self, label: &'static str, editor: &Entity<Editor>, field: Div) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .when(!label.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(13.))
                        .text_color(self.palette.muted)
                        .child(label),
                )
            })
            .child(
                field
                    .w_full()
                    .rounded(px(9.))
                    .bg(self.palette.active)
                    .child(editor.clone()),
            )
    }
    fn object_dialog(&self, title: &str) -> Stateful<Div> {
        self.object_panel(title)
            .max_h_full()
            .overflow_y_scroll()
            .track_scroll(&self.objects.dialog_scroll)
    }

    fn object_panel(&self, title: &str) -> Stateful<Div> {
        div()
            .id("object-dialog")
            .role(Role::Dialog)
            .aria_label(title.to_owned())
            .w(px(620.))
            .max_w_full()
            .max_h((self.profile.size.height - px(36.)).max(px(0.)))
            .bg(self.palette.card)
            .shadow(self.palette.floating_shadow())
            .rounded(px(18.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(14.))
    }

    pub(crate) fn object_scroll_area(
        &self,
        id: &'static str,
        scroll: &ScrollHandle,
        body: Div,
    ) -> Div {
        div()
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .mr(px(-10.))
            .ml(px(-5.))
            .my(-PANEL_SCROLL_BLEED)
            .child(
                div()
                    .id(id)
                    .pl(px(5.))
                    .py(PANEL_SCROLL_BLEED)
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .pr(px(10.))
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .child(body.flex_none()),
            )
            .child(
                self.objects
                    .panel_scrollbar
                    .for_content(scroll, self.palette.ink),
            )
    }
    fn object_close(&self, cx: &Context<Self>) -> Stateful<Div> {
        self.palette
            .icon_button("close-object", self.lang.t("Закрыть", "Close"))
            .size(px(36.))
            .child(icon(include_bytes!("../art/X.svg"), 16.).text_color(self.palette.muted))
            .on_click(cx.listener(|app, _, win, cx| {
                app.close_objects_overlay(win, cx);
            }))
    }

    fn object_filters(&self) -> Vec<(String, String)> {
        let lib = &self.profile.library;
        let show_tasks = lib.settings()["showTasks"] != false;
        let mut values = vec![(
            String::new(),
            self.lang.t("Все типы", "All types").to_owned(),
        )];
        values.extend(
            self.objects
                .cache
                .catalog(lib)
                .iter()
                .filter(|item| type_filter::available(&item.key, show_tasks))
                .map(|item| {
                    (
                        item.key.clone(),
                        type_filter::label(item, self.lang).to_owned(),
                    )
                }),
        );
        values
    }

    fn open_object_filter(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let index = self
            .object_filters()
            .iter()
            .position(|(key, _)| self.objects.filter.selected(key))
            .unwrap_or(0);
        self.objects.dialog = Some(Dialog::Filter);
        self.objects.filter_picker.reset(index);
        self.objects.filter_picker.scroll.scroll_to_item(index);
        if let Some(focus) = &self.objects.filter_list_focus {
            focus.focus(win, cx);
        }
        cx.notify();
    }

    fn object_filter_popup(&self, cx: &Context<Self>) -> crate::picker::Panel {
        use crate::picker::Intent;
        let p = self.palette;
        let label = self.lang.t("Типы объектов", "Object types");
        let options = self.object_filters();
        let picker = &self.objects.filter_picker;
        let active = picker.index.min(options.len() - 1);
        let labels = options
            .iter()
            .map(|(_, name)| name.clone())
            .collect::<Vec<_>>();
        let mut rows = crate::picker::ExitRows::default();
        let children = options
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, (key, name))| {
                let selected = self.objects.filter.selected(&key);
                let glyph = if key.is_empty() {
                    (symbol("Shapes"), p.muted)
                } else {
                    self.type_glyph(&key)
                };
                type_options::control(p, ("object-filter-item", i), name.clone(), selected, true)
                    .tab_stop(false)
                    .when(i == active, |d| {
                        d.aria_active_descendant().bg(p.accent.opacity(0.14))
                    })
                    .map(|option| {
                        rows.row(option, move |row| {
                            type_options::face(
                                p,
                                row,
                                name.clone(),
                                icon(glyph.0, 15.).text_color(glyph.1).flex_none(),
                                selected,
                            )
                        })
                    })
                    .on_click(cx.listener(move |app, _, win, cx| {
                        if let Some(focus) = &app.objects.filter_list_focus {
                            focus.focus(win, cx);
                        }
                        app.objects.filter_picker.index = i;
                        app.objects.filter.toggle(&key);
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        let list = div()
            .id("object-filter-menu")
            .role(Role::Group)
            .aria_label(label)
            .w(px(240.))
            .p(px(4.))
            .occlude()
            .pr(crate::scrollbar::GUTTER)
            .gap(px(2.))
            .flex()
            .flex_col()
            .rounded(px(13.))
            .bg(p.popup_surface(28.))
            .shadow(p.floating_shadow())
            .when_some(self.objects.filter_list_focus.as_ref(), |d, focus| {
                d.track_focus(focus)
            })
            .children(children)
            // Keep focus on the menu before GPUI can focus the active checkbox.
            .capture_any_mouse_down(|ev, win, _| {
                if ev.button == MouseButton::Left {
                    win.prevent_default();
                }
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(move |app, event: &KeyDownEvent, win, cx| {
                let picker = &mut app.objects.filter_picker;
                match picker.key(event, &labels, active, true) {
                    Intent::Preview => picker.scroll.scroll_to_item(picker.index),
                    Intent::Choose(index) => {
                        if !event.is_held {
                            app.objects.filter.toggle(&options[index].0);
                        }
                    }
                    Intent::Close => {
                        app.close_objects_overlay(win, cx);
                    }
                    Intent::Tab => {
                        app.close_objects_overlay(win, cx);
                        if event.keystroke.modifiers.shift {
                            win.focus_prev(cx);
                        } else {
                            win.focus_next(cx);
                        }
                    }
                    Intent::Ignore => return,
                }
                win.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }));
        picker
            .panel(list, p.ink)
            .at(self.objects.filter_anchor.clone())
            .align_right()
            .limit(px(240.))
            .exit_rows(rows)
    }

    pub fn objects_overlay(&self, cx: &Context<Self>) -> Option<Div> {
        let dialog = self.objects.dialog.as_ref()?;
        let p = self.palette;
        let l = self.lang;
        let menu = match dialog {
            Dialog::Filter => Some(self.object_filter_popup(cx)),
            Dialog::Extraction(state) => Some(self.extraction_popup(state, cx)),
            _ => None,
        };
        if let Some(menu) = menu {
            return Some(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _, win, cx| {
                            app.close_objects_overlay(win, cx);
                            cx.stop_propagation()
                        }),
                    )
                    .child(menu),
            );
        }
        let panel = match dialog {
            Dialog::Document(review) => self.document_review(review, cx).into_any_element(),
            Dialog::Graph => self.graph_panel(cx).into_any_element(),
            Dialog::Editor(edit) => self.render_object_form(edit, cx).into_any_element(),
            Dialog::Style(edit) => self.render_style(edit, cx).into_any_element(),
            Dialog::Types => self.render_types(cx).into_any_element(),
            Dialog::Link(id, revision, query) => self
                .link_picker(id, *revision, query, cx)
                .into_any_element(),
            Dialog::Delete(target) => {
                let t = target.clone();
                let title = if t.topic["type"] == "task" {
                    l.t("Удалить задачу?", "Delete task?")
                } else {
                    l.t("Удалить объект?", "Delete object?")
                };
                let mut label = string(&t.topic["title"]).to_owned();
                if let Some(e) = self.profile.library.get(&t.entry)
                    && extra(e, "objectRecord") != true
                {
                    label.push_str(" · ");
                    label.push_str(&e.title)
                }
                self.object_dialog(title)
                    .role(Role::AlertDialog)
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(p.muted)
                                    .child(label),
                            ),
                    )
                    .child(
                        p.secondary_button("cancel-delete", l.t("Отмена", "Cancel"))
                            .h(px(36.))
                            .px(px(12.))
                            .child(l.t("Отмена", "Cancel"))
                            .on_click(cx.listener(|app, _, win, cx| {
                                app.close_objects_overlay(win, cx);
                            })),
                    )
                    .child(
                        p.control("confirm-delete", title)
                            .h(px(36.))
                            .px(px(12.))
                            .bg(rgb(0xbc303e))
                            .text_color(white())
                            .child(l.t("Удалить", "Delete"))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                if app.archive.busy() {
                                    app.notify_user(
                                        app.lang.t(
                                            "Дождитесь окончания синхронизации.",
                                            "Wait for sync to finish.",
                                        ),
                                        cx,
                                    );
                                    return;
                                }
                                let analyzing = app.analysis_ids().map(str::to_owned).collect();
                                match app.profile.library.remove_object_checked(
                                    &t.entry,
                                    t.revision,
                                    t.id(),
                                    &analyzing,
                                ) {
                                    Ok(()) => {
                                        app.close_objects_overlay(win, cx);
                                    }
                                    Err(e) => app.object_error(e),
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            }
            Dialog::Filter | Dialog::Extraction(_) => unreachable!("filter uses an anchored popup"),
        };
        // The graph popover sits over live controls without a blurred scrim.
        // Keep its anchor and material intact from the very first frame.
        let anchored = matches!(dialog, Dialog::Graph);
        let content = div()
            .max_h_full()
            .max_w_full()
            .flex()
            .relative()
            .child(panel)
            .when(
                matches!(dialog, Dialog::Delete(_) | Dialog::Link(..)),
                |d| {
                    d.child(
                        self.objects
                            .panel_scrollbar
                            .for_content(&self.objects.dialog_scroll, p.ink),
                    )
                },
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .when(!anchored, |d| d.bg(p.scrim()).map(crate::motion::shade))
                .flex()
                .items_center()
                .justify_center()
                .p(px(18.))
                .when(matches!(dialog, Dialog::Delete(_)), |d| {
                    d.items_end().pb(px(46.))
                })
                .when(anchored, |d| {
                    let anchor = self.objects.graph.options_anchor.get();
                    let size = self.profile.size;
                    let right = (size.width - anchor.right())
                        .clamp(px(8.), (size.width - px(300.)).max(px(8.)));
                    let below = (size.height - anchor.top() + px(8.))
                        .clamp(px(8.), (size.height - px(264.)).max(px(8.)));
                    d.items_end().justify_end().p(px(8.)).pr(right).pb(below)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, win, cx| {
                        app.close_objects_overlay(win, cx);
                        cx.stop_propagation()
                    }),
                )
                .child(if anchored {
                    crate::motion::enter_anchored("graph-options-in", content, 6.)
                } else {
                    p.enter("object-dialog", content, 200)
                }),
        )
    }
    pub(crate) fn objects_grid(&self) -> Option<impl IntoElement + use<>> {
        if self.page != crate::Page::Objects || self.current.is_some() {
            return None;
        }
        let (grid, animating_grid) = self
            .objects
            .graph
            .grid_level(self.objects.graph_mode, Instant::now());
        if grid == 0. && !animating_grid {
            return None;
        }
        let clearance = f32::from(self.dock_clearance);
        let ink = self.palette.muted;
        Some(
            canvas(
                |_, _, _| (),
                move |area, _, win, _| {
                    if grid > 0. {
                        graph::paint_grid(area, clearance, grid, ink, win);
                    }
                    if animating_grid {
                        win.request_animation_frame();
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub fn objects_page(&mut self, width: Pixels, height: Pixels, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let l = self.lang;
        let graph = self.objects.graph_mode;
        let filter_open = matches!(self.objects.dialog, Some(Dialog::Filter));
        let filter_focus = self
            .objects
            .filter_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.objects
            .filter_list_focus
            .get_or_insert_with(|| cx.focus_handle());
        let outer = ((width - px(794.)) / 2.).max(px(0.));
        let inset = outer + px(21.);
        let compact = width <= px(565.);
        self.objects.thumbnails.refresh(&self.profile.library);
        let prefs = self.profile.library.settings();
        let lib = &self.profile.library;
        let (filter, filter_value) = if self.objects.filter.is_empty() {
            self.objects.filter.captions(&[], l)
        } else {
            let catalog = self.objects.cache.catalog(lib);
            self.objects
                .filter
                .prune(&catalog, prefs["showTasks"] != false);
            self.objects.filter.captions(&catalog, l)
        };
        let kinds = &self.objects.filter;
        let mut page = div().relative().w_full().pb(px(112.));
        let (populated, empty) = if graph {
            let shown = self.objects.graph.update(
                &self.profile,
                &self.objects.cache,
                kinds,
                l,
                size(width, height + px(82.)),
                self.dock_clearance,
                cx,
            );
            page = page.h(height + px(30.)).pb(px(0.));
            (self.objects.graph.populated, !shown)
        } else {
            let index = self.objects.cache.index(lib);
            (
                index.populated(),
                index.timeline(lib, kinds).next().is_none(),
            )
        };
        if graph {
            page = page.child(self.graph_view(cx));
        }
        let dark = p.ink.l > 0.5;
        let overlay = |button: Stateful<Div>, active: bool| {
            let (fill, hover) = p.object_toolbar_fills(active);
            button
                .rounded(px(10.))
                .occlude()
                .bg(fill)
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| {
                    style.shadow(vec![
                        BoxShadow::new(px(0.), px(0.), p.accent)
                            .spread_radius(crate::style::EDGE_WIDTH)
                            .inset(),
                    ])
                })
        };
        let modes = div().flex().flex_none().gap(px(5.)).children(
            [
                (false, l.t("Лента", "Timeline"), icons::LIST),
                (true, l.t("Граф", "Graph"), symbol("Network")),
            ]
            .map(|(mode, label, img)| {
                let active = mode == graph;
                let ink = p.ink;
                p.control(("objects-mode", mode as usize), label)
                    .aria_toggled(active.into())
                    .px(px(if width <= px(322.) {
                        4.
                    } else if compact {
                        6.
                    } else {
                        10.
                    }))
                    .h(px(OBJECT_CONTROL_HEIGHT))
                    .text_color(ink)
                    .font_weight(FontWeight::MEDIUM)
                    .map(|s| overlay(s, active))
                    .when(!compact, |b| b.child(icon(img, 16.).text_color(ink)))
                    .child(label)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.objects.graph_mode == mode {
                            return;
                        }
                        app.objects
                            .graph
                            .fade_grid(app.objects.graph_mode, mode, Instant::now());
                        app.objects.graph_mode = mode;
                        app.objects.graph.leave();
                        cx.notify()
                    }))
            }),
        );
        let filters = div()
            .flex()
            .items_center()
            .justify_end()
            .min_w_0()
            .gap(px(5.))
            .when(object_toolbar_stacked(width), |s| s.w_full())
            .child(
                p.control("object-types", l.t("Типы объектов", "Object types"))
                    .h(px(OBJECT_CONTROL_HEIGHT))
                    .flex_none()
                    .px(px(8.))
                    .map(|s| overlay(s, false))
                    .child(icon(symbol("Shapes"), 16.).text_color(p.ink))
                    .when(width >= px(590.), |b| b.child(l.t("Типы", "Types")))
                    .when(width < px(590.), |b| {
                        b.tooltip(crate::appearance::hint(
                            l.t("Типы объектов", "Object types"),
                            p,
                        ))
                    })
                    .on_click(cx.listener(|app, _, _, cx| app.manage_object_types(cx))),
            )
            .child(
                p.control(
                    "object-filter",
                    l.t("Фильтр по типам объектов", "Filter by object type"),
                )
                .role(Role::ComboBox)
                .aria_value(filter_value)
                .aria_expanded(filter_open)
                .track_focus(&filter_focus)
                .h(px(OBJECT_CONTROL_HEIGHT))
                .px(px(9.))
                .min_w_0()
                .max_w(px(190.))
                .gap(px(7.))
                .map(|s| overlay(s, filter_open))
                .when(!kinds.as_str().is_empty(), |d| {
                    d.child(self.type_symbol(kinds.as_str(), 15.).flex_none())
                })
                .child(div().min_w_0().flex_1().truncate().child(filter))
                .child(crate::picker::chevron(filter_open, p.ink))
                .on_click(cx.listener(|app, _, win, cx| app.open_object_filter(win, cx)))
                .on_key_down(cx.listener(|app, e: &KeyDownEvent, win, cx| {
                    if matches!(e.keystroke.key.as_str(), "up" | "down") {
                        app.open_object_filter(win, cx);
                        win.prevent_default();
                        cx.stop_propagation();
                    }
                })),
            )
            .child(
                p.control("new-object", l.t("Добавить объект", "Add object"))
                    .h(px(OBJECT_CONTROL_HEIGHT))
                    .flex_none()
                    .px(px(9.))
                    .map(|s| {
                        let edge = if p.glass {
                            p.hairline()
                        } else {
                            BoxShadow::new(
                                px(0.),
                                px(0.),
                                if dark {
                                    white().opacity(0.22)
                                } else {
                                    black().opacity(0.18)
                                },
                            )
                            .spread_radius(crate::style::EDGE_WIDTH)
                            .inset()
                        };
                        p.primary(s.rounded(px(10.)).shadow(vec![edge]).occlude(), true)
                    })
                    .child(icon(include_bytes!("../art/Plus.svg"), 16.))
                    .when(width >= px(350.), |b| b.child(l.t("Добавить", "Add")))
                    .when(width < px(350.), |b| {
                        b.tooltip(crate::appearance::hint(
                            l.t("Добавить объект", "Add object"),
                            p,
                        ))
                    })
                    .on_click(cx.listener(|app, _, win, cx| app.new_standalone_object(win, cx))),
            );
        let mut toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(if compact {
                OBJECT_TOOLBAR_COMPACT_GAP
            } else {
                12.
            }))
            .when(object_toolbar_stacked(width), |s| {
                s.flex_col().items_start()
            })
            .mx(inset)
            .pt(px(OBJECT_TOOLBAR_PADDING))
            .pb(px(OBJECT_TOOLBAR_PADDING));
        let filter_anchor = self.objects.filter_anchor.clone();
        if p.glass && cfg!(feature = "dock-filter") {
            // Sample the backdrop for the entire toolbar before painting any
            // button ink. Otherwise GPUI may reorder non-overlapping buttons
            // and the Add fill bleeds into its neighbour's blur kernel.
            let areas = std::rc::Rc::new(std::cell::RefCell::new(Vec::with_capacity(5)));
            let observe = |key, group: Div, filter_anchor: Option<Rc<Cell<Bounds<Pixels>>>>| {
                let areas = areas.clone();
                #[cfg(test)]
                let record = self.appearance.bounds_recorder(key);
                #[cfg(not(test))]
                let _: &'static str = key;
                group.on_children_prepainted(move |children, _, _| {
                    #[cfg(test)]
                    record(&children);
                    if let Some(anchor) = &filter_anchor
                        && let Some(bounds) = children.get(1)
                    {
                        anchor.set(*bounds);
                    }
                    areas.borrow_mut().extend_from_slice(&children);
                })
            };
            let modes = observe("object-modes", modes, None);
            let filters = observe("object-filters", filters, Some(filter_anchor));
            let glass = canvas(
                |_, _, _| (),
                move |_, _, win, _| {
                    win.paint_layer(|win| {
                        let clear = crate::style::backdrop(28., transparent_black());
                        for bounds in areas.borrow_mut().drain(..) {
                            win.paint_quad(fill(bounds, clear).corner_radii(px(10.)));
                        }
                    })
                },
            )
            .absolute()
            .inset_0();
            toolbar = toolbar.child(glass).child(modes).child(filters);
        } else {
            toolbar = toolbar
                .child(self.appearance.observe("object-modes", modes))
                .child(filters.on_children_prepainted({
                    #[cfg(test)]
                    let record = self.appearance.bounds_recorder("object-filters");
                    move |bounds, _, _| {
                        #[cfg(test)]
                        record(&bounds);
                        if let Some(control) = bounds.get(1) {
                            filter_anchor.set(*control);
                        }
                    }
                }));
        }
        if empty {
            let bottom = if !graph {
                self.dock_end_inset()
            } else if self.dock_visible() {
                self.dock_clearance
            } else {
                px(crate::workspace::STATUS_HEIGHT)
            };
            let empty = self
                .appearance
                .observe("empty-objects", crate::workspace::empty_state())
                .px(px(16.))
                .text_color(p.muted)
                .child(icon(include_bytes!("../art/Orbit.svg"), 32.).text_color(p.muted))
                .child(
                    div()
                        .text_color(p.ink)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(20.))
                        .child(if populated {
                            l.t("Ничего не найдено", "No results")
                        } else {
                            l.t("Объектов пока нет", "No objects yet")
                        }),
                )
                .child(if populated {
                    l.t(
                        "По этим фильтрам ничего не найдено.",
                        "Nothing matches these filters.",
                    )
                } else {
                    l.t(
                        "Добавьте объект вручную или запустите анализ записи.",
                        "Add an object or analyze a recording.",
                    )
                })
                .child(
                    p.primary(
                        p.control("empty-add", l.t("Добавить объект", "Add object")),
                        true,
                    )
                    .h(px(36.))
                    .px(px(12.))
                    .child(icon(include_bytes!("../art/Plus.svg"), 16.))
                    .child(l.t("Добавить объект", "Add object"))
                    .on_click(cx.listener(|app, _, win, cx| app.new_standalone_object(win, cx))),
                );
            return page
                .flex()
                .flex_col()
                .min_h_full()
                .pb(bottom)
                .child(toolbar.flex_none().pb(px(0.)))
                .child(
                    div()
                        .id("empty-objects")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .when(graph, |d| d.overflow_y_scroll())
                        .child(empty),
                );
        }
        page = page.child(toolbar);
        if self.objects.graph_mode {
            return page;
        }
        let index = self.objects.cache.index(lib);
        let mut last_day = None;
        let zone = jiff::tz::TimeZone::system();
        for (i, item) in index.timeline(lib, kinds).enumerate() {
            let e = item.entry;
            let topic = item.topic;
            let day = jiff::Timestamp::from_millisecond(item.when as i64)
                .ok()
                .map(|ts| ts.to_zoned(zone.clone()).date());
            if let Some(day) = day
                && Some(day) != last_day
            {
                page = page.child(
                    div()
                        .mx(inset)
                        .mt(px(10.))
                        .mb(px(7.))
                        .line_height(px(20.))
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .font_weight(FontWeight::MEDIUM)
                        .child(day_label(day, l)),
                );
                last_day = Some(day);
            }
            let standalone = extra(e, "objectRecord") == true;
            let mut label = if standalone {
                self.object_label(topic)
            } else {
                e.title.clone()
            };
            let at = topic["at"]
                .as_f64()
                .filter(|_| topic["channel"].is_string() && e.kind != "dictation");
            if let Some(ms) = at {
                label.push_str(" · ");
                label.push_str(&crate::player::time(ms))
            }
            let title = string(&topic["title"]).to_string();
            let channel = topic["channel"].as_str().map(str::to_owned);
            let jump = source_time(topic, e);
            let task = topic["type"] == "task";
            let locked = !self.profile.library.is_writable()
                || self.is_analyzing(&e.id)
                || matches!(e.status.as_str(), "recording" | "processing" | "importing");
            let remove = if task {
                l.t("Удалить задачу", "Delete task")
            } else {
                l.t("Удалить объект", "Delete object")
            };
            let entry = e.id.clone();
            let source = entry.clone();
            let id = item.id().to_owned();
            let target = Target::new(e, topic);
            let colors = self.object_card_colors(Some(topic));
            page = page.child(
                div()
                    .id(("object-row", i))
                    .group("object-row")
                    .map(crate::style::animate_control)
                    .mx(inset)
                    .mb(px(4.))
                    .px(px(12.))
                    .h(px(63.))
                    .rounded(px(12.))
                    .bg(colors.fill)
                    .hover(move |style| style.bg(colors.hover))
                    .text_color(p.ink)
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when(task, |row| {
                        row.child(self.object_task_checkbox(e, topic, i, cx))
                    })
                    .child(
                        p.control(("object", i), title.clone())
                            .flex_1()
                            .min_w_0()
                            .justify_start()
                            .h(px(59.))
                            .map(|button| ObjectCardColors::focus(p, button))
                            .gap(px(12.))
                            .when(!task, |d| {
                                let glyph = if string(&topic["file"]["mime"]).starts_with("image/")
                                {
                                    self.timeline_symbol(e, topic, cx)
                                } else {
                                    self.object_symbol(topic, 17.)
                                        .text_color(colors.glyph)
                                        .into_any_element()
                                };
                                d.child(
                                    div()
                                        .flex_none()
                                        .size(px(32.))
                                        .rounded(px(7.))
                                        .bg(colors.badge)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(glyph),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(14.))
                                            .when(topic["done"] == true, |d| {
                                                d.text_color(p.muted).line_through()
                                            })
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(p.muted)
                                            .child(label),
                                    ),
                            )
                            .on_click(
                                cx.listener(move |app, _, _, cx| app.open_object(&entry, &id, cx)),
                            ),
                    )
                    .when(!standalone, |row| {
                        row.child(
                            p.control(
                                ("object-source", i),
                                format!("{} · {}", l.t("Открыть источник", "Open source"), e.title),
                            )
                            .tooltip(crate::appearance::hint(
                                l.t("Открыть источник", "Open source"),
                                p,
                            ))
                            .size(px(32.))
                            .flex_none()
                            .map(|button| ObjectCardColors::focus(p, button))
                            .map(|button| ObjectCardColors::reveal(button, "object-row"))
                            .child(icon(icons::OPEN, 16.).text_color(p.muted))
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    app.show_source(source.clone(), jump, channel.as_deref(), cx)
                                },
                            )),
                        )
                    })
                    .child(
                        p.control(("object-delete", i), remove)
                            .tooltip(crate::appearance::hint(remove, p))
                            .size(px(32.))
                            .flex_none()
                            .map(|button| ObjectCardColors::focus(p, button))
                            .map(|button| ObjectCardColors::reveal(button, "object-row"))
                            .child(
                                icon(include_bytes!("../art/Trash2.svg"), 15.)
                                    .text_color(p.muted.opacity(if locked { 0.5 } else { 1. })),
                            )
                            .when(locked, |d| d.tab_stop(false).cursor_default())
                            .when(!locked, |d| {
                                d.on_click(cx.listener(move |app, _, _, cx| {
                                    app.objects.dialog = Some(Dialog::Delete(target.clone()));
                                    cx.notify()
                                }))
                            }),
                    ),
            );
        }
        page
    }
}
