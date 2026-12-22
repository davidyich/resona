use crate::{
    Language, Page, Resona,
    detail::Tab,
    editor::{Editor, EditorEvent},
    player::time,
    recordings::date_time,
    style::icon,
};
use gpui::{prelude::*, *};
use resona_cli::{LibraryIndex, SearchHit};
use resona_library::objects::{topic_enabled, type_label};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
#[cfg(all(test, windows))]
mod render_test;

#[derive(Default)]
pub struct Find {
    source: Option<(PathBuf, u64)>,
    index: Option<Arc<LibraryIndex>>,
    building: Option<Task<()>>,
    suggestions: Option<Task<()>>,
    results: Option<Task<()>>,
    options: Vec<FocusHandle>,
    matches_scroll: ScrollHandle,
    matches_bar: crate::scrollbar::Scrollbar,
    needle: String,
    search_after: Option<Instant>,
    pub query: String,
    full_query: String,
    full: Vec<SearchHit>,
    pub list: Option<ListState>,
    restore_top: Option<ListOffset>,
}

impl Find {
    pub(crate) fn result_top(&self) -> ListOffset {
        self.restore_top
            .or_else(|| self.list.as_ref().map(ListState::logical_scroll_top))
            .unwrap_or_default()
    }

    pub(crate) fn restore_results(&mut self, query: String, top: ListOffset) {
        if self.query != query {
            self.query = query;
            self.list = None;
        }
        self.restore_top = Some(top);
    }

    fn has_current_index(&self, lib: &resona_library::Library) -> bool {
        self.source
            .as_ref()
            .is_some_and(|(path, revision)| path == lib.root() && *revision == lib.revision())
    }
}

