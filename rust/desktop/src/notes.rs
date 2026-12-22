use crate::{
    Resona,
    detail::Tab,
    editor::{Editor, EditorEvent, EditorLink, References},
    style::icon,
};
use gpui::{prelude::*, *};
use resona_library::Entry;
use serde_json::json;
use std::{cell::RefCell, rc::Rc, time::Duration};

#[derive(Default)]
pub(super) struct Catalog {
    cache: RefCell<Option<(u64, crate::Language, String, References)>>,
    blank: Option<(String, Entity<Editor>)>,
}

pub struct Pending {
    id: String,
    original: Rc<RefCell<String>>,
    editor: Entity<Editor>,
    timer: Option<Task<()>>,
}

impl Resona {
    fn note_scroll(
        cx: &Context<Self>,
    ) -> impl Fn(&App) -> Option<(ScrollHandle, Pixels, Pixels)> + use<> {
        let app = cx.weak_entity();
        move |cx| {
            let app = app.upgrade()?;
            let app = app.read(cx);
            let handle = app.scrollbar.content_handle()?;
            Some((
                handle,
                px(crate::workspace::TOOLBAR_OVERLAP),
                app.dock_end_inset(),
            ))
        }
    }

    pub(crate) fn note_references(&self, id: &str) -> References {
        let revision = self.profile.library.revision();
        let mut cache = self.note_links.cache.borrow_mut();
        if let Some((rev, lang, key, refs)) = cache.as_ref()
            && *rev == revision
            && *lang == self.lang
            && key == id
        {
            return refs.clone().with_palette(self.palette);
        }
        let refs = References::new(&self.profile.library, self.lang, Some(id), None);
        *cache = Some((revision, self.lang, id.into(), refs.clone()));
        refs.with_palette(self.palette)
    }

    pub(crate) fn follow_reference(
        &mut self,
        link: &EditorLink,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.profile.library.get(&link.entry).is_some_and(|e| {
            e.status == "ready"
                && e.kind != "dictation"
                && e.extra.get("deleted") != Some(&true.into())
        }) {
            self.error = Some(
                self.lang
                    .t("Запись недоступна.", "Recording unavailable.")
                    .into(),
            );
            cx.notify();
            return;
        }
        if !self.commit_inline(cx) || !self.flush_note(cx) {
            return;
        }
        if let Some(topic) = &link.topic {
            self.open_object(&link.entry, topic, cx);
        } else if self.objects.has_editor() {
            self.show_source(link.entry.clone(), None, None, cx);
        } else {
            self.editing = None;
            self.current = Some(link.entry.clone());
            self.tab = Tab::Note;
            self.focus.focus(win, cx);
            cx.notify();
        }
    }