impl Resona {
    pub fn on_search(
        &mut self,
        field: &Entity<Editor>,
        event: &EditorEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::Escape => {
                self.search_open = false;
                self.focus.focus(win, cx);
            }
            EditorEvent::Submit => {
                self.show_results(field.read(cx).value().trim().to_owned(), win, cx)
            }
            EditorEvent::Change => self.search_open = true,
        }
        cx.notify();
    }

    pub fn open_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.profile.library.has_searchable_entries() {
            return;
        }
        self.chat.active = false;
        if self.page == Page::Settings {
            self.page = Page::Library;
        }
        self.drawer = false;
        self.search_open = true;
        let l = self.lang;
        let label = l.t("Поиск по библиотеке", "Search library");
        let placeholder = if self.chat_available() {
            l.t("Найти в библиотеке…", "Find in library…")
        } else {
            label
        };
        self.search
            .update(cx, |field, cx| field.relabel(label, placeholder, cx));
        self.search.focus_handle(cx).focus(win, cx);
        self.search
            .update(cx, |field, cx| field.select_all_text(win, cx));
        cx.notify();
    }

    pub fn show_results(&mut self, query: String, win: &mut Window, cx: &mut Context<Self>) {
        if query.is_empty() || !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        self.observe_navigation(cx);
        self.find.restore_results(query, ListOffset::default());
        self.page = Page::Search;
        self.current = None;
        self.editing = None;
        self.drawer = false;
        self.search_open = false;
        self.focus.focus(win, cx);
        self.observe_navigation(cx);
        cx.notify();
    }

    /// Build a detached, immutable index once per revision. Only a snapshot
    /// of the entries is passed to the worker, never the active writer.
    pub fn refresh_find(&mut self, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        let f = &mut self.find;
        if f.source.is_some() && !f.has_current_index(lib) {
            f.source = None;
            f.index = None;
            f.building = None;
            f.suggestions = None;
            f.results = None;
            f.full.clear();
            f.full_query.clear();
            f.needle.clear();
            f.search_after = None;
            f.options.clear();
            self.hits.clear();
        }
        let full = self.page == Page::Search && self.current.is_none();
        let needle = if self.search_open && !self.chat.active {
            self.search
                .read(cx)
                .value()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            String::new()
        };
        if f.needle != needle {
            f.suggestions = None;
            f.options.clear();
            f.matches_scroll = ScrollHandle::new();
            self.hits.clear();
            f.needle.clone_from(&needle);
            // Count the debounce from the edit. The first index can be
            // assembled in parallel instead of delaying the next 120 ms.
            f.search_after =
                (!needle.is_empty()).then(|| Instant::now() + Duration::from_millis(120));
        }
        if needle.is_empty() && !full {
            return;
        }
        let Some(index) = &f.index else {
            if f.building.is_none() {
                let mut entries = lib.shared_entries();
                f.source = Some((lib.root().to_path_buf(), lib.revision()));
                f.building = Some(cx.spawn(async move |this, cx| {
                    let index = cx
                        .background_executor()
                        .spawn(async move {
                            entries.sort_by_key(|e| std::cmp::Reverse(e.created_at));
                            let refs = entries.iter().map(AsRef::as_ref).collect::<Vec<_>>();
                            Arc::new(LibraryIndex::from_entries(&refs))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        app.find.index = Some(index);
                        app.find.building = None;
                        cx.notify();
                    });
                }));
            }
            return;
        };
        let settings = lib.settings();
        let dictations = settings["showDictations"] != false;
        let tasks = settings["showTasks"] != false;
        let objects = settings["showObjects"] == true;
        if let Some(after) = f.search_after.take() {
            let index = index.clone();
            f.suggestions = Some(cx.spawn(async move |this, cx| {
                if let Some(wait) = after.checked_duration_since(Instant::now()) {
                    cx.background_executor().timer(wait).await;
                }
                let rows = cx
                    .background_executor()
                    .spawn(async move {
                        index.search_visible(&needle, dictations, tasks, objects, 20, 1)
                    })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.find.options = rows.iter().map(|_| cx.focus_handle()).collect();
                    app.hits = rows;
                    app.find.suggestions = None;
                    cx.notify();
                });
            }));
        }
        if full && f.full_query != f.query {
            f.full.clear();
            f.full_query.clone_from(&f.query);
            let query = f.query.clone();
            let index = index.clone();
            f.results = Some(cx.spawn(async move |this, cx| {
                let rows = cx
                    .background_executor()
                    .spawn(async move {
                        index.search_visible(
                            &query,
                            dictations,
                            tasks,
                            objects,
                            usize::MAX,
                            usize::MAX,
                        )
                    })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let top = app.find.result_top();
                    if let Some(list) = &app.find.list {
                        list.reset_with_uniform_height(rows.len() + 1, px(120.));
                    }
                    app.find.full = rows;
                    app.find.restore_top = Some(top);
                    app.find.results = None;
                    cx.notify();
                });
            }));
        }
        if full && f.results.is_none() {
            let list = f.list.get_or_insert_with(|| {
                ListState::new(f.full.len() + 1, ListAlignment::Top, px(220.))
                    .with_uniform_item_height(px(120.))
            });
            if let Some(top) = f.restore_top.take() {
                list.scroll_to(top);
            }
        }
    }

    fn follow_hit(&mut self, hit: &SearchHit, win: &mut Window, cx: &mut Context<Self>) {
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        let l = self.lang;
        let lib = &self.profile.library;
        let Some(entry) = lib.get(&hit.id) else {
            self.error = Some(l.t("Запись удалена", "Recording deleted").into());
            cx.notify();
            return;
        };
        if !self.find.has_current_index(lib) {
            cx.notify();
            return;
        }
        self.search_open = false;
        self.focus.focus(win, cx);
        if let Some(id) = &hit.object_id {
            if entry
                .objects
                .iter()
                .any(|o| o["id"] == *id && topic_enabled(lib.settings(), o))
            {
                self.open_object(&hit.id, id, cx);
            } else {
                self.error = Some(l.t("Объект недоступен", "Item unavailable").into());
            }
        } else {
            let dictation = entry.kind == "dictation";
            let tab = if matches!(hit.field, "notes" | "recordingNotes") {
                Tab::Note
            } else if hit.at.is_some() && !entry.segments.is_empty() {
                Tab::Transcript
            } else {
                self.initial_tab(entry)
            };
            self.observe_navigation(cx);
            if dictation {
                self.page = Page::Dictations;
            }
            self.current = Some(hit.id.clone());
            self.tab = tab;
            self.editing = None;
            self.reveal_search_destination(hit.at, cx);
            self.record_search_destination(hit.at);
        }
        cx.notify();
    }

    pub(crate) fn reveal_search_destination(&mut self, at: Option<f64>, cx: &mut Context<Self>) {
        self.reader = Default::default();
        if let Some(at) = at {
            self.refresh_transport(cx);
            self.seek_player(at, cx);
            if self.tab == Tab::Transcript && self.page != Page::Dictations {
                self.focus_segment(at, None, cx);
            }
        }
    }

    pub(crate) fn suggestion_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = &self.find.options;
        if self.hits.is_empty() || self.hits.len() != options.len() {
            return;
        }
        let key = &event.keystroke;
        let field = self.search.focus_handle(cx);
        let selected = options.iter().position(|f| f.is_focused(win));
        match key.key.as_str() {
            "up" | "down" if field.is_focused(win) => {
                let up = key.key == "up";
                if key.modifiers.modified() || !self.search.read(cx).at_query_edge(up) {
                    return;
                }
                options[if up { options.len() - 1 } else { 0 }].focus(win, cx);
            }
            "up" | "down" => {
                let Some(i) = selected else { return };
                if key.key == "up" {
                    if i == 0 {
                        field.focus(win, cx)
                    } else {
                        options[i - 1].focus(win, cx)
                    }
                } else if let Some(next) = options.get(i + 1) {
                    next.focus(win, cx);
                }
            }
            "enter" | "space" => {
                let Some(i) = selected else { return };
                self.follow_hit(&self.hits[i].clone(), win, cx);
            }
            "escape" if selected.is_some() => {
                self.search_open = false;
                self.focus.focus(win, cx);
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub fn suggestions(&self, max_height: Pixels, cx: &Context<Self>) -> Option<Div> {
        let l = self.lang;
        let p = self.palette;
        let query = self.search.read(cx).value().trim().to_owned();
        if query.is_empty() {
            return None;
        }
        let panel = div().relative().w_full().p(px(6.));
        let list = div()
            .id("results")
            .w_full()
            .max_h(max_height - px(12.))
            .overflow_y_scroll()
            .track_scroll(&self.find.matches_scroll);
        if self.hits.is_empty() {
            let pending = self.find.building.is_some() || self.find.suggestions.is_some();
            let message = if pending {
                l.t("Ищем…", "Searching…")
            } else {
                l.t(
                    "Совпадений нет. Попробуйте другое слово.",
                    "No matches. Try another word.",
                )
            };
            return Some(
                panel.child(
                    list.child(
                        div()
                            .py(px(8.))
                            .px(px(10.))
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(p.muted)
                            .child(message),
                    ),
                ),
            );
        }
        let list = list
            .children(self.hits.iter().enumerate().map(|(i, hit)| {
                let title = hit.object_title.as_ref().unwrap_or(&hit.title).clone();
                let subtitle = if hit.object_id.is_some() {
                    &hit.title
                } else {
                    &hit.snippet
                };
                let glyph = match (hit.object_id.is_some(), hit.kind.as_str()) {
                    (true, _) => include_bytes!("../art/Shapes.svg").as_slice(),
                    (_, "meeting") => include_bytes!("../art/Video.svg").as_slice(),
                    (_, "dictation") => include_bytes!("../art/AudioLines.svg").as_slice(),
                    _ => include_bytes!("../art/Mic.svg").as_slice(),
                };
                let hit = hit.clone();
                p.button(("hit", i), title.clone())
                    .track_focus(&self.find.options[i])
                    .items_start()
                    .w_full()
                    .justify_start()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(9.))
                    .child(icon(glyph, 16.).mt(px(2.)).text_color(p.muted).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(14.))
                                    .line_height(px(22.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title.clone()),
                            )
                            .when(*subtitle != title, |el| {
                                el.child(
                                    div()
                                        .whitespace_normal()
                                        .line_clamp(2)
                                        .text_color(p.muted)
                                        .child(subtitle.clone()),
                                )
                            }),
                    )
                    .when_some(
                        hit.at
                            .filter(|_| hit.object_id.is_none() && hit.kind != "dictation"),
                        |el, at| {
                            el.child(
                                div()
                                    .flex_none()
                                    .mt(px(2.))
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .font_features(crate::style::tabular_numbers())
                                    .child(time(at)),
                            )
                        },
                    )
                    .on_click(cx.listener(move |app, _, win, cx| app.follow_hit(&hit, win, cx)))
            }))
            .child(
                p.button("search-all", l.t("Все результаты", "All results"))
                    .w_full()
                    .justify_between()
                    .px(px(12.))
                    .h(px(38.))
                    .text_color(p.muted)
                    .child(l.t("Все результаты", "All results"))
                    .child(div().px(px(6.)).rounded(px(6.)).bg(p.active).child("Enter"))
                    .on_click(
                        cx.listener(move |app, _, win, cx| {
                            app.show_results(query.clone(), win, cx)
                        }),
                    ),
            );
        Some(
            panel.child(list).child(
                self.find
                    .matches_bar
                    .for_content(&self.find.matches_scroll, p.ink),
            ),
        )
    }

    pub(crate) fn search_scroll(&self) -> Option<ListState> {
        if self.find.full_query != self.find.query
            || self.find.results.is_some()
            || !self.find.has_current_index(&self.profile.library)
        {
            return None;
        }
        self.find.list.clone()
    }

    pub fn search_results(&self, cx: &Context<Self>) -> Div {
        let app = cx.weak_entity();
        let Some(state) = self.search_scroll() else {
            return self.result_item(0, true, cx);
        };
        div().size_full().child(
            list(state, move |ix, _, cx| {
                app.update(cx, |app, cx| app.result_item(ix, false, cx))
                    .unwrap_or_else(|_| div())
                    .into_any_element()
            })
            .size_full(),
        )
    }

    fn result_item(&self, ix: usize, pending: bool, cx: &Context<Self>) -> Div {
        let l = self.lang;
        let p = self.palette;
        let n = self.find.full.len();
        let body = div()
            .px(px(10.) + (self.main_width() - px(20.)) * 0.039)
            .when(ix == n, |el| el.pb(px(crate::dock::END + 22.)));
        if ix == 0 {
            let status = if pending {
                l.t("Ищем во всей библиотеке…", "Searching the library…")
                    .to_owned()
            } else if n == 0 {
                l.t(
                    "Совпадений нет. Попробуйте другое слово.",
                    "No matches. Try another word.",
                )
                .to_owned()
            } else {
                format!("{} {n}", l.t("Найдено совпадений:", "Matches found:"))
            };
            return body
                .pt(px(12. + crate::workspace::TOOLBAR_OVERLAP))
                .pb(px(22.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .text_size(px(24.))
                        .line_height(px(30.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            icon(include_bytes!("../art/Search.svg"), 20.)
                                .flex_none()
                                .text_color(p.ink),
                        )
                        .child(div().min_w_0().child(self.find.query.clone())),
                )
                .child(
                    div()
                        .id("match-count")
                        .role(Role::Status)
                        .mt(px(8.))
                        .text_color(p.muted)
                        .child(status),
                );
        }
        let Some(hit) = self.find.full.get(ix - 1) else {
            return body;
        };
        let Some(entry) = self.profile.library.get(&hit.id) else {
            return body;
        };
        let field = match hit.field {
            "description" => l.t("Описание", "Description"),
            "notes" => l.t("Заметка", "Note"),
            "recordingNotes" => l.t("Заметки во время записи", "Recording notes"),
            "transcript" => l.t("Расшифровка", "Transcript"),
            _ => l.t("Название", "Title"),
        };
        let mut meta = div()
            .flex()
            .flex_wrap()
            .gap_x(px(12.))
            .gap_y(px(6.))
            .items_center()
            .text_color(p.muted)
            .text_size(px(12.))
            .line_height(px(18.));
        if let Some(topic) = hit
            .object_id
            .as_ref()
            .and_then(|id| entry.objects.iter().find(|o| o["id"] == *id))
        {
            let key = topic["type"].as_str().unwrap_or_default();
            let label = topic["customType"]
                .as_str()
                .unwrap_or_else(|| type_label(key, l == Language::Ru, false));
            meta = meta
                .child(self.object_symbol(topic, 14.))
                .child(label.to_owned())
                .when(
                    !entry.extra.get("objectRecord").is_some_and(|v| v == true),
                    |el| el.child(entry.title.clone()),
                );
        } else {
            meta = meta.child(self.kind(entry)).child(field);
        }
        meta = meta
            .child(date_time(entry, l).0)
            .when_some(hit.at.filter(|_| hit.object_id.is_none()), |el, at| {
                el.child(time(at))
            });
        let title = hit
            .object_title
            .clone()
            .unwrap_or_else(|| hit.title.clone());
        let hit = hit.clone();
        body.pb(px(if ix == n { crate::dock::END + 22. } else { 8. }))
            .child(
                p.button(("search-result", ix), title.clone())
                    .w_full()
                    .flex_col()
                    .items_start()
                    .gap(px(8.))
                    .p(px(16.))
                    .rounded(px(14.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .text_color(p.muted)
                            .child(hit.snippet.clone()),
                    )
                    .child(meta)
                    .on_click(cx.listener(move |app, _, win, cx| app.follow_hit(&hit, win, cx))),
            )
    }
}