    pub fn edit_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush_note(cx) {
            return;
        }
        if self.editing.take().is_some() {
            cx.notify();
            return;
        }
        let Some(entry) = self
            .current
            .as_deref()
            .and_then(|id| self.profile.library.get(id))
        else {
            return;
        };
        if !self.profile.library.is_writable() {
            return;
        }
        let editor = self
            .note_field(entry)
            .cloned()
            .unwrap_or_else(|| self.new_note_field(entry, cx));
        editor.focus_handle(cx).focus(window, cx);
        self.editing = Some(editor);
        cx.notify();
    }

    pub(crate) fn note_field(&self, entry: &Entry) -> Option<&Entity<Editor>> {
        self.editing.as_ref().or_else(|| {
            self.note_links
                .blank
                .as_ref()
                .filter(|(id, _)| id == &entry.id && entry.notes.is_empty())
                .map(|(_, editor)| editor)
        })
    }

    // A blank note accepts input immediately, but merely opening it must
    // neither take focus nor lock analysis as an unsaved edit.
    pub(crate) fn prepare_blank_note(&mut self, cx: &mut Context<Self>) {
        let lib = &self.profile.library;
        let Some(entry) = self
            .current
            .as_deref()
            .and_then(|id| lib.get(id))
            .filter(|entry| {
                self.tab == Tab::Note
                    && entry.kind != "dictation"
                    && entry.notes.is_empty()
                    && self.editing.is_none()
                    && lib.is_writable()
            })
        else {
            self.note_links.blank = None;
            return;
        };
        if self.note_field(entry).is_none() {
            self.note_links.blank = Some((entry.id.clone(), self.new_note_field(entry, cx)));
        }
    }

    fn new_note_field(&self, entry: &Entry, cx: &mut Context<Self>) -> Entity<Editor> {
        let id = entry.id.clone();
        let placeholder = self.lang.t("Текст заметки", "Note text");
        // Compare with what the user actually opened. A provider or sync can
        // replace the note before the first keystroke or between two saves.
        let original = Rc::new(RefCell::new(entry.notes.clone()));
        let mut was_empty = entry.notes.trim().is_empty();
        let refs = self.note_references(&id);
        let scroll = Self::note_scroll(cx);
        let editor = cx.new(|cx| {
            Editor::new(entry.notes.clone(), placeholder.into(), true, cx)
                .markdown(self.lang)
                .references(refs)
                .document_flow(scroll)
        });
        cx.subscribe(&editor, move |app, field, event, cx| {
            if app.current.as_ref() != Some(&id) || app.tab != Tab::Note {
                return;
            }
            if app.editing.as_ref() != Some(&field) {
                if !app
                    .note_links
                    .blank
                    .as_ref()
                    .is_some_and(|(_, blank)| blank == &field)
                {
                    return;
                }
                app.note_links.blank = None;
                if !matches!(event, EditorEvent::Change) {
                    cx.notify();
                    return;
                }
                app.editing = Some(field.clone());
                cx.notify();
            }
            match event {
                EditorEvent::Change => {
                    if app
                        .chat
                        .drafts
                        .notes
                        .get(&id)
                        .is_some_and(|d| d.field == field)
                    {
                        cx.notify();
                        return;
                    }
                    let empty = field.read(cx).value().trim().is_empty();
                    if empty != was_empty {
                        was_empty = empty;
                        cx.notify();
                    }
                    let pending = app.pending_note.get_or_insert_with(|| Pending {
                        id: id.clone(),
                        editor: field,
                        original: original.clone(),
                        timer: None,
                    });
                    pending.timer = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(400))
                            .await;
                        let _ = this.update(cx, |app, cx| {
                            app.flush_note(cx);
                        });
                    }));
                }
                EditorEvent::Submit | EditorEvent::Escape => {
                    if app
                        .chat
                        .drafts
                        .notes
                        .get(&id)
                        .is_some_and(|d| d.field == field)
                    {
                        app.resolve_note(matches!(event, EditorEvent::Submit), cx);
                        return;
                    }
                    if app.flush_note(cx) {
                        app.editing = None;
                    }
                    cx.notify();
                }
            }
        })
        .detach();
        editor
    }

    pub fn flush_note(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pending) = self.pending_note.take() else {
            return true;
        };
        let text = pending.editor.read(cx).value();
        if text == pending.original.borrow().as_str() {
            return true;
        }
        let lib = &mut self.profile.library;
        let result = if lib
            .get(&pending.id)
            .is_some_and(|e| e.notes == *pending.original.borrow())
        {
            lib.update(&pending.id, json!({"notes":text}))
                .map_err(|e| e.to_string())
        } else {
            Err(self
                .lang
                .t(
                    "Заметка изменилась. Скопируйте черновик перед закрытием.",
                    "Note changed. Copy your draft before closing.",
                )
                .into())
        };
        if result.is_ok() {
            text.clone_into(&mut pending.original.borrow_mut());
        }
        cx.notify();
        if let Err(message) = result {
            self.error = Some(message);
            self.current = Some(pending.id.clone());
            self.tab = Tab::Note;
            self.editing = Some(pending.editor.clone());
            self.pending_note = Some(pending);
            return false;
        }
        true
    }

    pub fn note_tools(&self, e: &Entry, cx: &Context<Self>) -> Option<Div> {
        let l = self.lang;
        let p = self.palette;
        let has_text = match self.tab {
            Tab::Note => !self
                .editing
                .as_ref()
                .map_or(e.notes.as_str(), |field| field.read(cx).value())
                .is_empty(),
            Tab::Transcript => !e.segments.is_empty(),
            Tab::Tasks => false,
        };
        if !has_text {
            return None;
        }
        let mut tools = div().flex().flex_none().gap(px(4.)).items_center();
        if self.tab == Tab::Note
            && self.profile.library.is_writable()
            && !self.chat.drafts.notes.contains_key(&e.id)
        {
            let (label, glyph) = if self.editing.is_some() {
                (
                    l.t("Просмотр", "Preview"),
                    include_bytes!("../art/Eye.svg").as_slice(),
                )
            } else {
                (
                    l.t("Редактировать заметку", "Edit note"),
                    include_bytes!("../art/Pencil.svg").as_slice(),
                )
            };
            tools = tools.child(
                p.button("edit", label)
                    .size(px(34.))
                    .tooltip(crate::appearance::hint(label, p))
                    .child(icon(glyph, 16.).text_color(p.muted))
                    .on_click(cx.listener(|app, _, win, cx| app.edit_note(win, cx))),
            );
        }
        Some(
            tools.child(
                p.button("copy", l.t("Скопировать", "Copy"))
                    .size(px(34.))
                    .tooltip(crate::appearance::hint(l.t("Скопировать", "Copy"), p))
                    .child(icon(include_bytes!("../art/Copy.svg"), 16.).text_color(p.muted))
                    .on_click(cx.listener(|app, _, _, cx| {
                        let Some(entry) = app
                            .current
                            .as_deref()
                            .and_then(|id| app.profile.library.get(id))
                        else {
                            return;
                        };
                        let text = if app.tab == Tab::Note {
                            app.editing.as_ref().map_or_else(
                                || entry.notes.clone(),
                                |editor| editor.read(cx).value().to_owned(),
                            )
                        } else {
                            let lines = entry
                                .segments
                                .iter()
                                .map(|line| line.text.as_str())
                                .collect::<Vec<_>>();
                            if entry.kind == "dictation" {
                                lines
                                    .join(" ")
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            } else {
                                lines.join("\n")
                            }
                        };
                        if !text.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    })),
            ),
        )
    }
}
struct Manual {
    revision: i64,
    field: Entity<Editor>,
}
#[derive(Default)]
pub(crate) struct Drafts {
    notes: std::collections::BTreeMap<String, Manual>,
    expanded: Option<String>,
    root: std::path::PathBuf,
}
impl Drafts {
    pub(crate) fn moved(&mut self, root: &std::path::Path) {
        self.root = root.to_path_buf();
    }
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.notes.contains_key(id)
    }
}

impl Resona {
    /// Cancel the ordinary delayed save when a user hands the current
    /// unsaved text to the assistant. It remains a draft until Save or Cancel.
    pub(crate) fn stage_pending_note(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pending) = self.pending_note.as_ref() else {
            return true;
        };
        let Some(entry) = self.profile.library.get(&pending.id) else {
            return false;
        };
        if self.current.as_ref() != Some(&pending.id)
            || self.editing.as_ref() != Some(&pending.editor)
            || *pending.original.borrow() != entry.notes
        {
            self.error = Some(
                self.lang
                    .t(
                        "Заметка изменилась. Скопируйте черновик перед закрытием.",
                        "Note changed. Copy your draft before closing.",
                    )
                    .into(),
            );
            cx.notify();
            return false;
        }
        let draft = Manual {
            revision: entry.updated_at,
            field: pending.editor.clone(),
        };
        self.chat.drafts.notes.insert(pending.id.clone(), draft);
        self.pending_note = None;
        true
    }

    pub(crate) fn refresh_note_draft(&mut self) {
        let lib = &self.profile.library;
        if self.tab == Tab::Transcript
            && self
                .current
                .as_deref()
                .and_then(|id| lib.get(id))
                .is_some_and(crate::detail::is_summary)
        {
            self.tab = Tab::Note;
        }
        let drafts = &mut self.chat.drafts;
        if drafts.root != lib.root() {
            *drafts = Drafts {
                root: lib.root().to_path_buf(),
                ..Default::default()
            };
        }
        drafts.notes.retain(|id, _| lib.get(id).is_some());
        if self.current != drafts.expanded {
            drafts.expanded = None;
        }
        if self.tab == Tab::Note
            && self.editing.is_none()
            && let Some(id) = &self.current
            && let Some(draft) = drafts.notes.get(id)
        {
            self.editing = Some(draft.field.clone());
        }
    }

    pub(crate) fn stage_note(
        &mut self,
        edit: &resona_assistant::NoteEdit,
        answer: &str,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let id = &edit.entry_id;
        if self.current.as_ref() != Some(id)
            || self.is_analyzing(id)
            || self.inline.is_some()
            || self.pending_note.is_some()
            || !self.profile.library.is_writable()
        {
            return false;
        }
        let Some(entry) = self.profile.library.get(id) else {
            return false;
        };
        let drafts = &mut self.chat.drafts;
        let current = drafts
            .notes
            .get(id)
            .map(|d| &d.field)
            .or(self.editing.as_ref())
            .map_or(entry.notes.as_str(), |editor| editor.read(cx).value());
        if entry.updated_at != edit.revision
            || current != edit.notes
            || entry.status != "ready"
            || entry.kind == "dictation"
            || drafts
                .notes
                .get(id)
                .is_some_and(|d| d.revision != edit.revision)
        {
            return false;
        }
        // This editor is independent from the ordinary 400ms autosave timer.
        let l = self.lang;
        let label = l.t("Заметка", "Note");
        let refs =
            References::new(&self.profile.library, l, Some(id), None).with_palette(self.palette);
        let scroll = Self::note_scroll(cx);
        let field = cx.new(|cx| {
            Editor::new(answer.into(), label.into(), true, cx)
                .markdown(l)
                .references(refs)
                .label(label)
                .document_flow(scroll)
        });
        let target = id.clone();
        cx.subscribe(&field, move |app, editor, event, cx| {
            if app.current.as_ref() != Some(&target) || app.editing.as_ref() != Some(&editor) {
                return;
            }
            match event {
                EditorEvent::Submit => app.resolve_note(true, cx),
                EditorEvent::Escape => app.resolve_note(false, cx),
                EditorEvent::Change => cx.notify(),
            }
        })
        .detach();
        drafts.notes.insert(
            id.clone(),
            Manual {
                revision: edit.revision,
                field: field.clone(),
            },
        );
        self.tab = Tab::Note;
        field.focus_handle(cx).focus(win, cx);
        self.editing = Some(field);
        self.search_open = false;
        cx.notify();
        true
    }

    pub(crate) fn resolve_note(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(id) = self.current.as_ref() else {
            return;
        };
        let Some(draft) = self.chat.drafts.notes.get(id) else {
            return;
        };
        if save {
            let lib = &mut self.profile.library;
            if lib
                .get(id)
                .is_none_or(|e| e.updated_at != draft.revision || e.status != "ready")
            {
                self.error = Some(
                    self.lang
                        .t(
                            "Заметка изменилась. Скопируйте черновик перед закрытием.",
                            "Note changed. Copy your draft before closing.",
                        )
                        .into(),
                );
                cx.notify();
                return;
            }
            if let Err(error) = lib.update(id, json!({"notes":draft.field.read(cx).value()})) {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        }
        self.chat.drafts.notes.remove(id);
        self.editing = None;
        cx.notify();
    }

    pub fn note_footer(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        let (p, l) = (self.palette, self.lang);
        let mut footer = div().flex().flex_col().gap(px(8.));
        let sources = entry
            .extra
            .get("summarySources")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|id| self.profile.library.get(id.as_str()?))
            .filter(|e| e.kind == "meeting")
            .collect::<Vec<_>>();
        let mut actions = div()
            .flex()
            .flex_wrap()
            .mt(px(12.))
            .items_center()
            .gap(px(8.));
        let draft = self.chat.drafts.notes.get(&entry.id);
        let enabled = self.chat_available()
            && entry.status == "ready"
            && entry.kind != "dictation"
            && entry.extra.get("objectRecord") != Some(&serde_json::Value::Bool(true));
        if !enabled && sources.is_empty() && draft.is_none() {
            return footer;
        }
        if !sources.is_empty() {
            let expanded = self.chat.drafts.expanded.as_ref() == Some(&entry.id);
            let name = format!(
                "{} · {}",
                l.t("Встречи в выжимке", "Meetings in this summary"),
                sources.len()
            );
            actions = actions.child(
                p.secondary_button("summary-sources", name.clone())
                    .h(px(34.))
                    .px(px(10.))
                    .aria_expanded(expanded)
                    .child(name)
                    .child(icon(include_bytes!("../art/ChevronDown.svg"), 15.).text_color(p.muted))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.chat.drafts.expanded =
                            if expanded { None } else { app.current.clone() };
                        cx.notify();
                    })),
            );
            if expanded {
                for source in sources {
                    let id = source.id.clone();
                    let initial = self.initial_tab(source);
                    let (day, time) = crate::recordings::date_time(source, l);
                    footer = footer.child(
                        p.button(
                            SharedString::from(format!("summary-{id}")),
                            source.title.clone(),
                        )
                        .h(px(34.))
                        .px(px(10.))
                        .justify_start()
                        .child(div().text_color(p.muted).child(format!("{day} · {time}")))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(source.title.clone()),
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if app.commit_inline(cx) && app.flush_note(cx) {
                                app.current = Some(id.clone());
                                app.tab = initial;
                                app.editing = None;
                                cx.notify();
                            }
                        })),
                    );
                }
            }
        }
        if enabled {
            let notes = self
                .editing
                .as_ref()
                .map_or(entry.notes.as_str(), |e| e.read(cx).value());
            let disabled = self.chat.busy()
                || self.is_analyzing(&entry.id)
                || !self.profile.library.is_writable()
                || draft.is_some_and(|d| d.revision != entry.updated_at)
                || (notes.trim().is_empty()
                    && entry
                        .recording_notes
                        .as_deref()
                        .is_none_or(|s| s.trim().is_empty())
                    && entry.segments.is_empty());
            let label = l.t("Правка с ИИ", "Edit with AI");
            actions = actions.child(
                p.secondary_action(p.control("assistant-edit-note", label), !disabled)
                    .h(px(34.))
                    .px(px(10.))
                    .child(icon(include_bytes!("../art/Sparkles.svg"), 14.).text_color(p.muted))
                    .child(label)
                    .when(!disabled, |b| {
                        b.on_click(cx.listener(|app, _, win, cx| app.request_note_edit(win, cx)))
                    }),
            );
        }
        if draft.is_some() {
            for save in [false, true] {
                let label = if save {
                    l.t("Сохранить", "Save")
                } else {
                    l.t("Отмена", "Cancel")
                };
                actions = actions.child(
                    p.button(("resolve-note", usize::from(save)), label)
                        .h(px(34.))
                        .px(px(10.))
                        .bg(if save { p.ink } else { p.secondary })
                        .when(save, |b| b.text_color(p.bg))
                        .child(label)
                        .on_click(cx.listener(move |app, _, win, cx| {
                            app.resolve_note(save, cx);
                            if app.editing.is_none() {
                                app.focus.focus(win, cx);
                            }
                        })),
                );
            }
        }
        footer
            .px(px(13.))
            .pb(px(5.))
            .child(self.appearance.observe("note-footer", actions))
    }
}
